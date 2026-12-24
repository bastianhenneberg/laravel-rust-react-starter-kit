use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::support::smtp::{Login, Scheme, Settings, SmtpTransport};
use laravel::config::Env;
use laravel::config::mail::MailerConfig;
use laravel::mail::{self, Email, Message, Transport};
use laravel::testing::prelude::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// What a minimal SMTP server saw: every command, and the message after `DATA`.
#[derive(Default)]
struct Received {
    commands: Vec<String>,
    data: String,
}

/// Answers one connection like an SMTP server without TLS, rejecting recipients whose address
/// starts with `unknown`.
async fn smtp_server(auth: bool) -> laravel::Result<(u16, Arc<Mutex<Received>>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let received = Arc::new(Mutex::new(Received::default()));
    let log = Arc::clone(&received);

    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut in_data = false;

        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while let Ok(Some(line)) = lines.next_line().await {
            if in_data {
                if line == "." {
                    in_data = false;
                    let _ = writer.write_all(b"250 queued\r\n").await;
                } else if let Ok(mut log) = log.lock() {
                    log.data.push_str(&line);
                    log.data.push('\n');
                }
                continue;
            }

            if let Ok(mut log) = log.lock() {
                log.commands.push(line.clone());
            }
            let command = line.to_ascii_uppercase();
            let reply: &[u8] = if command.starts_with("EHLO") {
                if auth {
                    b"250-test\r\n250 AUTH PLAIN LOGIN\r\n"
                } else {
                    b"250 test\r\n"
                }
            } else if command.starts_with("AUTH") {
                b"235 authenticated\r\n"
            } else if command.starts_with("RCPT TO:<UNKNOWN") {
                b"550 no such user\r\n"
            } else if command.starts_with("DATA") {
                in_data = true;
                b"354 go ahead\r\n"
            } else if command.starts_with("QUIT") {
                b"221 bye\r\n"
            } else {
                b"250 ok\r\n"
            };
            let _ = writer.write_all(reply).await;
        }
    });

    Ok((port, received))
}

fn settings(port: u16) -> Settings {
    Settings {
        scheme: Scheme::Smtp,
        host: "127.0.0.1".to_owned(),
        port,
        login: None,
        timeout: Duration::from_secs(5),
    }
}

async fn rendered(message: Message) -> laravel::Result<Email> {
    let mail = mail::fake();

    mail::to("ada@example.com").send(message).await?;

    Ok(Email::clone(&mail.sent::<Message>()[0]))
}

#[laravel::test]
async fn the_smtp_mailer_hands_every_recipient_to_the_server_but_hides_bcc(app: Application) -> laravel::Result<()> {
    let mailer = app
        .config()
        .mail
        .mailers
        .get("smtp")
        .map(MailerConfig::driver)
        .map(str::to_owned);
    assert_eq!(mailer.as_deref(), Some("smtp"));

    let (port, received) = smtp_server(false).await?;
    let email = rendered(
        Message::new()
            .cc("grace@example.com")
            .bcc("linus@example.com")
            .subject("Testmail")
            .text("Hallo"),
    )
    .await?;

    let sent = SmtpTransport::new(&settings(port))?.send(&email).await?;

    assert_eq!(sent.id(), Some(email.id()));
    let received = received
        .lock()
        .map_err(|poisoned| laravel::Error::msg(poisoned.to_string()))?;
    assert!(
        received
            .commands
            .iter()
            .any(|line| line.starts_with("MAIL FROM:<hello@example.com>"))
    );
    for recipient in ["ada@example.com", "grace@example.com", "linus@example.com"] {
        assert!(
            received.commands.contains(&format!("RCPT TO:<{recipient}>")),
            "{recipient} missing"
        );
    }
    assert!(!received.commands.iter().any(|line| line.starts_with("AUTH")));
    assert!(received.data.contains("Subject: Testmail"));
    assert!(received.data.contains("Hallo"));
    assert!(!received.data.to_ascii_lowercase().contains("bcc:"));

    Ok(())
}

#[laravel::test]
async fn credentials_are_never_sent_to_a_server_without_tls(_app: Application) -> laravel::Result<()> {
    let (port, received) = smtp_server(true).await?;
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let settings = Settings {
        login: Some(Login {
            username: "mailer".to_owned(),
            password: "secret".to_owned(),
        }),
        ..settings(port)
    };

    let result = SmtpTransport::new(&settings)?.send(&email).await;

    let refused = result.unwrap_err().to_string();
    assert!(refused.contains("STARTTLS is not supported"), "{refused}");
    let received = received
        .lock()
        .map_err(|poisoned| laravel::Error::msg(poisoned.to_string()))?;
    assert!(!received.commands.iter().any(|line| line.starts_with("AUTH")));
    assert_eq!(received.data, "");

    Ok(())
}

