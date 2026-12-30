//! A new password, a second factor reset by whoever looks after accounts, an account at a provider unlinked and
//! sessions ended from the console mark an account's credentials as changed, in every build: MCP tokens and OAuth
//! grants from before no longer work, even when the build that saw the change had neither and so revoked nothing. So
//! does signing out everywhere else, for whoever leaves its box ticked.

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
            "password": "a new and long password",
            "password_confirmation": "a new and long password",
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

// The box on the security page is ticked unless its owner unticks it: whoever took over a session may have let an agent
// in.
#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::with_sessions)]
async fn signing_out_everywhere_else_ends_the_agents_access_only_with_its_box_ticked(
    app: Application,
) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let bob = mcp_user("Bob").await?;
    let adas = mcp_token(&ada, &[Area::Profile], true).await?;
    let bobs = mcp_token(&bob, &[Area::Profile], true).await?;
    let browser = common::with_sudo(&app, &ada, "password").await;

    app.get("/profile/security")
        .with_cookies_from(&browser)
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("offers_ending_agent_access", true);

    app.delete("/profile/devices")
        .with_cookies_from(&browser)
        .acting_as(&ada)
        .json(json!({}))
        .await
        .assert_no_content();
    mcp(&app, &adas, "ping", json!({})).await.assert_ok();
    assert_eq!(changed_at(&ada).await?, None);

    app.delete("/profile/devices?end_agent_access=1")
        .with_cookies_from(&browser)
        .acting_as(&ada)
        .json(json!({}))
        .await
        .assert_no_content();
    mcp(&app, &adas, "ping", json!({})).await.assert_unauthorized();
    mcp(&app, &bobs, "ping", json!({})).await.assert_ok();

    Ok(())
}

/// Links an account at Google to `user`, as linking it in the browser stores it.
async fn linked(user: &User) -> laravel::Result<i64> {
    db::table("authentication_identities")
        .insert_get_id(
            db::values! {
                user_id: user.id, provider: "google", subject_hash: user.id.to_string(), shown_as: &user.email,
                created_at: Timestamp::from(laravel::now()),
            },
            "id",
        )
        .await
}

async fn unlink(app: &Application, user: &User, identity: i64) -> laravel::Result<()> {
    app.delete(format!("/profile/identities/{identity}"))
        .with_cookies_from(&common::with_sudo(app, user, "password").await)
        .acting_as(user)
        .json(json!({}))
        .await
        .assert_no_content();

    Ok(())
}

#[laravel::test]
async fn unlinking_an_account_at_a_provider_marks_the_credentials_changed(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let carl = create!(User::factory() { name: "Carl" }).await?;
    let identity = linked(&bob).await?;

    unlink(&app, &bob, identity).await?;

    assert!(changed_at(&bob).await?.is_some());
    assert_eq!(changed_at(&carl).await?, None);

    Ok(())
}

// Whoever took over the account at the provider may have let an agent in while it signed them in here.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_token_from_before_an_account_was_unlinked_works_no_more(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let ada = mcp_user("Ada").await?;
    let bob = mcp_user("Bob").await?;
    let adas = mcp_token(&ada, &[Area::Profile], true).await?;
    let bobs = mcp_token(&bob, &[Area::Profile], true).await?;
    let identity = linked(&ada).await?;
    mcp(&app, &adas, "ping", json!({})).await.assert_ok();

    unlink(&app, &ada, identity).await?;
    let ada = as_it_is_now(&ada).await?;
    let after = mcp_token(&ada, &[Area::Profile], true).await?;

    mcp(&app, &adas, "ping", json!({})).await.assert_unauthorized();
    mcp(&app, &after, "ping", json!({})).await.assert_ok();
    mcp(&app, &bobs, "ping", json!({})).await.assert_ok();

    Ok(())
}

#[cfg(feature = "mcp")]
async fn mcp_user(name: &str) -> laravel::Result<User> {
    let user = create!(User::factory() { name }).await?;
    user.give_permission(&USE_MCP).await?;

    Ok(user)
}

// The account as a request after the change reads it: a token is issued only for an account as it is now.
#[cfg(feature = "mcp")]
async fn as_it_is_now(user: &User) -> laravel::Result<User> {
    User::query()
        .find(user.id)
        .await?
        .ok_or_else(|| laravel::Error::msg("the account is gone"))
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
    let ada = as_it_is_now(&ada).await?;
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
    let ada = as_it_is_now(&ada).await?;
    let after = mcp_token(&ada, &[Area::Profile], true).await?;

    mcp(&app, &before, "ping", json!({})).await.assert_unauthorized();
    mcp(&app, &after, "ping", json!({})).await.assert_ok();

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
    let ada = as_it_is_now(&ada).await?;
    mcp_token(&ada, &[Area::Profile], true).await?;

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
