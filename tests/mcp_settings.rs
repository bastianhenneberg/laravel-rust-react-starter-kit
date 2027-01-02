#![cfg(feature = "mcp")]

mod common;

use app::http::handlers::profile;
use app::mcp::Area;
use app::models::User;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, USE_MCP};
use app::testing::PageTexts;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::administration::{change, show, update};
use laravel_rust_mcp_access::{AreaState, McpSettings};
use laravel_rust_permissions::HasPermissions;

const PASSWORD: &str = "a-long-enough-password";

// The areas a token can be given, in their order: a renamed or moved one changes what tokens carry.
const AREAS: &[&str] = &[
    "profile",
    "users",
    "roles",
    "service_accounts",
    "mcp",
    "super_admin",
    "audit",
    #[cfg(feature = "notes")]
    "notes",
    #[cfg(feature = "tenancy")]
    "tenants",
];

#[laravel::test]
async fn only_the_super_admin_switches_mcp(app: Application) -> laravel::Result<()> {
    let switched = json!({ "enabled": false, "areas": {} });

    app.get(route!(show)?).await.assert_not_found();
    app.put(route!(update)?).json(switched.clone()).await.assert_not_found();

    let admin = User::factory().create().await?;
    for permission in [&MANAGE_USERS, &MANAGE_ROLES, &USE_MCP] {
        admin.give_permission(permission).await?;
    }
    app::testing::with_second_factor(&admin).await?;
    app.get(route!(show)?).acting_as(&admin).await.assert_not_found();
    app.put(route!(update)?)
        .acting_as(&admin)
        .json(switched)
        .await
        .assert_not_found();

    assert_eq!(
        serde_json::to_value(McpSettings::current().await?)?,
        json!({ "enabled": true, "areas": {} })
    );

    Ok(())
}

#[laravel::test]
async fn the_super_admin_switches_mcp_and_its_areas(app: Application) -> laravel::Result<()> {
    let boss = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&boss).await?;

    app.get(route!(show)?)
        .acting_as(&boss)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("enabled", true)
        .has_count("areas", AREAS.len())
        .equals(
            "areas.0",
            json!({ "name": "profile", "label": "Profile", "state": "on" }),
        )
        .equals("states", json!(["on", "read_only", "off"]))
        .equals("action", route!(update)?);

    for invalid in [
        json!({ "enabled": true, "areas": { "users": "maybe" } }),
        json!({ "enabled": "perhaps", "areas": {} }),
    ] {
        app.put(route!(update)?)
            .acting_as(&boss)
            .json(invalid)
            .await
            .assert_unprocessable();
    }
    app.get(route!(show)?)
        .acting_as(&boss)
        .await
        .assert_inertia()
        .equals("enabled", true)
        .equals("areas.1.state", "on");

    app.put(route!(update)?)
        .acting_as(&boss)
        .json(json!({
            "enabled": false,
            "areas": { "profile": "on", "users": "read_only", "roles": "off", "gone": "off" },
        }))
        .header("X-Inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .follow_redirects()
        .await
        .assert_header("X-Inertia", "true")
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("enabled", false)
        .equals("areas.1.state", "read_only")
        .equals("areas.2.state", "off")
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp-access.settings.saved" }),
        );

    // What stays on and what doesn't exist isn't kept.
    assert_eq!(
        serde_json::to_value(McpSettings::current().await?)?,
        json!({ "enabled": false, "areas": { "roles": "off", "users": "read_only" } })
    );

    Ok(())
}

/// A super admin with a second factor and a password to confirm with.
async fn super_admin() -> laravel::Result<User> {
    let boss = create!(User::factory().super_admin() { password: PASSWORD }).await?;
    app::testing::with_second_factor(&boss).await?;

    Ok(boss)
}

/// The switches as the next request reads them, not as this test did before.
async fn stored(app: &Application) -> laravel::Result<McpSettings> {
    app.scope(async || McpSettings::current().await).await
}

