use laravel::prelude::*;

use crate::actions::super_admin;
use crate::actions::through::{Browser, Through};
use crate::http::toast::Toast;
use crate::models::User;

pub async fn store(session: Browser, user: User) -> laravel::Result<Redirect> {
    super_admin::grant(Through::browser(&session), user).await?;
    Toast::success("app.users.super_admin_granted").flash()?;

    Ok(Redirect::back())
}

pub async fn destroy(session: Browser, user: User) -> laravel::Result<Redirect> {
    super_admin::revoke(Through::browser(&session), user).await?;
    Toast::success("app.users.super_admin_revoked").flash()?;

    Ok(Redirect::back())
}
