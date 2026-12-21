//! A request that asks for JSON gets no frame (its queries: `query_budgets::json_requests`), and a page it still ends
//! on renders without it.

use app::http::handlers::{home, profile};
use app::models::User;
use laravel::testing::prelude::*;

// A script's JSON request to a page, or a JSON form whose redirect ends on one, still gets the page, in the visitor's
// language, though without the theme the frame would have named.
#[laravel::test]
async fn a_page_asked_for_json_still_renders(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (page, language) in [(route!(home::show)?, "de"), (route!(profile::edit)?, "en")] {
        app.get(&page)
            .header("accept", "application/json")
            .header("accept-language", language)
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_see(&format!("<html lang=\"{language}\" dir=\"ltr\""))
            .assert_dont_see("data-theme=");
    }

    Ok(())
}

// What the browser sends on an Inertia visit, prefetch and partial reloads included.
#[laravel::test]
async fn an_inertia_visit_keeps_the_frame(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .header("X-Inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.user.email", user.email.as_str())
        .equals("theme", "standard")
        .has("links.logout")
        .has("navigation")
        .has("locale");

    Ok(())
}

// An Inertia visit that also accepts JSON draws a page all the same, so it gets the frame a page needs.
#[laravel::test]
async fn an_inertia_visit_accepting_json_keeps_the_frame(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .header("X-Inertia", "true")
        .header("accept", "application/json")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.user.email", user.email.as_str())
        .equals("theme", "standard")
        .has("links.logout")
        .has("navigation")
        .has("locale");

    Ok(())
}