#[laravel::test]
async fn a_rejected_recipient_fails_the_send(_app: Application) -> laravel::Result<()> {
    let (port, received) = smtp_server(false).await?;
    let email = rendered(
        Message::new()
            .to("unknown@example.com")
            .subject("Testmail")
            .text("Hallo"),
    )
    .await?;

    let result = SmtpTransport::new(&settings(port))?.send(&email).await;

    let refused = result.unwrap_err().to_string();
    assert!(refused.contains("(550): no such user"), "{refused}");
    let received = received
        .lock()
        .map_err(|poisoned| laravel::Error::msg(poisoned.to_string()))?;
    assert_eq!(received.data, "");

    Ok(())
}

#[test]
fn the_server_comes_from_the_environment() {
    let env = Env::from_iter([
        ("MAIL_SCHEME", "smtps"),
        ("MAIL_HOST", "mail.example.com"),
        ("MAIL_USERNAME", "mailer"),
        ("MAIL_PASSWORD", "secret"),
    ]);

    let settings = Settings::from_env(&env);

    env.validate().unwrap();
    assert_eq!(settings.scheme, Scheme::Smtps);
    assert_eq!(settings.host, "mail.example.com");
    assert_eq!(settings.port, 465);
    assert_eq!(
        settings.login.as_ref().map(|login| login.username.as_str()),
        Some("mailer")
    );
    assert!(!format!("{settings:?}").contains("secret"));
}

#[test]
fn empty_credentials_mean_no_login() {
    let env = Env::from_iter([("MAIL_USERNAME", ""), ("MAIL_PASSWORD", "")]);

    let settings = Settings::from_env(&env);

    env.validate().unwrap();
    assert_eq!(settings.login, None);
}

#[test]
fn a_timeout_outside_one_to_fifty_seconds_refuses_to_start() {
    for timeout in ["0", "51", "abc"] {
        let env = Env::from_iter([("MAIL_TIMEOUT", timeout)]);

        let settings = Settings::from_env(&env);

        let Err(problems) = env.validate() else {
            panic!("MAIL_TIMEOUT={timeout} was accepted");
        };
        assert!(problems.to_string().contains("MAIL_TIMEOUT"), "{problems}");
        assert_eq!(settings.timeout, Duration::from_secs(10));
    }
}

#[test]
fn a_timeout_of_fifty_seconds_is_the_longest_allowed() {
    let env = Env::from_iter([("MAIL_TIMEOUT", "50")]);

    let settings = Settings::from_env(&env);

    env.validate().unwrap();
    assert_eq!(settings.timeout, Duration::from_secs(50));
}

#[test]
fn half_the_credentials_refuse_to_start() {
    for (set, missing) in [("MAIL_USERNAME", "MAIL_PASSWORD"), ("MAIL_PASSWORD", "MAIL_USERNAME")] {
        let env = Env::from_iter([(set, "mailer")]);

        Settings::from_env(&env);

        let Err(problems) = env.validate() else {
            panic!("{set} without {missing} was accepted");
        };
        assert!(problems.to_string().contains(missing), "{problems}");
    }
}

#[laravel::test]
async fn smtps_never_talks_to_a_server_without_tls(_app: Application) -> laravel::Result<()> {
    let (port, received) = smtp_server(true).await?;
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let settings = Settings {
        scheme: Scheme::Smtps,
        login: Some(Login {
            username: "mailer".to_owned(),
            password: "secret".to_owned(),
        }),
        ..settings(port)
    };

    let Err(error) = SmtpTransport::new(&settings)?.send(&email).await else {
        return Err(laravel::Error::msg("sent without TLS"));
    };

    assert!(!format!("{error} {error:?}").contains("secret"));
    let received = received
        .lock()
        .map_err(|poisoned| laravel::Error::msg(poisoned.to_string()))?;
    assert!(!received.commands.iter().any(|line| line.starts_with("AUTH")));
    assert!(!received.commands.iter().any(|line| line.starts_with("MAIL FROM")));
    assert_eq!(received.data, "");

    Ok(())
}

