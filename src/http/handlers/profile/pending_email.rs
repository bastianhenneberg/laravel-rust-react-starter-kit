use laravel::prelude::*;

use crate::actions::email_change;
use crate::http::toast::Toast;
use crate::models::User;

pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    email_change::resend(&user).await?;

    Toast::success("app.email_change.link_sent").flash()?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(mut user): Authenticated<User>) -> laravel::Result<Redirect> {
    email_change::discard(&mut user).await?;

    Toast::success("app.email_change.discarded").flash()?;

    Ok(Redirect::back())
}
