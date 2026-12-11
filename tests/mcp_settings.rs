#![cfg(feature = "mcp")]

use app::http::handlers::profile;
use app::mcp::Area;
use app::models::User;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, USE_MCP};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::administration::{show, update};
use laravel_rust_mcp_access::{AreaState, McpSettings};
use laravel_rust_permissions::HasPermissions;

const PASSWORD: &str = "ein-langes-passwort";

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
            json!({ "name": "profile", "label": "app.mcp.areas.profile", "state": "on" }),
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
        .header("accept", "text/html, application/xhtml+xml")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .equals("enabled", false)
        .equals("areas.1.state", "read_only")
        .equals("areas.2.state", "off")
        .flash(
            "toast",
            json!({ "type": "success", "message": "mcp-access.settings.saved" }),
        );

    // What stays on and what doesn't exist isn't kept...
    assert_eq!(
        serde_json::to_value(McpSettings::current().await?)?,
        json!({ "enabled": false, "areas": { "roles": "off", "users": "read_only" } })
    );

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
            .equals("translations.app.mcp.areas.profile", area);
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

    // Neither a token without the super admin's area nor anyone else's comes near them...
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
    // sign-in settings are the migration's...
    let mut stored: Vec<String> = laravel::db::table("features").pluck("name").await?;
    stored.sort();
    assert_eq!(stored, ["authentication_methods", "mcp-access"]);

    Ok(())
}

#[path = "../database/migrations/2026_12_04_230000_rename_mcp_switches.rs"]
mod rename_mcp_switches;

#[laravel::test(app = app::testing::working)]
async fn the_switches_made_under_the_old_names_stay_as_they_were(_app: Application) -> laravel::Result<()> {
    // A default under a new name, as a request might have stored it before the migration ran, gives way...
    let areas = r#"{"users":"read_only","roles":"off"}"#;
    laravel::db::query!(
        "INSERT INTO features (name, scope, value) VALUES
            ('mcp', '__laravel_global', 'false'),
            ('mcp_areas', '__laravel_global', {areas}),
            ('mcp-access', '__laravel_global', 'true'),
            ('mcp-access_areas', '__laravel_global', '{{}}')"
    )
    .update()
    .await?;

    laravel::db::transaction(async |tx| rename_mcp_switches::migrate(tx).await).await?;

    let settings = McpSettings::current().await?;
    assert!(!settings.is_enabled(), "off stays off");
    assert_eq!(settings.state(Area::Users), AreaState::ReadOnly);
    assert_eq!(settings.state(Area::Roles), AreaState::Off);
    // ...and the first read notes that states were stored, so that from now on unreadable ones keep every area off.
    let mut stored: Vec<String> = laravel::db::table("features").pluck("name").await?;
    stored.sort();
    assert_eq!(
        stored,
        [
            "authentication_methods",
            "mcp-access",
            "mcp-access_areas",
            "mcp-access_areas_stored"
        ]
    );

    Ok(())
}
