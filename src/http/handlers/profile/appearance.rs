use laravel::prelude::*;
use laravel_rust_support::text;

use crate::actions::profile::{self, ChosenAppearance};
use crate::http::toast::Toast;
use crate::models::User;

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ChosenAppearance>,
) -> laravel::Result<Redirect> {
    profile::change_appearance(user, input.appearance).await?;

    Toast::success(text!("Appearance saved.")).flash()?;

    Ok(Redirect::back())
}
