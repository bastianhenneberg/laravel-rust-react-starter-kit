use std::time::Duration;

use laravel::db;
use laravel::lang;
use laravel::mail::{self, Address};
use laravel::model::update;
use laravel::prelude::*;
use laravel::rate_limit::Limit;
use laravel::url;
use laravel::validation::invalid;
use laravel_rust_authentication::{Methods, Sudo, security_log, sessions};
use laravel_rust_localization::in_locale_of;

use crate::features::MailStatus;
use crate::http::handlers::profile;
use crate::http::handlers::profile::email_confirmation;
use crate::mail::{AddressMoved, ConfirmNewEmail, EmailChangeRequested, EmailTaken, LINK_MINUTES};
use crate::models::User;
use crate::support::throttle;

/// At most one email a minute about an account's new address, so nobody floods a mailbox with them.
const MAILS_PER_ACCOUNT: Limit = Limit::per_minute(1);

/// What asking for a new address did.
#[derive(Debug, PartialEq, Eq)]
pub enum Requested {
    /// The address is the one in use.
    Unchanged,
    /// Without email verification in effect, the address changed right away.
    Changed,
    /// The address waits for its link; until then the old one counts.
    Pending,
}

/// Saves `name` and moves `user` to `email`, once they confirmed who they are in this browser (`sudo`), so a session
/// someone else holds isn't enough.
///
/// With email verification in effect, the address only waits until a link sent there confirms it, and the old address
/// hears about it. Whether another account has the address never shows before the confirmation, and while waiting not
/// at all: that address gets a note instead of a link.
pub async fn request(
    user: &mut User,
    name: &str,
    email: &str,
    sudo: Option<&Sudo<'_, User>>,
    request: &Request,
) -> laravel::Result<Requested> {
    if email == user.email {
        db::transaction(async |_| update!(user { name: name }).await).await?;
        return Ok(Requested::Unchanged);
    }
    let Some(sudo) = sudo else {
        invalid!(email => lang::get!("Confirm your password first."));
    };

    // A link that can't go out would leave the address waiting for ever.
    let mail_works = MailStatus::current().await?.is_working();
    if !Methods::in_effect().await?.email_verification() || !mail_works {
        let from = user.email.clone();
        // A move without its log entry would be the silent move the entry exists to prevent.
        db::transaction(async |_| {
            change_now(user, name, email).await?;
            security_log::address_changed(&*user, sudo, request).await
        })
        .await?;
        if mail_works {
            queue_address_moved(user, &from, None).await?;
        }
        return Ok(Requested::Changed);
    }

    if let Some(wait) = mail_throttled(user).await? {
        invalid!(email => wait);
    }
    db::transaction(async |_| {
        update!(user {
            name: name,
            pending_email: Some(email),
        })
        .await
    })
    .await?;
    send_link(user, email).await?;
    in_locale_of(
        user,
        mail::to(&*user).queue(EmailChangeRequested {
            masked: masked(email),
            profile: route!(profile::edit)?,
            reset: forgot_password_page().await?,
        }),
    )
    .await?;

    Ok(Requested::Pending)
}

/// Sends the waiting address a new link, when the last one expired or got lost.
pub async fn resend(user: &User) -> laravel::Result<()> {
    let Some(email) = user.pending_email.as_deref() else {
        invalid!(pending_email => lang::get!("No new address is awaiting confirmation."));
    };
    // Named under `pending_email`: the profile shows it beneath the buttons that resend.
    if let Some(wait) = mail_throttled(user).await? {
        invalid!(pending_email => wait);
    }

    send_link(user, email).await
}

/// Drops the waiting address, which kills every link sent to it.
pub async fn discard(user: &mut User) -> laravel::Result<()> {
    db::transaction(async |_| {
        update!(user {
            pending_email: None::<String>
        })
        .await
    })
    .await
}

/// Whether a link for `email` may still confirm it for `user`: only the newest address asked for counts.
#[must_use]
pub fn is_link_valid(user: &User, email: &str) -> bool {
    user.pending_email.as_deref() == Some(email)
}

