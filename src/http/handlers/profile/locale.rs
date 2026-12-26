use laravel::prelude::*;
use laravel_rust_support::text;

use crate::actions::profile::{self, ChosenLocale};
use crate::http::toast::Toast;
use crate::models::User;

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ChosenLocale>,
) -> laravel::Result<Redirect> {
    profile::change_locale(user, input.locale.as_deref()).await?;

    Toast::success(text!("Language saved.")).flash()?;

    Ok(Redirect::back())
}
