use laravel::inertia::{self, HttpResponse};
use laravel::prelude::*;

use super::modules;
use crate::features::Devtools;
use crate::http::toast::Toast;

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct Shown {
    shown: bool,
}

pub async fn update(Valid(input): Valid<Shown>) -> laravel::Result<HttpResponse> {
    laravel::abort_unless(Devtools::is_available(), 404)?;

    Devtools::show(input.shown).await?;

    Toast::success(if input.shown {
        "app.super_admin.devtools.shown"
    } else {
        "app.super_admin.devtools.hidden"
    })
    .flash()?;

    // The toolbar's launcher is part of the page's HTML, which an Inertia visit doesn't load again.
    inertia::location(route!(modules::index)?)
}
