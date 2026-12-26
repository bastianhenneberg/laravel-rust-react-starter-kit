use laravel::prelude::*;
use laravel_rust_support::text;

use crate::avatar;
use crate::http::toast::Toast;
use crate::models::{User, UserPolicy};

pub async fn destroy(Authenticated(me): Authenticated<User>, mut user: User) -> laravel::Result<Redirect> {
    me.authorize(UserPolicy::update, &user).await?;

    avatar::remove(&mut user).await?;

    Toast::success(text!("Profile picture removed.")).flash()?;

    Ok(Redirect::back())
}
