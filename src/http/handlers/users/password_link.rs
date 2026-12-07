use laravel::auth::Passwords;
use laravel::prelude::*;
use laravel::validation::invalid;
use laravel_rust_authentication::passwords::FirstPasswordLink;
use laravel_rust_localization::trans;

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
        FirstPasswordLink::Wait { seconds } => Toast::error("app.users.password_link_throttled")
            .replacing("seconds", seconds)
            .flash()?,
        FirstPasswordLink::Sent => Toast::success("app.users.password_link_sent").flash()?,
        _ => invalid!(password_link => trans("validation.password_link_not_waiting")),
    }

    Ok(Redirect::back())
}
