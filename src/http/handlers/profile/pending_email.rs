use laravel::prelude::*;
use laravel_rust_support::text;

use crate::actions::email_change;
use crate::http::toast::Toast;
use crate::models::User;

pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    email_change::resend(&user).await?;

    Toast::success(text!("A new link went to the new address.")).flash()?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(mut user): Authenticated<User>) -> laravel::Result<Redirect> {
    email_change::discard(&mut user).await?;

    Toast::success(text!("Change discarded. The current address stays.")).flash()?;

    Ok(Redirect::back())
}