#[laravel::test]
async fn a_server_that_never_answers_runs_into_the_timeout(_app: Application) -> laravel::Result<()> {
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;

    for scheme in [Scheme::Smtp, Scheme::Smtps] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        tokio::spawn(async move {
            let Ok((_silent, _)) = listener.accept().await else {
                return;
            };
            std::future::pending::<()>().await;
        });
        let settings = Settings {
            scheme,
            timeout: Duration::from_secs(1),
            ..settings(port)
        };

        let result = tokio::time::timeout(Duration::from_secs(5), SmtpTransport::new(&settings)?.send(&email)).await;

        assert!(
            matches!(result, Ok(Err(_))),
            "{scheme:?}: still waiting 5 s after a 1 s timeout"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_late_reply_does_not_cost_the_next_email(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let count = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let count = Arc::clone(&count);
            tokio::spawn(async move {
                let (reader, mut writer) = stream.into_split();
                let mut lines = BufReader::new(reader).lines();
                let mut in_data = false;

                let _ = writer.write_all(b"220 test ESMTP\r\n").await;
                while let Ok(Some(line)) = lines.next_line().await {
                    if in_data {
                        if line == "." {
                            in_data = false;
                            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                                tokio::time::sleep(Duration::from_millis(1500)).await;
                            }
                            let _ = writer.write_all(b"250 queued\r\n").await;
                        }
                        continue;
                    }
                    let reply: &[u8] = if line.to_ascii_uppercase().starts_with("DATA") {
                        in_data = true;
                        b"354 go ahead\r\n"
                    } else {
                        b"250 ok\r\n"
                    };
                    let _ = writer.write_all(reply).await;
                }
            });
        }
    });
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    let refused = transport.send(&email).await.unwrap_err().to_string();
    assert!(refused.contains("didn't answer within 1s"), "{refused}");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let next = transport.send(&email).await;

    assert!(next.is_ok(), "the email after a timeout failed: {next:?}");

    Ok(())
}

#[laravel::test]
async fn an_accepted_email_counts_as_sent_even_if_the_server_ignores_quit(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut in_data = false;

        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while let Ok(Some(line)) = lines.next_line().await {
            if in_data {
                if line == "." {
                    in_data = false;
                    let _ = writer.write_all(b"250 queued\r\n").await;
                }
                continue;
            }
            let command = line.to_ascii_uppercase();
            if command.starts_with("QUIT") {
                std::future::pending::<()>().await;
            }
            let reply: &[u8] = if command.starts_with("DATA") {
                in_data = true;
                b"354 go ahead\r\n"
            } else {
                b"250 ok\r\n"
            };
            let _ = writer.write_all(reply).await;
        }
    });
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    let result = transport.send(&email).await;

    assert!(
        result.is_ok(),
        "the server queued the email, a retry would send it twice: {result:?}"
    );

    Ok(())
}

/// Answers one connection until the client hangs up, and never replies to QUIT, nor after `DATA` when `accept` is
/// false.
async fn a_server_that_holds_on(accept: bool) -> laravel::Result<(u16, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let server = tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut in_data = false;

        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while let Ok(Some(line)) = lines.next_line().await {
            if in_data {
                if line == "." {
                    in_data = false;
                    if accept {
                        let _ = writer.write_all(b"250 queued\r\n").await;
                    }
                }
                continue;
            }
            let command = line.to_ascii_uppercase();
            if command.starts_with("QUIT") {
                continue;
            }
            let reply: &[u8] = if command.starts_with("DATA") {
                in_data = true;
                b"354 go ahead\r\n"
            } else {
                b"250 ok\r\n"
            };
            let _ = writer.write_all(reply).await;
        }
    });

    Ok((port, server))
}

#[laravel::test]
async fn a_server_that_ignores_quit_is_not_kept_connected(_app: Application) -> laravel::Result<()> {
    let (port, server) = a_server_that_holds_on(true).await?;
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    transport.send(&email).await.unwrap();

    assert!(
        tokio::time::timeout(Duration::from_secs(3), server).await.is_ok(),
        "the connection is still open 3 s after QUIT went unanswered, with a 1 s timeout"
    );

    Ok(())
}

#[laravel::test]
async fn a_timed_out_connection_is_closed(_app: Application) -> laravel::Result<()> {
    let (port, server) = a_server_that_holds_on(false).await?;
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    let refused = transport.send(&email).await.unwrap_err().to_string();
    assert!(refused.contains("didn't answer within 1s"), "{refused}");

    assert!(
        tokio::time::timeout(Duration::from_secs(3), server).await.is_ok(),
        "the connection is still open 3 s after the 1 s timeout"
    );

    Ok(())
}