// Whoever takes over an open session closes at most: opening asks for the password first, in one request with
// something that closes, too.
#[laravel::test(app = app::testing::working)]
async fn opening_asks_to_confirm_first_and_closing_never_does(app: Application) -> laravel::Result<()> {
    let boss = super_admin().await?;
    app.patch(route!(change)?)
        .acting_as(&boss)
        .header("accept", "application/json")
        .json(json!({ "enabled": false, "areas": { "users": "off" } }))
        .await
        .assert_ok();
    let closed = stored(&app).await?;
    assert!(!closed.is_enabled());
    assert_eq!(closed.state(Area::Users), AreaState::Off);
    let entries = laravel::db::table("audit_entries").count().await?;

    for opening in [
        json!({ "enabled": true }),
        json!({ "areas": { "users": "read_only" } }),
        json!({ "areas": { "users": "on", "roles": "off" } }),
    ] {
        app.patch(route!(change)?)
            .acting_as(&boss)
            .header("accept", "application/json")
            .json(opening.clone())
            .await
            .assert_status(423);
        app.patch(route!(change)?)
            .acting_as(&boss)
            .json(opening)
            .header("X-Inertia", "true")
            .header("accept", "text/html, application/xhtml+xml")
            .header("referer", route!(show)?)
            .follow_redirects()
            .await
            .assert_inertia()
            .component("vendor/mcp-access/Settings")
            .equals("enabled", false)
            .equals("confirmation.confirmed", false)
            .has("errors.password");
        assert_eq!(stored(&app).await?, closed);
    }
    app.put(route!(update)?)
        .acting_as(&boss)
        .header("accept", "application/json")
        .json(json!({ "enabled": true, "areas": {} }))
        .await
        .assert_status(423);
    assert_eq!(stored(&app).await?, closed);
    assert_eq!(laravel::db::table("audit_entries").count().await?, entries);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_confirmation_opens_for_fifteen_minutes_and_only_its_own_account(app: Application) -> laravel::Result<()> {
    let (boss, other) = (super_admin().await?, super_admin().await?);
    McpSettings::current().await?.with_enabled(false).save().await?;
    let open = async |browser: &TestResponse| -> laravel::Result<TestResponse> {
        Ok(app
            .patch(route!(change)?)
            .acting_as(&boss)
            .with_cookies_from(browser)
            .header("accept", "application/json")
            .json(json!({ "enabled": true }))
            .await)
    };

    let others = common::with_sudo(&app, &other, PASSWORD).await;
    open(&others).await?.assert_status(423);

    let confirmed = common::with_sudo(&app, &boss, PASSWORD).await;
    app.travel(16.minutes());
    open(&confirmed).await?.assert_status(423);
    assert!(!stored(&app).await?.is_enabled());

    let confirmed = common::with_sudo(&app, &boss, PASSWORD).await;
    open(&confirmed).await?.assert_ok();
    assert!(stored(&app).await?.is_enabled());

    Ok(())
}

#[laravel::test]
async fn switched_off_tokens_rest_and_none_is_made(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: PASSWORD }).await?;
    user.give_permission(&USE_MCP).await?;
    user.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&user).await?;
    let token = app::testing::mcp_token(&user, &[Area::Profile, Area::Users], false).await?;
    let new_token = |areas: &'static str| {
        vec![
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("areas[]", areas),
            ("current_password", PASSWORD),
        ]
    };

    McpSettings::current()
        .await?
        .with_state(Area::Users, AreaState::Off)
        .save()
        .await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mcp.enabled", true)
        .equals("mcp.areas.0.closed", false)
        .equals("mcp.areas.1.closed", true);
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .form(new_token("users"))
        .await
        .assert_invalid(&["areas"]);
    let tools = app::testing::mcp(&app, &token, "tools/list", json!({})).await;
    tools.assert_ok();
    assert!(!tools.text().contains("users_list"));
    assert!(tools.text().contains("profile_get"));

    McpSettings::current().await?.with_enabled(false).save().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mcp.enabled", false)
        .has_count("mcp.tokens", 1)
        .equals("mcp.areas.0.closed", true);
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .form(new_token("profile"))
        .await
        .assert_invalid(&["areas"]);
    app::testing::mcp(&app, &token, "tools/list", json!({}))
        .await
        .assert_not_found();

    McpSettings::current()
        .await?
        .with_enabled(true)
        .with_state(Area::Users, AreaState::On)
        .save()
        .await?;
    app::testing::mcp(&app, &token, "tools/list", json!({}))
        .await
        .assert_ok();
    assert_eq!(user.tokens().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_mcp_page_speaks_german_and_english(app: Application) -> laravel::Result<()> {
    let boss = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&boss).await?;

    for (language, area) in [("de", "Profil"), ("en", "Profile")] {
        app.get(route!(show)?)
            .acting_as(&boss)
            .header("accept-language", language)
            .await
            .assert_inertia()
            .equals("locale", language)
            .says("Profile", area);
    }

    Ok(())
}

#[laravel::test]
async fn only_a_super_admin_token_reads_the_switches(app: Application) -> laravel::Result<()> {
    let boss = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&boss).await?;
    boss.give_permission(&USE_MCP).await?;
    let everyday = app::testing::mcp_token(&boss, &[Area::Profile], false).await?;
    let whole = app::testing::mcp_token(&boss, &[Area::Profile, Area::SuperAdmin], true).await?;
    let admin = User::factory().create().await?;
    admin.give_permission(&USE_MCP).await?;
    let admins = app::testing::mcp_token(&admin, &[Area::Profile], false).await?;
    McpSettings::current()
        .await?
        .with_state(Area::Users, AreaState::ReadOnly)
        .save()
        .await?;

    // Neither a token without the super admin's area nor anyone else's comes near them.
    for token in [&everyday, &admins] {
        app::testing::mcp(
            &app,
            token,
            "tools/call",
            json!({ "name": "mcp_settings_get", "arguments": {} }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: mcp_settings_get" } }));
    }

    let read = app::testing::mcp_call(&app, &whole, "mcp_settings_get", json!({})).await;
    let areas: Vec<serde_json::Value> = AREAS
        .iter()
        .map(|&name| {
            let state = if name == "users" { "read_only" } else { "on" };
            json!({ "name": name, "state": state })
        })
        .collect();
    assert_eq!(read["structuredContent"], json!({ "enabled": true, "areas": areas }));

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_call_without_a_valid_token_stores_no_switch_but_mcps_own(app: Application) -> laravel::Result<()> {
    app.post("/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_unauthorized();
    app::testing::mcp(&app, &format!("{}_1_guess", app::TOKEN_PREFIX), "ping", json!({}))
        .await
        .assert_unauthorized();

    // Whether MCP is on is asked before any token, so that switched off it is as missing as an unknown path; the
    // sign-in settings are the migration's.
    let mut stored: Vec<String> = laravel::db::table("features").pluck("name").await?;
    stored.sort();
    assert_eq!(stored, ["authentication_methods", "mcp-access"]);

    Ok(())
}
