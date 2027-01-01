#![cfg(feature = "mcp")]

//! A field no tool takes is refused by its name, in the caller's language, after the right and the record are checked,
//! instead of passed over as if the change it asked for had been made. So is a field a tool needs, left out or null.

use app::mail::TestMail;
use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP, names};
use app::testing::{mcp, mcp_call, mcp_token};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{McpAction, McpArea, Outcome};
use laravel_rust_permissions::HasPermissions;

#[laravel::test]
async fn every_tool_says_that_it_takes_no_other_fields(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin().with_permissions([USE_MCP]).with_second_factor() {}).await?;
    let token = mcp_token(&sam, Area::ALL, false).await?;

    let listed = mcp(&app, &token, "tools/list", json!({})).await.json();
    let tools = listed["result"]["tools"].as_array().cloned().unwrap_or_default();
    let open: Vec<&str> = tools
        .iter()
        .filter(|tool| tool["inputSchema"]["additionalProperties"] != json!(false))
        .filter_map(|tool| tool["name"].as_str())
        .collect();

    assert!(tools.len() > 30, "{listed}");
    assert_eq!(open, Vec::<&str>::new());

    Ok(())
}

#[laravel::test]
async fn a_field_a_tool_needs_left_out_or_null_is_refused_by_its_name(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin().with_permissions([USE_MCP]).with_second_factor() {}).await?;
    let token = mcp_token(&sam, Area::ALL, false).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;

    let needed = [
        ("roles_delete", json!({}), "role"),
        ("users_get", json!({}), "user"),
        ("service_accounts_get", json!({}), "service_account"),
        ("devtools_switch", json!({}), "shown"),
        #[cfg(feature = "notes")]
        ("notes_get", json!({}), "note"),
        #[cfg(feature = "oauth")]
        (
            "service_account_clients_delete",
            json!({ "service_account": import.id }),
            "client",
        ),
        #[cfg(feature = "oauth")]
        ("agents_disconnect", json!({}), "agent"),
        #[cfg(feature = "monitor")]
        ("monitoring_switch", json!({}), "recording"),
    ];

    for (tool, mut arguments, field) in needed {
        let left_out = mcp_call(&app, &token, tool, arguments.clone()).await;
        arguments[field] = json!(null);
        let null = mcp_call(&app, &token, tool, arguments).await;

        for refused in [left_out, null] {
            assert_eq!(refused["isError"], json!(true), "{tool}: {refused}");
            assert!(
                refused["structuredContent"]["errors"][field][0].is_string(),
                "{tool}: {refused}"
            );
        }
    }
    ServiceAccount::find_or_fail(import.id).await?;

    Ok(())
}

/// A manager of service accounts who reads and writes in `locale`.
async fn manager(locale: &str) -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([USE_MCP, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS])
            .with_second_factor() { locale: StoredLocale::stored(locale) }
    )
    .await
}

#[laravel::test]
async fn a_permission_sent_under_the_name_it_is_read_by_is_refused_in_both_languages(
    app: Application,
) -> laravel::Result<()> {
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;

    for (locale, message) in [
        ("en", "The tool has no such field."),
        ("de", "Dieses Feld kennt das Werkzeug nicht."),
    ] {
        let token = mcp_token(&manager(locale).await?, &[Area::ServiceAccounts], false).await?;
        let refused = mcp_call(
            &app,
            &token,
            "service_accounts_update",
            json!({ "service_account": import.id, "name": "Importer", "direct_permissions": [MANAGE_USERS.name()] }),
        )
        .await;

        assert_eq!(
            refused["structuredContent"]["errors"],
            json!({ "direct_permissions": [message] }),
            "{locale}: {refused}"
        );
    }
    let unchanged = ServiceAccount::find_or_fail(import.id).await?;
    assert_eq!(unchanged.name, "Import");
    assert_eq!(names(&unchanged.direct_permissions().await?), Vec::<&str>::new());
    let log = McpAction::query().get().await?;
    assert!(log.iter().all(|action| action.outcome == Outcome::Invalid), "{log:?}");

    // Without the field, the same change is made.
    let token = mcp_token(&manager("en").await?, &[Area::ServiceAccounts], false).await?;
    let renamed = mcp_call(
        &app,
        &token,
        "service_accounts_update",
        json!({ "service_account": import.id, "name": "Importer" }),
    )
    .await;
    assert_ne!(renamed["isError"], json!(true), "{renamed}");
    assert_eq!(ServiceAccount::find_or_fail(import.id).await?.name, "Importer");

    Ok(())
}

#[laravel::test]
async fn an_account_that_isnt_there_is_said_first(app: Application) -> laravel::Result<()> {
    let token = mcp_token(&manager("en").await?, &[Area::ServiceAccounts], false).await?;
    let change = json!({ "service_account": 999_999, "name": "Importer" });
    let mut with_field = change.clone();
    with_field["direct_permissions"] = json!([]);

    let without = mcp_call(&app, &token, "service_accounts_update", change).await;
    let with = mcp_call(&app, &token, "service_accounts_update", with_field).await;

    assert_eq!(without["content"][0]["text"], json!("Not found."), "{without}");
    assert_eq!(with["content"], without["content"]);

    Ok(())
}

#[laravel::test]
async fn no_test_email_goes_out_for_a_call_with_a_field_it_doesnt_take(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin().with_permissions([USE_MCP]).with_second_factor() {}).await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
    let mail = mail::fake();

    let refused = mcp_call(&app, &token, "test_mail_send", json!({ "to": "eve@example.com" })).await;

    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({ "to": ["The tool has no such field."] }),
        "{refused}"
    );
    mail.assert_sent_times::<TestMail>(0);

    let sent = mcp_call(&app, &token, "test_mail_send", json!({})).await;
    assert_eq!(sent["structuredContent"]["sent"], json!(true), "{sent}");
    mail.assert_sent_times::<TestMail>(1);

    Ok(())
}
