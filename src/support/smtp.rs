use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use laravel::config::Env;
use laravel::mail::{Email, SentMessage, Transport};
use laravel::prelude::*;
use laravel_rust_support::REMOVED;
use lettre::address::Envelope;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::{Credentials, DEFAULT_MECHANISMS};
use lettre::transport::smtp::client::{AsyncSmtpConnection, Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;

/// The name the application registers [`SmtpTransport`] under, as the driver of its mailers.
pub const DRIVER: &str = "smtp";

/// How long a courtesy QUIT may take once the server has accepted the email.
const QUIT_TIMEOUT: Duration = Duration::from_secs(1);

/// Sends email to an SMTP server, such as the installation's mail server or Mailpit in development.
#[derive(Debug)]
pub struct SmtpTransport {
    host: String,
    port: u16,
    tls: Tls,
    credentials: Option<Credentials>,
    timeout: Duration,
    hello: ClientId,
}

/// The `smtp` mailer's server, read from the same `MAIL_*` variables as a Laravel application's.
#[derive(Clone, Debug)]
pub struct Settings {
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
    pub login: Option<Login>,
    pub timeout: Duration,
}

/// The account the app signs in to the server with: a username and a password, never one of them alone.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub username: String,
    pub password: String,
}

/// `smtp` upgrades to TLS when the server offers STARTTLS, `smtps` speaks TLS from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Smtp,
    Smtps,
}

impl SmtpTransport {
    pub fn new(settings: &Settings) -> laravel::Result<Self> {
        let credentials = settings
            .login
            .as_ref()
            .map(|login| Credentials::new(login.username.clone(), login.password.clone()));
        let parameters = TlsParameters::new(settings.host.clone())?;
        let tls = match settings.scheme {
            Scheme::Smtps => Tls::Wrapper(parameters),
            // A password must never cross the wire in plain text, so with one STARTTLS is a must.
            Scheme::Smtp if credentials.is_some() => Tls::Required(parameters),
            Scheme::Smtp => Tls::Opportunistic(parameters),
        };

        Ok(Self {
            host: settings.host.clone(),
            port: settings.port,
            tls,
            credentials,
            timeout: settings.timeout,
            hello: ClientId::default(),
        })
    }

    // Everything up to the server's acceptance runs under one timeout. Giving up before the final "." drops the
    // connection, so the server never sees a complete email and a retry can't deliver it twice. Only a timeout
    // between the "." and the server's 250 stays ambiguous, as it does for every SMTP client (RFC 1047).
    async fn deliver(&self, envelope: &Envelope, message: &[u8]) -> Result<AsyncSmtpConnection, SmtpError> {
        let wrapper = match &self.tls {
            Tls::Wrapper(parameters) => Some(parameters.clone()),
            _ => None,
        };
        let mut connection = AsyncSmtpConnection::connect_tokio1(
            (self.host.as_str(), self.port),
            Some(self.timeout),
            &self.hello,
            wrapper,
            None,
        )
        .await?;

        match &self.tls {
            Tls::Opportunistic(parameters) if connection.can_starttls() => {
                connection.starttls(parameters.clone(), &self.hello).await?;
            }
            Tls::Required(parameters) => connection.starttls(parameters.clone(), &self.hello).await?,
            _ => {}
        }
        if let Some(credentials) = &self.credentials {
            connection.auth(DEFAULT_MECHANISMS, credentials).await?;
        }
        connection.send(envelope, message).await?;

        Ok(connection)
    }
}

impl Transport for SmtpTransport {
    async fn send(&self, email: &Email) -> laravel::Result<SentMessage> {
        let recipients = [email.to(), email.cc(), email.bcc()]
            .concat()
            .iter()
            .map(|address| address.email().parse())
            .collect::<Result<Vec<_>, _>>()?;
        let envelope = Envelope::new(Some(email.from().email().parse()?), recipients)?;
        let message = email.to_mime().await?;

        let mut connection = tokio::time::timeout(self.timeout, self.deliver(&envelope, &message))
            .await
            .with_context(|| format!("the SMTP server didn't answer within {:?}", self.timeout))?
            .context("the SMTP server didn't accept the email")?;

        // The email is accepted; a server that then ignores QUIT must neither fail it, keep the socket, nor hold
        // the job until the worker gives up and retries it.
        let _ = tokio::time::timeout(QUIT_TIMEOUT, connection.quit()).await;

        Ok(SentMessage::new(email.id()))
    }
}

impl Settings {
    pub fn from_env(env: &Env) -> Self {
        let scheme = env.get("MAIL_SCHEME").unwrap_or(Scheme::Smtp);
        let default_port = match scheme {
            Scheme::Smtp => 587,
            Scheme::Smtps => 465,
        };
        // One without the other is a typo; sending without a login would only surface as "relay denied" later.
        let login = match (env.get("MAIL_USERNAME"), env.get("MAIL_PASSWORD")) {
            (Some(username), Some(password)) => Some(Login { username, password }),
            (Some(_), None) => {
                env.require::<String>("MAIL_PASSWORD");
                None
            }
            (None, Some(_)) => {
                env.require::<String>("MAIL_USERNAME");
                None
            }
            (None, None) => None,
        };

        Self {
            scheme,
            host: env.get("MAIL_HOST").unwrap_or_else(|| "127.0.0.1".to_owned()),
            port: env.get("MAIL_PORT").unwrap_or(default_port),
            login,
            timeout: env
                .get::<MailTimeout>("MAIL_TIMEOUT")
                .map_or(Duration::from_secs(10), |MailTimeout(timeout)| timeout),
        }
    }
}

/// `MAIL_TIMEOUT` in whole seconds. The framework's mail delivery job runs under the queue worker's fixed
/// 60-second limit; past it the worker retries a send that may already be accepted. With 50 seconds for the
/// exchange and one for QUIT, the email is settled well before that.
struct MailTimeout(Duration);

impl FromStr for MailTimeout {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.parse::<u64>() {
            Ok(seconds @ 1..=50) => Ok(Self(Duration::from_secs(seconds))),
            _ => Err(
                "expected whole seconds from 1 to 50, so the mail job settles inside the worker's 60 seconds"
                    .to_owned(),
            ),
        }
    }
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Login")
            .field("username", &self.username)
            .field("password", &REMOVED)
            .finish()
    }
}

impl FromStr for Scheme {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "smtp" => Ok(Self::Smtp),
            "smtps" => Ok(Self::Smtps),
            _ => Err("expected `smtp` or `smtps`".to_owned()),
        }
    }
}
