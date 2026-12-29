//! The example module, in a build with the feature `notes`.

#![cfg(all(feature = "mcp", feature = "notes"))]

use app::mcp::Area;
use app::models::{Note, ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_NOTES, USE_MCP};
use app::testing::{mcp, mcp_call, mcp_token, mcp_tools, with_notes};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

const TOOLS: [&str; 5] = [
    "notes_list",
    "notes_get",
    "notes_create",
    "notes_update",
    "notes_delete",
];

async fn keeper() -> laravel::Result<User> {
    with_notes().await?;
    let ada = create!(User::factory() { name: "Ada", locale: StoredLocale::stored("de") }).await?;
    ada.give_permission(&USE_MCP).await?;
    ada.give_permission(&MANAGE_NOTES).await?;

    Ok(ada)
}

fn refusal(result: &Value) -> (Value, Value) {
    (result["isError"].clone(), result["content"][0]["text"].clone())
}

#[laravel::test]
async fn only_note_keepers_see_the_tools_while_the_module_is_on(app: Application) -> laravel::Result<()> {
    let ada = keeper().await?;
    let token = mcp_token(&ada, &[Area::Notes], false).await?;
    let reading = mcp_token(&ada, &[Area::Notes], true).await?;

    assert_eq!(mcp_tools(&app, &token).await, TOOLS);
    assert_eq!(mcp_tools(&app, &reading).await, TOOLS[..2]);

    app::modules::notes::MODULE.switch(false).await?;
    assert_eq!(mcp_tools(&app, &token).await, Vec::<String>::new());
    app::modules::notes::MODULE.switch(true).await?;
    assert_eq!(mcp_tools(&app, &token).await, TOOLS);

    ada.revoke_permission(&MANAGE_NOTES).await?;
    assert_eq!(mcp_tools(&app, &token).await, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn notes_are_written_changed_and_deleted_as_on_their_pages(app: Application) -> laravel::Result<()> {
    let ada = keeper().await?;
    let token = mcp_token(&ada, &[Area::Notes], false).await?;

    let written = mcp_call(
        &app,
        &token,
        "notes_create",
        json!({ "title": "Einkauf", "body": "Milch" }),
    )
    .await;
    assert_eq!(written["isError"], json!(false), "{written}");
    assert_eq!(written["structuredContent"]["message"], json!("Notiz angelegt."));
    assert_eq!(written["structuredContent"]["note"]["author"], json!("Ada"));
    let id = written["structuredContent"]["note"]["id"].as_i64().unwrap_or_default();
    app.assert_database_has(
        "notes",
        json!({ "id": id, "title": "Einkauf", "body": "Milch", "created_by": ada.id }),
    )
    .await;

    let listed = mcp_call(&app, &token, "notes_list", json!({ "search": "milch" })).await;
    assert_eq!(listed["structuredContent"]["notes"][0]["id"], json!(id));
    assert_eq!(listed["structuredContent"]["last_page"], json!(1));
    let got = mcp_call(&app, &token, "notes_get", json!({ "note": id })).await;
    assert_eq!(got["structuredContent"]["title"], json!("Einkauf"));

    let changed = mcp_call(
        &app,
        &token,
        "notes_update",
        json!({ "note": id, "title": "Wocheneinkauf" }),
    )
    .await;
    assert_eq!(changed["structuredContent"]["message"], json!("Notiz gespeichert."));
    // What a call leaves out stays, as in a form; a text sent empty goes.
    assert_eq!(
        changed["structuredContent"]["note"]["body"],
        json!("Milch"),
        "{changed}"
    );
    assert_eq!(
        changed["structuredContent"]["note"]["author"],
        json!("Ada"),
        "{changed}"
    );
    app.assert_database_has("notes", json!({ "id": id, "title": "Wocheneinkauf", "body": "Milch" }))
        .await;
    let emptied = mcp_call(&app, &token, "notes_update", json!({ "note": id, "body": null })).await;
    assert_eq!(emptied["structuredContent"]["note"]["body"], json!(null), "{emptied}");
    app.assert_database_has("notes", json!({ "id": id, "title": "Wocheneinkauf", "body": null }))
        .await;

    let deleted = mcp_call(&app, &token, "notes_delete", json!({ "note": id })).await;
    assert_eq!(deleted["structuredContent"]["message"], json!("Notiz gelöscht."));
    app.assert_database_count("notes", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_service_account_writes_notes_without_an_author(app: Application) -> laravel::Result<()> {
    with_notes().await?;
    let robot = ServiceAccount::factory().create().await?;
    robot.give_permission(&MANAGE_NOTES).await?;
    let token = mcp_token(&robot, &[Area::Notes], false).await?;

    let written = mcp_call(&app, &token, "notes_create", json!({ "title": "Import" })).await;

    assert_eq!(written["structuredContent"]["note"]["author"], json!(null), "{written}");
    app.assert_database_has("notes", json!({ "title": "Import", "created_by": null }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_note_is_found_before_its_changes_are_read(app: Application) -> laravel::Result<()> {
    let ada = keeper().await?;
    let token = mcp_token(&ada, &[Area::Notes], false).await?;
    let note = Note::factory().create().await?;
    let invalid = |id: i64| json!({ "note": id, "title": "", "body": 5 });

    for tool in ["notes_get", "notes_update", "notes_delete"] {
        let refused = mcp_call(&app, &token, tool, invalid(999_999)).await;
        assert_eq!(refusal(&refused), (json!(true), json!("Nicht gefunden.")), "{tool}");
    }

    let refused = mcp_call(&app, &token, "notes_update", invalid(note.id)).await;
    assert_eq!(refused["isError"], json!(true));
    assert!(refused["structuredContent"]["errors"]["title"].is_array(), "{refused}");
    let refused = mcp_call(&app, &token, "notes_create", json!({ "title": "x".repeat(201) })).await;
    assert!(refused["structuredContent"]["errors"]["title"].is_array(), "{refused}");
    assert_eq!(Note::find_or_fail(note.id).await?.title, note.title);
    app.assert_database_count("notes", 1).await;

    // Without the right, no tool even reads the input.
    ada.revoke_permission(&MANAGE_NOTES).await?;
    for tool in TOOLS {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": invalid(note.id) }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }

    Ok(())
}
