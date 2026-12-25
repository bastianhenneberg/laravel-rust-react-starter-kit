use app::http::handlers::users;
use app::models::User;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use app::testing::{flashed, with_second_factor};
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;
use laravel_rust_permissions::HasPermissions;

// Without `Sec-Fetch-Site: same-origin`, as over plain HTTP or from an older browser, a form needs the session's CSRF
// token, and a session that expired while the form was open no longer has it.
#[laravel::test]
async fn an_expired_inertia_form_goes_back_to_itself_with_a_toast(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;
    let response = app
        .post(route!(sessions::store::<User>)?)
        .header("X-Inertia", "true")
        .header("sec-fetch-site", "cross-site")
        .header("referer", &login)
        .form([("email", "ada@example.com"), ("password", "password")])
        .await;

    response.assert_status(303).assert_redirect_to(&login);
    assert_eq!(
        flashed(&response, "toast"),
        Some(json!({ "type": "info", "message": "The page had expired. Please try again." }))
    );

    Ok(())
}

// A manager may not touch an account that holds more than they do: that 403 stays the error page.
#[laravel::test]
async fn a_refusal_for_lack_of_permission_is_no_expired_page(app: Application) -> laravel::Result<()> {
    let manager = User::factory().create().await?;
    manager.give_permission(&MANAGE_USERS).await?;
    with_second_factor(&manager).await?;
    let stronger = User::factory().create().await?;
    stronger.give_permission(&MANAGE_ROLES).await?;

    let response = app
        .delete(route!(users::avatar::destroy, &stronger)?)
        .acting_as(&manager)
        .header("X-Inertia", "true")
        .header("sec-fetch-site", "same-origin")
        .await;

    response.assert_forbidden();
    assert_eq!(response.header("x-csrf-error"), None);
    assert_eq!(flashed(&response, "toast"), None);

    Ok(())
}

// The check runs before the page knows its user, so the page speaks the browser's language.
#[laravel::test]
async fn an_expired_plain_form_gets_a_page_in_the_visitors_language(app: Application) -> laravel::Result<()> {
    for (language, text) in [
        (
            "de",
            "Die Seite ist abgelaufen. Bitte geh zurück, lade die Seite neu und versuche es noch einmal.",
        ),
        (
            "en",
            "This page has expired. Please go back, reload the page and try again.",
        ),
    ] {
        app.post(route!(sessions::store::<User>)?)
            .header("sec-fetch-site", "cross-site")
            .header("accept-language", language)
            .form([("email", "ada@example.com"), ("password", "password")])
            .await
            .assert_status(403)
            .assert_header("x-csrf-error", "token-mismatch")
            .assert_see(&format!("<html lang=\"{language}\""))
            .assert_see(text);
    }

    Ok(())
}

#[laravel::test]
async fn a_json_client_with_an_expired_token_gets_json(app: Application) -> laravel::Result<()> {
    app.post(route!(sessions::store::<User>)?)
        .header("sec-fetch-site", "cross-site")
        .json(json!({ "email": "ada@example.com", "password": "password" }))
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch")
        .assert_json(json!({ "message": "CSRF token mismatch." }));

    Ok(())
}

#[laravel::test]
async fn a_script_that_asks_without_accept_json_still_gets_json(app: Application) -> laravel::Result<()> {
    app.post(route!(sessions::store::<User>)?)
        .header("sec-fetch-site", "cross-site")
        .header("x-requested-with", "XMLHttpRequest")
        .header("accept", "*/*")
        .form([("email", "ada@example.com"), ("password", "password")])
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch")
        .assert_json(json!({ "message": "CSRF token mismatch." }));

    Ok(())
}
