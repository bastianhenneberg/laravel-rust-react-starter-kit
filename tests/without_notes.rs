//! A build without the `notes` feature: no page, route, MCP tool, module entry or text of the notes, and an
//! installation that had them, with their table, rows, switch, tokens, MCP switches and audit entries still in the
//! database, keeps working.

#![cfg(not(feature = "notes"))]

#[path = "../database/migrations/notes/2026_12_08_100000_create_notes_table.rs"]
mod create_notes_table;

use app::http::handlers::{home, super_admin::modules};
#[cfg(feature = "mcp")]
use app::http::handlers::{profile, users};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::User;
use app::modules::fixture;
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_USERS, USE_MCP};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token, mcp_tools};
use laravel::db;
use laravel::testing::prelude::*;
use laravel_rust_audit::http;
use laravel_rust_localization::{Locale, Translator};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::McpArea;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::administration::{show, update};
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

const MIGRATION: &str = "2026_12_08_100000_create_notes_table";

async fn super_admin() -> laravel::Result<User> {
    User::factory()
        .super_admin()
        .with_permissions([
            #[cfg(feature = "mcp")]
            USE_MCP,
        ])
        .with_second_factor()
        .create()
        .await
}

/// What a build with the notes left behind: their table and its migration, a note, the module switched on, and the
/// notes as the module `user` used last.
async fn left_by_a_build_with_notes(user: &User) -> laravel::Result<()> {
    db::transaction(async |tx| create_notes_table::migrate(tx).await).await?;
    db::query!("INSERT INTO migrations (migration, batch) VALUES ({MIGRATION}, 1)")
        .update()
        .await?;
    db::query!("INSERT INTO notes (title, created_by) VALUES ('Einkauf', {user.id})")
        .update()
        .await?;
    db::query!("INSERT INTO features (name, scope, value) VALUES ('module.notes', '__laravel_global', 'true')")
        .update()
        .await?;
    db::query!("UPDATE users SET last_module = 'notes' WHERE id = {user.id}")
        .update()
        .await?;

    Ok(())
}

#[laravel::test]
async fn no_page_or_menu_names_the_notes(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;

    app.get("/notes").acting_as(&root).await.assert_not_found();
    app.get("/notes/create").acting_as(&root).await.assert_not_found();

    assert!(
        app::modules::ALL.iter().all(|module| module.name != "notes"),
        "{:?}",
        app::modules::ALL
    );
    assert!(
        app::testing::module_bar(&app, &root)
            .await?
            .iter()
            .all(|module| module.name != "notes")
    );
    app.get(route!(modules::index)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .component("super-admin/Modules")
        .has_count("modules", app::modules::ALL.len())
        .satisfies("modules", |modules: Vec<Value>| {
            modules.iter().all(|module| module["name"] != "notes")
        })
        .satisfies("module_links", |links: Vec<Value>| {
            links.iter().all(|link| link["href"] != "/notes")
        })
        .missing("translations.app.notes");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn no_mcp_tool_or_area_names_the_notes(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    let token = mcp_token(&root, Area::ALL, false).await?;

    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"profile_get".to_owned()), "{tools:?}");
    assert!(tools.iter().all(|tool| !tool.starts_with("notes")), "{tools:?}");
    assert!(Area::ALL.iter().all(|area| area.name() != "notes"));

    Ok(())
}

#[laravel::test]
async fn the_texts_of_the_notes_are_not_loaded(app: Application) -> laravel::Result<()> {
    let translator = app.scope(laravel::resolve::<Translator>).await?;
    for language in ["de", "en"] {
        for key in ["app.notes.title", "mcp.tools.notes_list", "permissions.groups.notes"] {
            assert_eq!(
                translator.translate(&Locale::parse(language)?, key, ()),
                key,
                "{language}"
            );
        }
    }

    Ok(())
}

#[laravel::test]
async fn the_notes_bring_no_migration(app: Application) -> laravel::Result<()> {
    app.assert_database_missing("migrations", json!({ "migration": MIGRATION }))
        .await;
    assert!(!db::transaction(async |tx| tx.schema().has_table("notes").await).await?);

    Ok(())
}

