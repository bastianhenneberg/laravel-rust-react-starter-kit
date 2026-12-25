use laravel::prelude::*;

use crate::actions::super_admin;
use crate::actions::through::{Browser, Through};
use crate::http::toast::Toast;
use crate::models::User;
use crate::text::text;

pub async fn store(session: Browser, user: User) -> laravel::Result<Redirect> {
    super_admin::grant(Through::browser(&session), user).await?;
    Toast::success(text!("The user is now a super admin.")).flash()?;

    Ok(Redirect::back())
}

pub async fn destroy(session: Browser, user: User) -> laravel::Result<Redirect> {
    super_admin::revoke(Through::browser(&session), user).await?;
    Toast::success(text!("The user is no longer a super admin.")).flash()?;

    Ok(Redirect::back())
}