#[laravel::test]
async fn a_tls_handshake_that_hangs_runs_into_the_timeout(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let upgrading = Arc::new(AtomicUsize::new(0));
    let handshakes = Arc::clone(&upgrading);
    let server = tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut reader = BufReader::new(reader);
        let mut line = String::new();

        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while reader.read_line(&mut line).await.is_ok_and(|read| read > 0) {
            let command = line.to_ascii_uppercase();
            line.clear();
            if command.starts_with("EHLO") {
                let _ = writer.write_all(b"250-test\r\n250 STARTTLS\r\n").await;
            } else if command.starts_with("STARTTLS") {
                handshakes.fetch_add(1, Ordering::SeqCst);
                let _ = writer.write_all(b"220 ready\r\n").await;
                let mut hello = Vec::new();
                let _ = reader.read_to_end(&mut hello).await;
                return;
            }
        }
    });
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    let result = tokio::time::timeout(Duration::from_secs(5), transport.send(&email)).await;

    assert_eq!(
        upgrading.load(Ordering::SeqCst),
        1,
        "the client never started the handshake"
    );
    assert!(matches!(result, Ok(Err(_))), "still waiting 5 s after a 1 s timeout");
    assert!(
        tokio::time::timeout(Duration::from_secs(3), server).await.is_ok(),
        "the connection is still open 3 s after the handshake timed out"
    );

    Ok(())
}

/// Answers one connection slowly, counting in `delivered` what it was handed whole, until the client is gone.
async fn slow_server(delivered: &Arc<AtomicUsize>) -> laravel::Result<(u16, JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let queued = Arc::clone(delivered);
    let server = tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut in_data = false;
        let slowly = Duration::from_millis(400);

        tokio::time::sleep(slowly).await;
        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while let Ok(Some(line)) = lines.next_line().await {
            if in_data {
                if line == "." {
                    in_data = false;
                    queued.fetch_add(1, Ordering::SeqCst);
                    let _ = writer.write_all(b"250 queued\r\n").await;
                }
                continue;
            }
            tokio::time::sleep(slowly).await;
            let reply: &[u8] = if line.to_ascii_uppercase().starts_with("DATA") {
                in_data = true;
                b"354 go ahead\r\n"
            } else {
                b"250 ok\r\n"
            };
            let _ = writer.write_all(reply).await;
        }
    });

    Ok((port, server))
}

