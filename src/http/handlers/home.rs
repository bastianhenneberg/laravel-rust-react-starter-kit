use laravel::prelude::*;
use laravel_rust_wayfinder::Page;

use crate::administration;
use crate::models::User;
use crate::modules;

/// The page for someone with neither a module nor the administration to land in.
#[derive(Page)]
#[page("Home")]
struct Home;

// There is no page of its own to come home to: users land in the module they used last, else in the administration...
#[laravel::auth::page(home)]
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if let Some(module) = modules::landing(&user).await? {
        return Ok(Redirect::to(module.home()).into_response());
    }

    if let Some(page) = administration::navigation(&user).await?.into_iter().next() {
        return Ok(Redirect::to(page.href).into_response());
    }

    Ok(Home.render().into_response())
}
