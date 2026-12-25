use laravel::prelude::*;

use crate::actions::profile::{self, ChosenLocale};
use crate::http::toast::Toast;
use crate::models::User;
use crate::text::text;

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ChosenLocale>,
) -> laravel::Result<Redirect> {
    profile::change_locale(user, input.locale.as_deref()).await?;

    Toast::success(text!("Language saved.")).flash()?;

    Ok(Redirect::back())
}
