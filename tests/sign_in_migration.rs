//! The move of signing in to the authentication package: second factors, settings and addresses carry over, and the
//! old columns stay for a way back.

#[path = "../database/migrations/2026_12_06_100000_move_sign_in_to_the_authentication_package.rs"]
mod move_sign_in;

use app::models::User;
use laravel::crypt;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;
use totp_rs::{Builder, Secret};

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

/// The installation as it was before the move: the settings under the old name, none of the package's.
async fn before_the_move(settings: &str) -> laravel::Result<()> {
    db::query!("DELETE FROM features WHERE name IN ('authentication', 'authentication_methods')")
        .update()
        .await?;
    db::query!("INSERT INTO features (name, scope, value) VALUES ('authentication', '__laravel_global', {settings})")
        .update()
        .await?;

    Ok(())
}

/// The package's switches as the move stored them.
async fn stored_methods() -> laravel::Result<serde_json::Value> {
    let value: String = db::table("features")
        .filter(db::col("name").eq("authentication_methods"))
        .value("value")
        .await?
        .unwrap_or_default();

    Ok(serde_json::from_str(&value)?)
}

async fn the_move() -> laravel::Result<()> {
    db::transaction(async |tx| move_sign_in::migrate(tx).await).await
}

/// A second factor the application set up itself, in the columns it kept it in.
async fn old_second_factor(user: &User, confirmed: bool) -> laravel::Result<()> {
    let secret = crypt::encrypt_string(SECRET)?;
    let confirmed_at = confirmed.then(laravel::now);
    db::query!(
        "UPDATE users SET two_factor_secret = {secret}, two_factor_confirmed_at = {confirmed_at},
            remember_token = 'alt' WHERE id = {user.id}"
    )
    .update()
    .await?;

    Ok(())
}

/// The code an authenticator app shows now for the old secret.
fn code_now() -> String {
    let now = u64::try_from(laravel::now().timestamp().as_second()).unwrap_or_default();

    Secret::try_from_base32(SECRET)
        .ok()
        .and_then(|secret| Builder::new().with_secret(secret).build().ok())
        .map_or_else(String::new, |totp| totp.generate(now).to_string())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_second_factor_set_up_before_signs_in_after_and_gets_new_recovery_codes(
    app: Application,
) -> laravel::Result<()> {
    before_the_move(
        r#"{"password_reset":true,"email_verification":false,"registration":false,"two_factor_required":false}"#,
    )
    .await?;
    let ada = create!(User::factory() { email: "Ada@Example.com", password: "ein-langes-passwort" }).await?;
    old_second_factor(&ada, true).await?;
    let bob = create!(User::factory() { email: "bob@example.com" }).await?;
    old_second_factor(&bob, false).await?;

    the_move().await?;
    let _mail = mail::fake();

    let waiting = app
        .post(route!(sessions::store::<User>)?)
        .json(json!({ "email": "ada@example.com", "password": "ein-langes-passwort" }))
        .await;
    waiting.assert_ok();
    assert_eq!(waiting.json(), json!({ "two_factor": true }));
    let signed = app
        .post("/two-factor-challenge")
        .with_cookies_from(&waiting)
        .json(json!({ "code": code_now() }))
        .await;

    // The old recovery codes didn't come over: the first sign-in hands out new ones, once...
    signed.assert_ok();
    assert_eq!(
        signed.json()["recovery_codes"].as_array().map(Vec::len),
        Some(8),
        "{}",
        signed.text()
    );
    let kept = db::table("authentication_recovery_codes")
        .filter(db::col("user_id").eq(ada.id))
        .count()
        .await?;
    assert_eq!(kept, 8);

    // A setup nobody confirmed with a code goes on waiting for one, and no remembered browser signs in...
    app.assert_database_has(
        "authentication_two_factor",
        json!({ "user_id": bob.id, "secret": null, "confirmed_at": null }),
    )
    .await;
    app.assert_database_missing("users", json!({ "remember_token": "alt" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_settings_carry_over_and_the_old_columns_stay_for_a_way_back(_app: Application) -> laravel::Result<()> {
    before_the_move(
        r#"{"password_reset":false,"email_verification":true,"registration":true,"two_factor_required":true}"#,
    )
    .await?;
    let ada = create!(User::factory() { email: "Ada@Example.com" }).await?;
    old_second_factor(&ada, true).await?;

    the_move().await?;

    let methods = stored_methods().await?;
    assert_eq!(methods["registration"], true);
    assert_eq!(methods["email_verification"], true);
    assert_eq!(methods["password_reset"], false);
    assert_eq!(methods["two_factor"], "required");
    assert_eq!(methods["managers_need_second_factor"], true);

    let ada = User::find_or_fail(ada.id).await?;
    assert_eq!(ada.email, "ada@example.com");
    let kept: Option<String> = db::table("users")
        .filter(db::col("id").eq(ada.id))
        .value("two_factor_secret")
        .await?;
    assert!(kept.is_some(), "the old column keeps the secret");
    let legacy: Vec<String> = db::table("features").pluck("name").await?;
    assert!(legacy.contains(&"authentication_legacy".to_owned()), "{legacy:?}");

    Ok(())
}

#[laravel::test]
async fn registration_opens_only_with_confirmed_addresses_as_before(_app: Application) -> laravel::Result<()> {
    before_the_move(
        r#"{"password_reset":true,"email_verification":false,"registration":true,"two_factor_required":false}"#,
    )
    .await?;

    the_move().await?;

    let methods = stored_methods().await?;
    assert_eq!(
        methods["registration"], false,
        "registering without a confirmed address stays closed"
    );
    assert_eq!(methods["two_factor"], "optional");
    assert_eq!(
        methods["managers_need_second_factor"], true,
        "whoever manages accounts needs a second factor, also where the rest doesn't"
    );

    Ok(())
}

#[laravel::test]
async fn a_new_installation_starts_with_managers_needing_a_second_factor(_app: Application) -> laravel::Result<()> {
    db::query!("DELETE FROM features WHERE name IN ('authentication', 'authentication_methods')")
        .update()
        .await?;

    the_move().await?;

    let methods = stored_methods().await?;
    assert_eq!(methods["two_factor"], "optional");
    assert_eq!(methods["managers_need_second_factor"], true);
    assert_eq!(methods["registration"], false);

    Ok(())
}

#[laravel::test]
async fn the_move_stops_on_addresses_apart_only_in_case(_app: Application) -> laravel::Result<()> {
    before_the_move("{}").await?;
    let ada = create!(User::factory() { email: "ada@example.com" }).await?;
    create!(User::factory() { email: "Ada@Example.com" }).await?;
    old_second_factor(&ada, true).await?;

    let stopped = the_move().await;

    assert!(
        stopped
            .as_ref()
            .is_err_and(|error| error.to_string().contains("Merge them first")),
        "{stopped:?}"
    );
    // Nothing of it happened...
    assert_eq!(db::table("authentication_two_factor").count().await?, 0);
    let names: Vec<String> = db::table("features").pluck("name").await?;
    assert!(names.contains(&"authentication".to_owned()), "{names:?}");

    Ok(())
}
