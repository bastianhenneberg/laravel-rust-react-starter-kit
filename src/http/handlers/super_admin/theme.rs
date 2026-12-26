use laravel::inertia;
use laravel::prelude::*;
use laravel_rust_support::text;
use laravel_rust_wayfinder::Page;

use crate::features::Theme;
use crate::http::toast::Toast;

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct ChosenTheme {
    theme: Theme,
}

/// The installation's color scheme; the one that is on comes with every page as the shared `theme`.
#[derive(Page)]
#[page("super-admin/Theme")]
struct Edit {
    choices: &'static [Theme],
    action: String,
}

pub async fn edit() -> laravel::Result<inertia::Page> {
    Ok(Edit {
        choices: &Theme::ALL,
        action: route!(update)?,
    }
    .render())
}

pub async fn update(Valid(input): Valid<ChosenTheme>) -> laravel::Result<Redirect> {
    input.theme.choose().await?;

    Toast::success(text!("Theme saved.")).flash()?;

    Ok(redirect!(edit))
}
