use laravel::prelude::*;

use crate::avatar;
use crate::http::toast::Toast;
use crate::models::{User, UserPolicy};

pub async fn destroy(Authenticated(me): Authenticated<User>, mut user: User) -> laravel::Result<Redirect> {
    me.authorize(UserPolicy::update, &user).await?;

    avatar::remove(&mut user).await?;

    Toast::success("app.users.avatar_removed").flash()?;

    Ok(Redirect::back())
}
