//! Confirming who one is in a test's browser, which the authentication package asks for before a change of access.

use app::models::User;
use app::testing::second_factor_code;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// A browser in which `user` signed in and confirmed `password` less than 15 minutes ago, with a code where the account
/// has a second factor. Later requests send its cookies with `with_cookies_from`.
pub async fn with_sudo(app: &Application, user: &User, password: &str) -> TestResponse {
    let has_second_factor = db::table("authentication_two_factor")
        .filter(db::col("user_id").eq(user.id))
        .exists()
        .await
        .unwrap_or_default();
    let code = has_second_factor.then(|| {
        // Each time step counts once: a code of the next one, not the one an earlier confirmation used...
        app.travel(30.seconds());
        second_factor_code()
    });
    let confirmed = app
        .post("/profile/confirm-password")
        .acting_as(user)
        .json(json!({ "password": password, "code": code }))
        .await;
    confirmed.assert_no_content();

    confirmed
}
