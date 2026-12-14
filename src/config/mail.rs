use std::time::Duration;

use laravel::config::mail::{Mail, MailerConfig};
use laravel::config::{self, Env};

use crate::support::smtp;

/// The `smtp` server for the test email.
///
/// The super admin waits for that answer, so a slow server gets less time than a queued email would; as the server's
/// own timeout, it ends before QUIT, so an accepted email still counts as sent...
pub const SMTP_TEST: &str = "smtp-test";

const SMTP_TEST_TIMEOUT: Duration = Duration::from_secs(10);

#[config::section]
fn mail(env: &Env) -> Mail {
    let mut mail = Mail::from_env(env);
    let smtp = smtp::Settings::from_env(env);

    mail.add_mailer(
        SMTP_TEST,
        MailerConfig::custom(smtp::DRIVER).settings(smtp::Settings {
            timeout: smtp.timeout.min(SMTP_TEST_TIMEOUT),
            ..smtp.clone()
        }),
    );
    mail.add_mailer("smtp", MailerConfig::custom(smtp::DRIVER).settings(smtp));

    mail
}
