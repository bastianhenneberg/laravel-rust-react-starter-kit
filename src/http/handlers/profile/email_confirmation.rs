use laravel::inertia;
use laravel::prelude::*;
use laravel_rust_support::text;
use laravel_rust_wayfinder::Page;

use crate::actions::email_change;
use crate::http::handlers::profile;
use crate::http::toast::Toast;
use crate::mail;
use crate::models::User;

#[laravel::query]
#[derive(Debug)]
pub struct Link {
    #[default]
    email: String,
}

/// The new address, to confirm with a button: opening the link alone changes nothing.
#[derive(Page)]
#[page("profile/ConfirmEmail")]
struct Edit {
    email: String,
    action: String,
}

/// A link that expired, was used, or isn't this account's.
#[derive(Page)]
#[page("profile/EmailLinkInvalid")]
struct LinkInvalid {
    /// How long a new link works.
    minutes: u64,
}

// Only the account that asked confirms, signed in: the mailbox alone isn't enough.
pub async fn edit(
    Authenticated(me): Authenticated<User>,
    user: User,
    Query(Link { email }): Query<Link>,
    request: Request,
) -> laravel::Result<inertia::Page> {
    if !request.has_valid_signature() || user.id != me.id || !email_change::is_link_valid(&me, &email) {
        return Ok(LinkInvalid {
            minutes: mail::LINK_MINUTES,
        }
        .render());
    }

    Ok(Edit {
        email,
        action: request.uri().to_string(),
    }
    .render())
}

pub async fn update(
    Authenticated(me): Authenticated<User>,
    user: User,
    Query(Link { email }): Query<Link>,
    request: Request,
) -> laravel::Result<Redirect> {
    // A link that expired while its page stood open, or isn't this account's, gets the page that says so.
    if !request.has_valid_signature() || user.id != me.id {
        return Ok(Redirect::to(request.uri().to_string()));
    }

    email_change::confirm(&me, &email, &request).await?;

    Toast::success(text!("New address confirmed. From now on you sign in with it.")).flash()?;

    Ok(redirect!(profile::edit))
}
