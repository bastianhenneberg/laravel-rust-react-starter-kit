//! How the application mounts the sign-in package: its own routes stay behind the package's checks, and the package's
//! pages with secrets stay out of every cache.

use app::http::handlers::profile;
use app::models::User;
use laravel::auth::Auth;
use laravel::mail;
use laravel::model::create;
use laravel::routing::Router;
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;

/// Signs Ada in with the framework's `Auth::login`, past the package, as other code of the application could.
async fn around(auth: Auth<User>) -> laravel::Result<StatusCode> {
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    auth.login(&ada).await?;

    Ok(StatusCode::NO_CONTENT)
}

fn with_a_way_around() -> Application {
    app::testing::with_web_routes(|route: &mut Router| {
        route.get("/around-the-sign-in", around);
    })
}

// A session signed in past the package has no second factor behind it: the package's check in the `web` group ends
// it on the application's own pages too...
#[laravel::test(app = with_a_way_around)]
async fn an_app_route_is_guarded_by_the_marker(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    create!(User::factory() { email: "ada@example.com", password: "ein-langes-passwort" }).await?;

    let around = app.get("/around-the-sign-in").await;
    around.assert_no_content();
    app.get(route!(profile::edit)?)
        .with_cookies_from(&around)
        .await
        .assert_redirect_to(route!(sessions::create)?)
        .assert_guest();

    // ...while the package's own sign-in passes.
    let signed_in = app
        .post(route!(sessions::store::<User>)?)
        .json(json!({ "email": "ada@example.com", "password": "ein-langes-passwort" }))
        .await;
    signed_in.assert_no_content();
    app.get(route!(profile::edit)?)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();

    Ok(())
}

// ASVS 8.2.1: the package's pages that show a secret once (the setup's secret, recovery codes, a link's token in the
// fragment) carry the application's `no-store`, for guests and for the signed in alike...
#[laravel::test]
async fn pages_with_secrets_are_no_store(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "ada@example.com", password: "ein-langes-passwort" }).await?;
    let signed_in = app
        .post(route!(sessions::store::<User>)?)
        .json(json!({ "email": "ada@example.com", "password": "ein-langes-passwort" }))
        .await;
    signed_in.assert_no_content();

    for page in ["/profile/security", "/profile/two-factor", "/new-recovery-code"] {
        let response = app.get(page).with_cookies_from(&signed_in).await;
        assert_eq!(response.header("cache-control"), Some("no-store"), "{page}");
    }
    for page in [
        "/reset-password",
        "/register/confirmation",
        "/two-factor-challenge",
        "/login",
    ] {
        let response = app.get(page).await;
        assert_eq!(response.header("cache-control"), Some("no-store"), "{page}");
    }

    Ok(())
}