// An installation that ran a build with the notes keeps their table and rows; this build leaves them alone and serves
// its pages as before, and the notes, remembered as the module used last, give way to the first module open to the
// user.
#[laravel::test]
async fn what_a_build_with_notes_left_changes_nothing(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;
    left_by_a_build_with_notes(&user).await?;

    let first = app::testing::module_bar(&app, &user).await?[0].home();
    app.get(route!(home::show)?)
        .acting_as(&user)
        .await
        .assert_redirect_to(laravel::url::to(&first));
    app.get(route!(fixture::index)?).acting_as(&user).await.assert_ok();
    app.get("/notes").acting_as(&user).await.assert_not_found();

    // Deleting the author still sets their notes' author to null, as the table's key says.
    user.delete().await?;
    app.assert_database_has("notes", json!({ "title": "Einkauf", "created_by": null }))
        .await;

    Ok(())
}

// A token made by a build with the notes holds their area next to others: here it keeps working in the others,
// `notes` grants nothing, and both token lists show it with the others only.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_token_that_held_the_notes_keeps_its_other_areas(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    root.give_permission(&MANAGE_USERS).await?;
    let token = mcp_token(&root, &[Area::Profile, Area::Users], false).await?;
    db::query!(r#"UPDATE api_tokens SET abilities = '["mcp:write","notes","profile","users"]'"#)
        .update()
        .await?;

    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"profile_get".to_owned()), "{tools:?}");
    assert!(tools.contains(&"users_list".to_owned()), "{tools:?}");
    assert!(tools.iter().all(|tool| !tool.starts_with("notes")), "{tools:?}");
    let answer = mcp_call(&app, &token, "profile_get", json!({})).await;
    assert_ne!(answer["isError"], json!(true), "{answer}");

    app.get(route!(profile::edit)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .has_count("mcp.tokens", 1)
        .has_count("mcp.tokens.0.areas", 2)
        .equals("mcp.tokens.0.areas.0.name", "profile")
        .equals("mcp.tokens.0.areas.1.name", "users");
    app.get(route!(users::edit, &root)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .has_count("mcp_tokens.tokens", 1);

    Ok(())
}

// The settings page shows the areas of this build, and saving it keeps the switch a build with notes stored for them,
// so a later build with notes doesn't open the area the super admin had closed.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn saving_the_mcp_settings_keeps_the_switch_of_the_notes(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    db::query!(
        r#"INSERT INTO features (name, scope, value) VALUES ('mcp-access_areas', '__laravel_global', '{{"notes":"off","roles":"read_only"}}')"#
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO features (name, scope, value) VALUES ('mcp-access_areas_stored', '__laravel_global', 'true')"
    )
    .update()
    .await?;

    app.get(route!(show)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Settings")
        .has_count("areas", Area::ALL.len())
        .satisfies("areas", |areas: Vec<Value>| {
            areas.iter().all(|area| area["name"] != "notes")
        });
    assert!(Area::ALL.iter().all(|area| area.name() != "notes"));

    app.put(route!(update)?)
        .acting_as(&root)
        .json(json!({ "enabled": true, "areas": { "roles": "off" } }))
        .header("X-Inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .follow_redirects()
        .await
        .assert_header("X-Inertia", "true")
        .assert_inertia()
        .component("vendor/mcp-access/Settings");

    let stored: Vec<String> = db::table("features")
        .filter(db::col("name").eq("mcp-access_areas"))
        .pluck::<String>("value")
        .await?;
    let stored: Value = serde_json::from_str(&stored.concat())?;
    assert_eq!(stored, json!({ "notes": "off", "roles": "off" }));

    Ok(())
}

// An entry about a note stays readable in the words of a build with the notes: the audit log's are in every build.
#[laravel::test]
async fn an_entry_about_a_note_stays_readable(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    db::query!(
        r#"INSERT INTO audit_entries (occurred_at, action, subject_type, subject_id, subject_label, actor_type, actor_id, actor_label, changes)
           VALUES (now(), 'updated', 'note', '7', 'Einkauf', 'user', {root.id}, 'Root', '[{{"field":"title","old":"A","new":"B"}}]')"#
    )
    .update()
    .await?;
    let entry: Vec<i64> = db::table("audit_entries")
        .filter(db::col("subject_type").eq("note"))
        .pluck::<i64>("id")
        .await?;
    let index = route!(http::index::<User>)?;

    app.get(&index).acting_as(&root).await.assert_ok();
    app.get(format!("{index}?subject=note"))
        .acting_as(&root)
        .await
        .assert_ok();
    app.get(route!(http::show::<User>, entry[0])?)
        .acting_as(&root)
        .header("accept-language", "de")
        .await
        .assert_inertia()
        .equals("entry.subject.kind_label", "Notiz")
        .equals("entry.changes.0.label", "Titel");

    Ok(())
}
