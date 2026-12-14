use laravel::mail;
use laravel::rate_limit::Limit;

use crate::config::mail::SMTP_TEST;
use crate::features::MailStatus;
use crate::mail::TestMail;
use crate::models::User;
use crate::support::{smtp, throttle};

const LIMIT: Limit = Limit::per_minute(3);

/// How a test email went.
#[derive(Debug)]
pub enum Sent {
    Delivered,
    /// The mail server refused it, for this reason.
    Failed(String),
    /// Too many were asked for; the next may go in this many seconds.
    Wait(u64),
}

/// Sends a test email to `user`, at most three a minute, and keeps whether this installation can send email.
///
/// Sent while the super admin waits, not queued, because the answer is the point: whether the mail server takes
/// email from this installation.
pub async fn send(user: &User) -> laravel::Result<Sent> {
    if let Some(seconds) = throttle::attempt(&format!("test-mail:{}", user.id), LIMIT).await? {
        return Ok(Sent::Wait(seconds));
    }

    let config = &laravel::config().mail;
    let through_smtp = config
        .mailers
        .get(&config.default)
        .is_some_and(|mailer| mailer.driver() == smtp::DRIVER);
    let pending = mail::to(user);
    let pending = if through_smtp {
        pending.mailer(SMTP_TEST)
    } else {
        pending
    };

    Ok(match pending.send(TestMail).await {
        Ok(_) => {
            MailStatus::passed_test().await?;
            Sent::Delivered
        }
        Err(error) => {
            tracing::warn!(%error, "the test email failed");
            MailStatus::failed_test().await?;
            Sent::Failed(error.to_string())
        }
    })
}