/// Makes the waiting `email` the account's address, verified, if it is still the one waiting and no other account took
/// it meanwhile.
///
/// Reset links sent to the old address die with it, as the framework ties them to the address. The account's security
/// log shows the move, as it shows one made right away: the link stands in for the sudo asked for then.
pub async fn confirm(user: &User, email: &str, request: &Request) -> laravel::Result<()> {
    if !is_link_valid(user, email) {
        invalid!(email => lang::get!("This link no longer works."));
    }

    // Decided in one statement, so a link for an older address, a second click or an account taking the address
    // in between all change nothing; two accounts confirming at once leave it to the unique index.
    let now = laravel::now();
    db::transaction(async |_| {
        let moved = db::query!(
            "UPDATE users SET email = pending_email, pending_email = NULL, email_verified_at = {now}, updated_at = {now}
                WHERE id = {user.id} AND pending_email = {email}
                AND NOT EXISTS (SELECT 1 FROM users AS other WHERE other.email = {email})
                RETURNING *"
        )
        .select_as::<User>()
        .await;

        let moved = match moved {
            Ok(mut moved) => moved.pop(),
            Err(error) if db::is_unique_violation(&error) => {
                invalid!(email => lang::get!("This address already belongs to another account."))
            }
            Err(error) => return Err(error),
        };
        let Some(moved) = moved else {
            if is_link_valid(&User::find_or_fail(user.id).await?, email) {
                invalid!(email => lang::get!("This address already belongs to another account."));
            }
            invalid!(email => lang::get!("This link no longer works."));
        };

        laravel_rust_audit::audit_updated(user, &moved).await?;
        security_log::address_confirmed(&moved, request).await
    })
    .await
}

async fn change_now(user: &mut User, name: &str, email: &str) -> laravel::Result<()> {
    if User::query().filter(User::email.eq(email)).exists().await? {
        invalid!(email => lang::get!("This address already belongs to another account."));
    }

    let changed = update!(user {
        name: name,
        email: email,
        pending_email: None::<String>,
    })
    .await;

    match changed {
        Err(error) if db::is_unique_violation(&error) => {
            invalid!(email => lang::get!("This address already belongs to another account."))
        }
        changed => changed,
    }
}

/// Tells the old address `from`, while mail works, that `user` signs in with another one now: if nobody there expected
/// it, someone else may reset the password at the new one. `by` names whoever moved someone else's account; their owner
/// gets no name.
pub(crate) async fn tell_old_address(user: &User, from: &str, by: Option<String>) -> laravel::Result<()> {
    if !MailStatus::current().await?.is_working() {
        return Ok(());
    }

    queue_address_moved(user, from, by).await
}

async fn queue_address_moved(user: &User, from: &str, by: Option<String>) -> laravel::Result<()> {
    in_locale_of(
        user,
        mail::to(from).queue(AddressMoved {
            masked: masked(&user.email),
            by,
            at: laravel::now().strftime("%Y-%m-%d %H:%M %Z").to_string(),
        }),
    )
    .await
}

/// The page to ask for a reset link, while resetting is possible.
async fn forgot_password_page() -> laravel::Result<Option<String>> {
    if !Methods::in_effect().await?.password_reset() {
        return Ok(None);
    }

    laravel::url::route(laravel_rust_authentication::passwords::create, ()).map(Some)
}

/// Counts an email about the account's new address, or says how long to wait for the next one.
async fn mail_throttled(user: &User) -> laravel::Result<Option<String>> {
    let key = format!("email-change-mail:{}", user.id);

    Ok(throttle::attempt(&key, MAILS_PER_ACCOUNT)
        .await?
        .map(|seconds| lang::get!("Just sent. Please try again in :seconds s.", seconds = seconds)))
}

// The address of another account gets a note rather than a link, in its owner's language, so asking never tells
// whether it is taken.
async fn send_link(user: &User, email: &str) -> laravel::Result<()> {
    if let Some(owner) = User::query().filter(User::email.eq(email)).first().await? {
        return in_locale_of(
            &owner,
            mail::to(&owner).queue(EmailTaken {
                login: laravel::url::route(sessions::create, ())?,
            }),
        )
        .await;
    }

    let url = url::temporary_signed_route(
        email_confirmation::edit,
        Duration::from_mins(LINK_MINUTES),
        [("user", user.id.to_string()), ("email", email.to_owned())],
    )?;

    in_locale_of(
        user,
        mail::to(Address::new(email).with_name(&user.name)).queue(ConfirmNewEmail {
            url,
            minutes: LINK_MINUTES,
        }),
    )
    .await
}

/// `anna@example.com` as `a…@example.com`: enough to recognize one's own address, too little to learn a new one.
pub(crate) fn masked(email: &str) -> String {
    let (local, domain) = email.split_once('@').unwrap_or((email, ""));
    let first: String = local.chars().take(1).collect();

    format!("{first}…@{domain}")
}

#[cfg(test)]
mod tests {
    use super::masked;

    #[test]
    fn masking_keeps_the_first_letter_and_the_domain() {
        assert_eq!(masked("anna@example.com"), "a…@example.com");
        assert_eq!(masked("ä@example.org"), "ä…@example.org");
    }
}
