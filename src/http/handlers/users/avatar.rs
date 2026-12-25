use laravel::prelude::*;

use crate::avatar;
use crate::http::toast::Toast;
use crate::models::{User, UserPolicy};
use crate::text::text;

pub async fn destroy(Authenticated(me): Authenticated<User>, mut user: User) -> laravel::Result<Redirect> {
    me.authorize(UserPolicy::update, &user).await?;

    avatar::remove(&mut user).await?;

    Toast::success(text!("Profile picture removed.")).flash()?;

    Ok(Redirect::back())
}
