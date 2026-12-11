//! A new password, a second factor reset by whoever looks after accounts, and sessions ended from the console mark an
//! account's credentials as changed, in every build: MCP tokens and OAuth grants from before no longer work, even when
//! the build that saw the change had neither and so revoked nothing.

#[path = "../database/migrations/2026_12_11_100000_add_credentials_changed_at_to_users_table.rs"]
mod add_credentials_changed_at;
mod common;

#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::User;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::testing::with_second_factor;
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_token};
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
use serde_json::json;

async fn changed_at(user: &User) -> laravel::Result<Option<Timestamp>> {
    Ok(User::query()
        .find(user.id)
        .await?
        .and_then(|user| user.credentials_changed_at))
}

async fn new_password(app: &Application, user: &User) {
    app.put("/profile/password")
        .with_cookies_from(&common::with_sudo(app, user, "password").await)
        .acting_as(user)
        .json(json!({
            "password": "ein neues und langes passwort",
            "password_confirmation": "ein neues und langes passwort",
        }))
        .await
        .assert_no_content();
}

#[laravel::test]
async fn a_new_password_marks_the_credentials_changed(app: Application) -> laravel::Result<()> {
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let carl = create!(User::factory() { name: "Carl" }).await?;
    let before = laravel::now().timestamp();

    new_password(&app, &bob).await;

    assert!(changed_at(&bob).await?.is_some_and(|at| at >= before));
    assert_eq!(changed_at(&carl).await?, None);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_second_factor_reset_at_the_console_marks_the_credentials_changed(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    with_second_factor(&bob).await?;

    app.command("authentication:reset-two-factor bob@example.com")
        .await
        .assert_successful();

    assert!(changed_at(&bob).await?.is_some());

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn sessions_ended_at_the_console_mark_the_credentials_of_one_or_every_account(
    app: Application,
) -> laravel::Result<()> {
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;

    app.command("authentication:end-sessions bob@example.com")
        .await
        .assert_successful();
    assert!(changed_at(&bob).await?.is_some());
    assert_eq!(changed_at(&carl).await?, None);

    app.command("authentication:end-sessions --all")
        .await
        .assert_successful();
    assert!(changed_at(&carl).await?.is_some());

    Ok(())
}

#[cfg(feature = "mcp")]
async fn mcp_user(name: &str) -> laravel::Result<User> {
    let user = create!(User::factory() { name }).await?;
    user.give_permission(&USE_MCP).await?;

    Ok(user)
}

// What a build without MCP leaves: the mark of a new password, and the tokens it didn't know to revoke.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_token_from_before_a_change_another_build_saw_works_no_more(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let before = mcp_token(&ada, &[Area::Profile], true).await?;
    mcp(&app, &before, "ping", json!({})).await.assert_ok();

    let now = laravel::now().timestamp();
    db::query!("UPDATE users SET credentials_changed_at = {now} WHERE id = {ada.id}")
        .update()
        .await?;
    let after = mcp_token(&ada, &[Area::Profile], true).await?;

    mcp(&app, &before, "ping", json!({})).await.assert_unauthorized();
    mcp(&app, &after, "ping", json!({})).await.assert_ok();

    Ok(())
}

// The column keeps microseconds, the clock nanoseconds: a token made at once after the new password still works.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_token_made_right_after_a_new_password_works(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let before = mcp_token(&ada, &[Area::Profile], true).await?;

    new_password(&app, &ada).await;
    let after = mcp_token(&ada, &[Area::Profile], true).await?;

    mcp(&app, &before, "ping", json!({})).await.assert_unauthorized();
    mcp(&app, &after, "ping", json!({})).await.assert_ok();

    Ok(())
}

// Only what the security log still holds, its last 90 days: the latest change of each account, nothing else it notes.
#[laravel::test]
async fn the_migration_fills_in_the_last_change_the_security_log_still_holds(_app: Application) -> laravel::Result<()> {
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let carl = create!(User::factory() { name: "Carl" }).await?;
    let dora = create!(User::factory() { name: "Dora" }).await?;
    db::query!("ALTER TABLE users DROP COLUMN credentials_changed_at")
        .update()
        .await?;
    for (user, kind, at) in [
        (bob.id, "password_changed", "2026-11-01 10:00:00"),
        (bob.id, "two_factor_reset", "2026-11-20 08:30:00.123456"),
        (bob.id, "signed_in", "2026-12-01 09:00:00"),
        (carl.id, "sessions_ended", "2026-11-05 12:00:00"),
        (dora.id, "signed_in", "2026-11-05 12:00:00"),
    ] {
        db::query!(
            "INSERT INTO authentication_events (user_id, kind, created_at) VALUES ({user}, {kind}, {at}::timestamp)"
        )
        .update()
        .await?;
    }

    db::transaction(async |tx| add_credentials_changed_at::migrate(tx).await).await?;

    let at = |text: &str| text.parse::<Timestamp>().ok();
    assert_eq!(changed_at(&bob).await?, at("2026-11-20T08:30:00.123456Z"));
    assert_eq!(changed_at(&carl).await?, at("2026-11-05T12:00:00Z"));
    assert_eq!(changed_at(&dora).await?, None);

    Ok(())
}

// The token pages say what the guard does: one from before the change has ended, then, even if no build revoked it.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn the_token_pages_show_a_token_from_before_the_change_as_ended(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    app::testing::with_second_factor(&ada).await?;
    let admin = mcp_user("Rita").await?;
    admin.give_permission(&app::permissions::MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    mcp_token(&ada, &[Area::Profile], true).await?;
    let now = laravel::now().timestamp();
    db::query!("UPDATE users SET credentials_changed_at = {now} WHERE id = {ada.id}")
        .update()
        .await?;
    mcp_token(&ada, &[Area::Profile], true).await?;
    let ada = User::query()
        .find(ada.id)
        .await?
        .unwrap_or_else(|| unreachable!("Ada is there"));

    app.get("/profile")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("mcp.tokens", 2)
        .satisfies("mcp.tokens", |tokens: Vec<serde_json::Value>| {
            let mut ended: Vec<bool> = tokens.iter().map(|token| token["expired"] == true).collect();
            ended.sort_unstable();
            ended == [false, true]
        });
    app.get(format!("/administration/users/{}/edit", ada.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .satisfies("mcp_tokens.tokens", |tokens: Vec<serde_json::Value>| {
            tokens.iter().filter(|token| token["expired"] == true).count() == 1 && tokens.len() == 2
        });

    Ok(())
}
