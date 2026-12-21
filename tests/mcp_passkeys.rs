//! Passkeys through MCP: a token reads its holder's passkeys and renames them, but adds and removes none, which needs
//! the browser on this site and sudo there; and a passkey counts as the second factor a manager's token needs.

#![cfg(all(feature = "mcp", feature = "passkeys"))]

use std::sync::atomic::Ordering;

use app::mcp::Area;
use app::models::{StoredLocale, User};
use app::permissions::{MANAGE_USERS, USE_MCP};
use app::testing::{count_queries, mcp, mcp_call, mcp_token, mcp_tools, with_passkey};
use laravel::db::{self, col};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_authentication::Methods;
use laravel_rust_authentication::passkeys::INVALID_NAME;
use laravel_rust_authentication::security_log::{Kind, SecurityEvent};
use laravel_rust_permissions::HasPermissions;
use serde_json::{Value, json};

async fn mcp_user(name: &str, locale: &str) -> laravel::Result<User> {
    let email = format!("{}@example.com", name.to_lowercase());
    let user = create!(User::factory() { name: name, email: email, locale: StoredLocale::stored(locale) }).await?;
    user.give_permission(&USE_MCP).await?;

    Ok(user)
}

fn names(listed: &Value) -> Vec<&str> {
    listed["structuredContent"]["passkeys"]
        .as_array()
        .map_or_default(|passkeys| passkeys.iter().filter_map(|passkey| passkey["name"].as_str()).collect())
}

async fn name_of(id: i64) -> laravel::Result<Option<String>> {
    db::table("authentication_passkeys")
        .filter(col("id").eq(id))
        .value::<String>("name")
        .await
}

#[laravel::test]
async fn passkeys_are_on_in_this_application(app: Application) -> laravel::Result<()> {
    assert!(app.scope(Methods::current).await?.passkeys());

    Ok(())
}

#[laravel::test]
async fn a_token_lists_its_holders_passkeys_and_counts_them(app: Application) -> laravel::Result<()> {
    let anna = mcp_user("Anna", "de").await?;
    let bob = mcp_user("Bob", "de").await?;
    with_passkey(&anna, "iPhone").await?;
    with_passkey(&anna, "YubiKey").await?;
    with_passkey(&bob, "Bobs Laptop").await?;
    let token = mcp_token(&anna, &[Area::Profile], true).await?;
    mcp_tools(&app, &token).await;

    let queries = count_queries();
    let listed = mcp_call(&app, &token, "passkeys_list", json!({})).await;
    let reading = queries.swap(0, Ordering::SeqCst);
    let status = mcp_call(&app, &token, "security_status", json!({})).await;

    assert_eq!(names(&listed), ["iPhone", "YubiKey"], "{listed}");
    let first = &listed["structuredContent"]["passkeys"][0];
    assert_eq!(first["last_used_at"], json!(null));
    assert_eq!(first["synced"], json!(false));
    assert!(first.get("passkey").is_none(), "never the key: {first}");
    assert_eq!(status["structuredContent"]["passkeys"], json!(2), "{status}");
    // MCP's switch, the token and its last use, the account, the other switches and the permissions, then the list.
    assert!(reading <= 8, "passkeys_list: {reading} queries");
    // More of them, used or not, read at the same cost.
    for name in ["Laptop", "Tablet", "Uhr"] {
        with_passkey(&anna, name).await?;
    }
    queries.swap(0, Ordering::SeqCst);
    let more = mcp_call(&app, &token, "passkeys_list", json!({})).await;
    assert_eq!(names(&more).len(), 5, "{more}");
    assert_eq!(queries.swap(0, Ordering::SeqCst), reading);

    Ok(())
}

