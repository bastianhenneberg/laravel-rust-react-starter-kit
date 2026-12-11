//! A build without the `passkeys` feature: no passkey routes, and no passkey on any page or in any MCP tool, even where
//! the settings, as stored by a build with them, still switch passkeys on.

#![cfg(not(feature = "passkeys"))]

#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::testing::with_second_factor;
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_authentication::{Methods, sessions};
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;
#[cfg(feature = "mcp")]
use serde_json::json;

/// The settings with passkeys on, as a build with them or the migration that switches them on leaves them.
async fn stored_as_on(app: &Application) -> laravel::Result<()> {
    app.scope(Methods::current).await?;
    let switched = laravel::db::query!(
        "UPDATE features SET value = jsonb_set(value::jsonb, '{{passkeys}}', 'true')::text
            WHERE name = 'authentication_methods'"
    )
    .update()
    .await?;
    assert_eq!(switched, 1);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn no_page_offers_a_passkey(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin() { name: "Sam", locale: StoredLocale::stored("en") }).await?;
    with_second_factor(&sam).await?;
    stored_as_on(&app).await?;

    app.get(route!(sessions::create)?)
        .await
        .assert_inertia()
        .equals("passkey", Value::Null);
    app.get("/profile/security")
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("passkeys", Value::Null)
        .equals("confirmation.passkey", Value::Null);
    app.get("/super-admin/authentication")
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("passkeys_built", false)
        .equals("passkeys_available", false);
    app.get("/profile/passkeys").acting_as(&sam).await.assert_not_found();

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::with_sessions)]
async fn no_mcp_tool_offers_a_passkey(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin() { name: "Sam", locale: StoredLocale::stored("en") }).await?;
    with_second_factor(&sam).await?;
    sam.give_permission(&USE_MCP).await?;
    let token = mcp_token(&sam, &[Area::Profile, Area::SuperAdmin], false).await?;
    stored_as_on(&app).await?;

    let listed = mcp(&app, &token, "tools/list", json!({})).await.json();
    let mentioning: Vec<&Value> = listed["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| tool.to_string().to_lowercase().contains("passkey"))
        .map(|tool| &tool["name"])
        .collect();
    assert!(mentioning.is_empty(), "{mentioning:?}");

    let saved = mcp_call(&app, &token, "authentication_update", json!({ "passkeys": true })).await;
    assert_eq!(saved["structuredContent"]["settings"].get("passkeys"), None, "{saved}");
    let settings = mcp_call(&app, &token, "authentication_get", json!({})).await;
    assert_eq!(
        settings["structuredContent"]["settings"].get("passkeys"),
        None,
        "{settings}"
    );
    assert!(!app.scope(Methods::current).await?.passkeys());

    Ok(())
}