// Sent to the end, the same server takes the email; given up on halfway, the connection closes and it never does.
#[laravel::test]
async fn an_email_given_up_on_is_not_delivered_later(_app: Application) -> laravel::Result<()> {
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;

    for (patience, takes) in [(Duration::from_secs(60), 1), (Duration::from_millis(900), 0)] {
        let delivered = Arc::new(AtomicUsize::new(0));
        let (port, server) = slow_server(&delivered).await?;
        let transport = SmtpTransport::new(&settings(port))?;

        let sent = tokio::time::timeout(patience, transport.send(&email)).await;
        tokio::time::timeout(Duration::from_secs(60), server).await??;

        assert_eq!(matches!(sent, Ok(Ok(_))), takes == 1, "{patience:?}: {sent:?}");
        assert_eq!(
            delivered.load(Ordering::SeqCst),
            takes,
            "{patience:?}: an email its job gave up on is sent again by the retry"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_server_that_falls_silent_at_any_step_runs_into_the_timeout(_app: Application) -> laravel::Result<()> {
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;

    for step in ["EHLO", "MAIL FROM", "RCPT TO", "DATA"] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let delivered = Arc::new(AtomicUsize::new(0));
        let queued = Arc::clone(&delivered);
        let server = tokio::spawn(async move {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (reader, mut writer) = stream.into_split();
            let mut lines = BufReader::new(reader).lines();
            let mut in_data = false;

            let _ = writer.write_all(b"220 test ESMTP\r\n").await;
            while let Ok(Some(line)) = lines.next_line().await {
                if in_data {
                    if line == "." {
                        queued.fetch_add(1, Ordering::SeqCst);
                    }
                    continue;
                }
                let command = line.to_ascii_uppercase();
                if command.starts_with(step) {
                    continue;
                }
                let reply: &[u8] = if command.starts_with("DATA") {
                    in_data = true;
                    b"354 go ahead\r\n"
                } else {
                    b"250 ok\r\n"
                };
                let _ = writer.write_all(reply).await;
            }
        });
        let transport = SmtpTransport::new(&Settings {
            timeout: Duration::from_secs(1),
            ..settings(port)
        })?;

        let result = tokio::time::timeout(Duration::from_secs(5), transport.send(&email)).await;

        assert!(
            matches!(result, Ok(Err(_))),
            "{step}: still waiting 5 s after a 1 s timeout"
        );
        assert!(
            tokio::time::timeout(Duration::from_secs(3), server).await.is_ok(),
            "{step}: the connection is still open 3 s after the timeout"
        );
        assert_eq!(
            delivered.load(Ordering::SeqCst),
            0,
            "{step}: an email it failed was queued"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_reply_that_trickles_in_forever_runs_into_the_timeout(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let server = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        loop {
            for byte in b"220-still greeting\r\n" {
                if stream.write_all(&[*byte]).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    });
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    let result = tokio::time::timeout(Duration::from_secs(5), transport.send(&email)).await;

    assert!(matches!(result, Ok(Err(_))), "still reading 5 s after a 1 s timeout");
    assert!(
        tokio::time::timeout(Duration::from_secs(3), server).await.is_ok(),
        "the connection is still open 3 s after the timeout"
    );

    Ok(())
}

#[laravel::test]
async fn a_reply_slipped_in_before_the_tls_handshake_ends_the_connection(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let after_starttls = Arc::new(Mutex::new(Vec::<u8>::new()));
    let seen = Arc::clone(&after_starttls);
    let server = tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut reader = BufReader::new(reader);
        let mut line = String::new();

        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while reader.read_line(&mut line).await.is_ok_and(|read| read > 0) {
            let command = line.to_ascii_uppercase();
            line.clear();
            if command.starts_with("EHLO") {
                let _ = writer.write_all(b"250-test\r\n250 STARTTLS\r\n").await;
            } else if command.starts_with("STARTTLS") {
                let _ = writer
                    .write_all(b"220 ready\r\n250-injected\r\n250 AUTH PLAIN\r\n")
                    .await;
                let mut rest = Vec::new();
                let _ = reader.read_to_end(&mut rest).await;
                if let Ok(mut seen) = seen.lock() {
                    *seen = rest;
                }
                return;
            }
        }
    });
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(1),
        ..settings(port)
    })?;

    let result = tokio::time::timeout(Duration::from_secs(5), transport.send(&email)).await;

    assert!(matches!(result, Ok(Err(_))), "the injected reply was trusted");
    assert!(
        tokio::time::timeout(Duration::from_secs(3), server).await.is_ok(),
        "the connection is still open"
    );
    let seen = after_starttls
        .lock()
        .map_err(|poisoned| laravel::Error::msg(poisoned.to_string()))?;
    assert!(
        !String::from_utf8_lossy(&seen)
            .to_ascii_uppercase()
            .contains("MAIL FROM"),
        "the client went on in plain text after STARTTLS"
    );

    Ok(())
}

#[laravel::test]
async fn an_accepted_email_is_reported_before_the_worker_gives_up_on_quit(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let delivered = Arc::new(AtomicUsize::new(0));
    let queued = Arc::clone(&delivered);
    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut in_data = false;
        let slowly = Duration::from_millis(300);

        let _ = writer.write_all(b"220 test ESMTP\r\n").await;
        while let Ok(Some(line)) = lines.next_line().await {
            if in_data {
                if line == "." {
                    in_data = false;
                    tokio::time::sleep(slowly).await;
                    queued.fetch_add(1, Ordering::SeqCst);
                    let _ = writer.write_all(b"250 queued\r\n").await;
                }
                continue;
            }
            let command = line.to_ascii_uppercase();
            if command.starts_with("QUIT") {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(slowly).await;
            let reply: &[u8] = if command.starts_with("DATA") {
                in_data = true;
                b"354 go ahead\r\n"
            } else {
                b"250 ok\r\n"
            };
            let _ = writer.write_all(reply).await;
        }
    });
    let email = rendered(Message::new().subject("Testmail").text("Hallo")).await?;
    let transport = SmtpTransport::new(&Settings {
        timeout: Duration::from_secs(2),
        ..settings(port)
    })?;

    // The worker's own limit: well above the time to acceptance, below twice the mail timeout.
    let job = tokio::time::timeout(Duration::from_secs(3), transport.send(&email)).await;

    assert_eq!(delivered.load(Ordering::SeqCst), 1);
    assert!(
        matches!(job, Ok(Ok(_))),
        "the server queued the email, but the worker cut the send off while it waited for QUIT, so the retry sends it twice"
    );

    Ok(())
}

#[test]
fn debug_output_of_the_settings_hides_the_password() {
    let login = Login {
        username: "mailer".to_owned(),
        password: "correct horse".to_owned(),
    };

    assert_eq!(
        format!("{login:?}"),
        r#"Login { username: "mailer", password: "[removed]" }"#
    );
}