#[laravel::test]
async fn a_token_renames_its_holders_passkey_and_the_log_notes_it(app: Application) -> laravel::Result<()> {
    let anna = mcp_user("Anna", "en").await?;
    let id = with_passkey(&anna, "iPhone").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let renamed = mcp_call(
        &app,
        &token,
        "passkeys_rename",
        json!({ "passkey": id, "name": "  Work phone  " }),
    )
    .await;

    assert_eq!(
        renamed["structuredContent"],
        json!({ "message": "Passkey renamed.", "passkey": id, "name": "Work phone" }),
        "{renamed}"
    );
    assert_eq!(name_of(id).await?.as_deref(), Some("Work phone"));
    let longest = "x".repeat(100);
    let padded = mcp_call(
        &app,
        &token,
        "passkeys_rename",
        json!({ "passkey": id, "name": format!(" {longest} ") }),
    )
    .await;
    assert_eq!(padded["structuredContent"]["name"], json!(longest), "{padded}");
    let logged = SecurityEvent::query()
        .filter(SecurityEvent::user_id.eq(anna.id))
        .filter(SecurityEvent::kind.eq(Kind::PasskeyRenamed))
        .count()
        .await?;
    assert_eq!(logged, 2);

    // The same rule as in the browser: a right-to-left override would turn the name around in the list.
    for (name, message) in [
        ("", "The name field is required."),
        ("tab\there", INVALID_NAME),
        ("\u{202E}yekssap", INVALID_NAME),
        (&"x".repeat(101), INVALID_NAME),
    ] {
        let refused = mcp_call(&app, &token, "passkeys_rename", json!({ "passkey": id, "name": name })).await;
        assert_eq!(refused["isError"], json!(true), "{refused}");
        assert!(
            refused["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.contains(message)),
            "{refused}"
        );
    }
    assert_eq!(name_of(id).await?, Some(longest), "the refused names change nothing");

    Ok(())
}

#[laravel::test]
async fn the_right_and_the_record_are_checked_before_the_input(app: Application) -> laravel::Result<()> {
    let anna = mcp_user("Anna", "de").await?;
    let bob = mcp_user("Bob", "de").await?;
    let bobs = with_passkey(&bob, "Bobs Laptop").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    // Another account's passkey, and one that isn't there, are not found before the name is checked.
    for passkey in [json!(bobs), json!(bobs + 1000), json!(null), json!("x")] {
        let refused = mcp_call(
            &app,
            &token,
            "passkeys_rename",
            json!({ "passkey": passkey, "name": "" }),
        )
        .await;
        assert_eq!(
            (refused["isError"].clone(), refused["content"][0]["text"].clone()),
            (json!(true), json!("Nicht gefunden.")),
            "{passkey}"
        );
    }
    assert_eq!(name_of(bobs).await?.as_deref(), Some("Bobs Laptop"));

    // A token for another area has neither tool.
    let mia = mcp_user("Mia", "de").await?;
    mia.give_permission(&MANAGE_USERS).await?;
    with_passkey(&mia, "Laptop").await?;
    let users = mcp_token(&mia, &[Area::Users], false).await?;
    let tools = mcp_tools(&app, &users).await;
    assert!(tools.contains(&"users_list".to_owned()), "{tools:?}");
    assert!(!tools.iter().any(|tool| tool.starts_with("passkeys_")), "{tools:?}");

    // A read-only token has no tool that writes.
    let reading = mcp_token(&anna, &[Area::Profile], true).await?;
    mcp(
        &app,
        &reading,
        "tools/call",
        json!({ "name": "passkeys_rename", "arguments": { "passkey": bobs, "name": "" } }),
    )
    .await
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: passkeys_rename" } }));
    mcp(
        &app,
        "not-a-token",
        "tools/call",
        json!({ "name": "passkeys_list", "arguments": {} }),
    )
    .await
    .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn no_tool_adds_or_removes_a_passkey(app: Application) -> laravel::Result<()> {
    let anna = mcp_user("Anna", "de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let tools = mcp_tools(&app, &token).await;

    assert!(tools.contains(&"passkeys_list".to_owned()), "{tools:?}");
    assert!(tools.contains(&"passkeys_rename".to_owned()), "{tools:?}");
    assert!(
        !tools
            .iter()
            .any(|tool| tool.starts_with("passkeys_") && tool != "passkeys_list" && tool != "passkeys_rename"),
        "{tools:?}"
    );

    Ok(())
}

#[laravel::test]
async fn a_managers_token_works_with_a_passkey_as_the_second_factor(app: Application) -> laravel::Result<()> {
    let anna = mcp_user("Anna", "de").await?;
    anna.give_permission(&MANAGE_USERS).await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();

    with_passkey(&anna, "iPhone").await?;

    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_lists_of_accounts_count_a_passkey_as_a_second_factor(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada", "de").await?;
    ada.give_permission(&MANAGE_USERS).await?;
    with_passkey(&ada, "iPhone").await?;
    let bob = mcp_user("Bob", "de").await?;
    with_passkey(&bob, "Laptop").await?;
    let token = mcp_token(&ada, &[Area::Users], true).await?;

    let listed = mcp_call(&app, &token, "users_list", json!({})).await;
    let got = mcp_call(&app, &token, "users_get", json!({ "user": bob.id })).await;

    let bob_listed = listed["structuredContent"]["users"]
        .as_array()
        .and_then(|users| users.iter().find(|user| user["id"] == json!(bob.id)))
        .cloned()
        .unwrap_or_default();
    assert_eq!(bob_listed["two_factor"], json!(true), "{listed}");
    assert_eq!(got["structuredContent"]["two_factor"], json!(true), "{got}");

    Ok(())
}

#[laravel::test]
async fn the_super_admin_switches_passkeys_with_a_token(app: Application) -> laravel::Result<()> {
    let sam =
        create!(User::factory() { name: "Sam", email: "sam@example.com", locale: StoredLocale::stored("en") }).await?;
    let mut sam = sam;
    laravel::model::update!(sam { is_super_admin: true }).await?;
    sam.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&sam).await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;

    let read = mcp_call(&app, &token, "authentication_get", json!({})).await;
    assert_eq!(read["structuredContent"]["settings"]["passkeys"], json!(true), "{read}");

    let off = mcp_call(&app, &token, "authentication_update", json!({ "passkeys": false })).await;
    assert_eq!(off["structuredContent"]["settings"]["passkeys"], json!(false), "{off}");
    let kept = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "new_device_mail": true }),
    )
    .await;
    assert_eq!(
        kept["structuredContent"]["settings"]["passkeys"],
        json!(false),
        "{kept}"
    );
    let on = mcp_call(&app, &token, "authentication_update", json!({ "passkeys": true })).await;
    assert_eq!(on["structuredContent"]["settings"]["passkeys"], json!(true), "{on}");
    assert!(app.scope(Methods::current).await?.passkeys());

    Ok(())
}
