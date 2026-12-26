use laravel::auth::Passwords;
use laravel::lang;
use laravel::prelude::*;
use laravel::validation::invalid;
use laravel_rust_authentication::passwords::FirstPasswordLink;
use laravel_rust_support::text;

use crate::actions::through::{Browser, Through};
use crate::actions::users;
use crate::http::toast::Toast;
use crate::models::{User, UserPolicy};

pub async fn store(
    session: Browser,
    user: User,
    passwords: Passwords<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    session.authorize(UserPolicy::update, &user).await?;

    match users::send_password_link(Through::browser(&session), &passwords, &user, &request).await? {
        FirstPasswordLink::Wait { seconds } => Toast::error(text!("Just sent. Please try again in :seconds s."))
            .replacing("seconds", seconds)
            .flash()?,
        FirstPasswordLink::Sent => {
            Toast::success(text!("A new link to choose a password went to the address.")).flash()?;
        }
        _ => invalid!(password_link => lang::get!("This account isn't waiting for a password.")),
    }

    Ok(Redirect::back())
}
