//! The example module, in a build with the feature `notes`.

#![cfg(feature = "notes")]

mod races;

use app::http::handlers::profile;
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{Note, User};
use app::modules::notes::handlers::notes;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::permissions::{MANAGE_NOTES, MANAGE_ROLES, MANAGE_USERS};
use app::testing::{audit_trail, note_keeper};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role, roles};
use races::{Race, database_server, hold_until, on_fresh_database};

#[laravel::test]
async fn guests_and_users_without_the_right_stay_out(app: Application) -> laravel::Result<()> {
    app::testing::with_notes().await?;
    let note = Note::factory().create().await?;
    let pages = [
        route!(notes::index)?,
        route!(notes::create)?,
        route!(notes::edit, &note)?,
    ];

    for page in &pages {
        app.get(page).await.assert_redirect_to("/login");
    }
    app.post(route!(notes::store)?)
        .form([("title", "Einkauf")])
        .await
        .assert_redirect_to("/login");
    app.put(route!(notes::update, &note)?)
        .form([("title", "Anders")])
        .await
        .assert_redirect_to("/login");
    app.delete(route!(notes::destroy, &note)?)
        .await
        .assert_redirect_to("/login");

    let bob = User::factory().create().await?;
    bob.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&bob).await?;
    for page in &pages {
        app.get(page).acting_as(&bob).await.assert_not_found();
    }
    app.post(route!(notes::store)?)
        .acting_as(&bob)
        .form([("title", "Einkauf")])
        .await
        .assert_not_found();
    app.put(route!(notes::update, &note)?)
        .acting_as(&bob)
        .form([("title", "Anders")])
        .await
        .assert_not_found();
    app.delete(route!(notes::destroy, &note)?)
        .acting_as(&bob)
        .await
        .assert_not_found();

    app.assert_database_count("notes", 1).await;
    app.assert_database_has("notes", json!({ "id": note.id, "title": note.title }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_switched_off_module_has_no_notes(app: Application) -> laravel::Result<()> {
    let olga = note_keeper().await?;
    let note = Note::factory().create().await?;
    let open = app::testing::module_bar(&app, &olga).await?.len();
    app::modules::notes::MODULE.switch(false).await?;

    app.get(route!(notes::index)?).acting_as(&olga).await.assert_not_found();
    app.put(route!(notes::update, &note)?)
        .acting_as(&olga)
        .form([("title", "Anders")])
        .await
        .assert_not_found();

    app.get(route!(profile::edit)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("module_links", open - 1);
    assert_eq!(Note::find_or_fail(note.id).await?.title, note.title);

    Ok(())
}

/// The groups of rights before the notes': the administration's, MCP's in a build with it, and the log's.
const GROUPS_BEFORE_THE_NOTES: usize = if cfg!(feature = "mcp") { 3 } else { 2 };

/// Who manages roles, by the role pages and over MCP.
async fn role_manager() -> laravel::Result<User> {
    let ada = User::factory().create().await?;
    ada.give_permission(&MANAGE_ROLES).await?;
    #[cfg(feature = "mcp")]
    ada.give_permission(&USE_MCP).await?;
    // Holding it, she could grant it, so only a missing module refuses it.
    ada.give_permission(&MANAGE_NOTES).await?;
    app::testing::with_second_factor(&ada).await?;

    Ok(ada)
}

/// What a token of the role manager sees of the notes' right: whether the catalog offers it, and whether the
/// administrator role holds it.
#[cfg(feature = "mcp")]
async fn the_notes_right_through_mcp(app: &Application, ada: &User) -> laravel::Result<(bool, bool)> {
    let administrator = app::testing::administrator_role().await?;
    let token = mcp_token(ada, &[Area::Roles], false).await?;
    let catalog = mcp_call(app, &token, "permissions_list", json!({})).await;
    let offered = catalog["structuredContent"]["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group["permissions"].as_array().into_iter().flatten())
        .any(|permission| permission["name"] == "notes.manage");
    let role = mcp_call(app, &token, "roles_get", json!({ "role": administrator.id })).await;
    let held = role["structuredContent"]["permissions"]
        .as_array()
        .is_some_and(|names| names.contains(&json!("notes.manage")));

    Ok((offered, held))
}

#[laravel::test]
async fn while_the_module_is_off_its_right_is_neither_offered_nor_granted(app: Application) -> laravel::Result<()> {
    app::modules::notes::MODULE.switch(false).await?;
    let ada = role_manager().await?;

    app.get(route!(roles::create)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("groups", GROUPS_BEFORE_THE_NOTES);
    #[cfg(feature = "mcp")]
    assert_eq!(the_notes_right_through_mcp(&app, &ada).await?, (false, false));

    app.post(route!(roles::store)?)
        .acting_as(&ada)
        .form([("name", "Redaktion"), ("permissions[]", "notes.manage")])
        .await
        .assert_invalid_messages(&[("permissions", "The selected permission does not exist.")]);
    app.assert_database_missing("roles", json!({ "name": "Redaktion" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn while_the_module_is_on_its_right_is_offered_and_the_administrators_hold_it(
    app: Application,
) -> laravel::Result<()> {
    app::testing::with_notes().await?;
    let ada = role_manager().await?;

    app.get(route!(roles::create)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("groups", GROUPS_BEFORE_THE_NOTES + 1)
        .equals(
            &format!("groups.{GROUPS_BEFORE_THE_NOTES}.permissions.0.name"),
            "notes.manage",
        );
    #[cfg(feature = "mcp")]
    assert_eq!(the_notes_right_through_mcp(&app, &ada).await?, (true, true));

    app.post(route!(roles::store)?)
        .acting_as(&ada)
        .form([("name", "Redaktion"), ("permissions[]", "notes.manage")])
        .await
        .assert_redirect_to(route!(roles::index)?);
    let editors = Role::query().filter(Role::name.eq("Redaktion")).first().await?;
    app.assert_database_has(
        "role_permissions",
        json!({ "role_id": editors.map(|role| role.id), "permission": "notes.manage" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn the_list_shows_the_latest_change_first_and_finds_by_title_or_text(app: Application) -> laravel::Result<()> {
    let olga = note_keeper().await?;
    let gone = User::factory().create().await?;
    let older = create!(Note {
        title: "Urlaubsplan",
        body: Some("Ostsee im Juni"),
        created_by: Some(olga.id),
    })
    .await?;
    create!(Note {
        title: "Einkauf",
        created_by: Some(gone.id),
    })
    .await?;
    gone.delete().await?;

    app.get(route!(notes::index)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("notes/Index")
        .has_count("notes", 2)
        .equals("notes.0.title", "Einkauf")
        .equals("notes.0.author", json!(null))
        .equals("notes.1.title", "Urlaubsplan")
        .equals("notes.1.author", olga.name.as_str())
        .equals("notes.1.href", route!(notes::edit, &older)?)
        .equals("pages.total", 2)
        .equals("create", route!(notes::create)?);

    app.get(format!("{}?search=ostsee", route!(notes::index)?))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("notes", 1)
        .equals("notes.0.title", "Urlaubsplan")
        .equals("query.search", "ostsee");

    app.get(format!("{}?page=9", route!(notes::index)?))
        .acting_as(&olga)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_note_is_written_changed_and_deleted(app: Application) -> laravel::Result<()> {
    let olga = note_keeper().await?;

    app.get(route!(notes::create)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("notes/Form")
        .equals("note", json!(null))
        .equals("action", route!(notes::store)?);

    app.post(route!(notes::store)?)
        .acting_as(&olga)
        .form([("title", "Einkauf"), ("body", "Milch, Brot")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("notes/Index")
        .flash("toast", json!({ "type": "success", "message": "Note created." }));
    let note = Note::query().first().await?.ok_or_else(|| laravel::abort(404))?;
    app.assert_database_has(
        "notes",
        json!({ "title": "Einkauf", "body": "Milch, Brot", "created_by": olga.id }),
    )
    .await;

    app.get(route!(notes::edit, &note)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("note.title", "Einkauf")
        .equals("note.body", "Milch, Brot")
        .equals("note.destroy", route!(notes::destroy, &note)?)
        .equals("action", route!(notes::update, &note)?);

    app.put(route!(notes::update, &note)?)
        .acting_as(&olga)
        .form([("title", "Wocheneinkauf"), ("body", "  ")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", json!({ "type": "success", "message": "Note saved." }));
    app.assert_database_has(
        "notes",
        json!({ "id": note.id, "title": "Wocheneinkauf", "body": null, "created_by": olga.id }),
    )
    .await;

    app.delete(route!(notes::destroy, &note)?)
        .acting_as(&olga)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", json!({ "type": "success", "message": "Note deleted." }));
    app.assert_database_count("notes", 0).await;

    let root = User::factory().super_admin().create().await?;
    let trail = audit_trail(&root, "note", note.id).await?;
    assert_eq!(
        trail.iter().map(|entry| entry.action.as_str()).collect::<Vec<_>>(),
        ["deleted", "updated", "created"]
    );

    Ok(())
}

// The form sends only what its user changed: whoever gives a note another title doesn't bring back a text someone
// changed since the form was opened, nor the other way round.
#[laravel::test]
async fn a_save_leaves_what_it_does_not_name_as_someone_else_changed_it(app: Application) -> laravel::Result<()> {
    let olga = note_keeper().await?;
    let note = create!(Note {
        title: "Einkauf",
        body: Some("Milch")
    })
    .await?;
    let save = async |fields: serde_json::Value| -> laravel::Result<()> {
        app.put(route!(notes::update, &note)?)
            .acting_as(&olga)
            .json(fields)
            .await
            .assert_redirect_to(route!(notes::index)?);

        Ok(())
    };

    save(json!({ "body": "Milch, Brot" })).await?;
    save(json!({ "title": "Wocheneinkauf" })).await?;
    app.assert_database_has(
        "notes",
        json!({ "id": note.id, "title": "Wocheneinkauf", "body": "Milch, Brot" }),
    )
    .await;

    save(json!({})).await?;
    app.assert_database_has(
        "notes",
        json!({ "id": note.id, "title": "Wocheneinkauf", "body": "Milch, Brot" }),
    )
    .await;
    save(json!({ "body": "" })).await?;
    app.assert_database_has(
        "notes",
        json!({ "id": note.id, "title": "Wocheneinkauf", "body": null }),
    )
    .await;

    Ok(())
}

// Both saves have read the note before either changes it: the later one changes the note as it then is, so the log
// tells the new title once.
#[laravel::test(app = database_server)]
async fn the_same_save_twice_at_once_is_logged_once(_server: Application) -> laravel::Result<()> {
    on_fresh_database("notes_races", async |own| {
        let olga = note_keeper().await?;
        let note = create!(Note {
            title: "Einkauf",
            body: Some("Milch")
        })
        .await?;
        let race = Race::with_second_side(1);
        let row = format!("SELECT id FROM notes WHERE id = {} FOR UPDATE", note.id);
        let save = async || -> laravel::Result<TestResponse> {
            race.holding.wait().await?;

            Ok(own
                .put(route!(notes::update, &note)?)
                .acting_as(&olga)
                .json(json!({ "title": "Wocheneinkauf" }))
                .await)
        };

        let (held, first, second) = laravel::task::join!(hold_until(&row, &race), save(), race.second_side(save()));
        held?;

        for saved in [first?, second?] {
            saved.assert_redirect_to(route!(notes::index)?);
        }
        own.assert_database_has(
            "notes",
            json!({ "id": note.id, "title": "Wocheneinkauf", "body": "Milch" }),
        )
        .await;
        let root = User::factory().super_admin().create().await?;
        let trail = audit_trail(&root, "note", note.id).await?;
        assert_eq!(
            trail.iter().map(|entry| entry.action.as_str()).collect::<Vec<_>>(),
            ["updated", "created"]
        );

        Ok(())
    })
    .await
}

#[laravel::test(app = app::testing::in_german)]
async fn a_note_needs_a_printable_title_of_reasonable_length(app: Application) -> laravel::Result<()> {
    let olga = note_keeper().await?;
    let note = Note::factory().create().await?;

    for fields in [
        vec![("body", "ohne Titel")],
        vec![("title", "")],
        vec![("title", "Ein\u{202e}kauf")],
        vec![("title", &*"x".repeat(201))],
    ] {
        app.post(route!(notes::store)?)
            .acting_as(&olga)
            .form(fields.clone())
            .await
            .assert_invalid(&["title"]);
    }
    app.post(route!(notes::store)?)
        .acting_as(&olga)
        .form([("title", "Lang"), ("body", &*"x".repeat(10_001))])
        .await
        .assert_invalid(&["body"]);
    app.put(route!(notes::update, &note)?)
        .acting_as(&olga)
        .form([("title", "")])
        .await
        .assert_invalid(&["title"]);

    app.post(route!(notes::store)?)
        .acting_as(&olga)
        .from(&route!(notes::create)?)
        .form([("title", "")])
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("errors.title", "Das Feld Titel ist erforderlich.");

    app.assert_database_count("notes", 1).await;
    assert_eq!(Note::find_or_fail(note.id).await?.title, note.title);

    Ok(())
}

#[laravel::test]
async fn an_unknown_note_is_not_found(app: Application) -> laravel::Result<()> {
    let olga = note_keeper().await?;

    app.get("/notes/999999/edit").acting_as(&olga).await.assert_not_found();
    app.put("/notes/999999")
        .acting_as(&olga)
        .form([("title", "Anders")])
        .await
        .assert_not_found();
    app.delete("/notes/999999").acting_as(&olga).await.assert_not_found();

    Ok(())
}

// The table came with the app's migrations before the module brought it: under the same name, a database migrated
// then runs nothing new.
#[laravel::test]
async fn the_module_brings_its_table_under_the_name_of_its_first_migration(app: Application) -> laravel::Result<()> {
    app.assert_database_has(
        "migrations",
        json!({ "migration": "2026_12_08_100000_create_notes_table" }),
    )
    .await;

    Ok(())
}
