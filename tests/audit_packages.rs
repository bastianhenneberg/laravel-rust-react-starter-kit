//! What the packages change in their own tables, in the audit log: roles, the roles and permissions of an account, the
//! switches for MCP, and tokens issued and revoked. Each change leaves one entry naming who made it, in the browser or
//! through an MCP token; a refused one leaves none. Permissions, areas and their states are kept by their names and
//! read in each reader's language.

#![cfg(feature = "mcp")]

mod common;

use app::http::handlers::super_admin::theme;
use app::http::handlers::{profile, users};
use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP, VIEW_AUDIT};
use app::testing::{audit_trail, mcp_call, mcp_token, with_second_factor};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_audit::{Actor, AuditEntry, AuditFilter, FieldChange};
use laravel_rust_permissions::events::{AccessChanged, DirectPermissionsChanged, RolesChanged};
use laravel_rust_permissions::{HasPermissions, Role};
use serde_json::Value;

/// Someone who reads the whole log, and changes nothing here.
async fn reader() -> laravel::Result<User> {
    create!(User::factory().super_admin() { name: "Rita" }).await
}

/// Who manages roles, users and service accounts, in English, in the browser and through MCP: the entries keep the
/// installation's German.
async fn manager() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([MANAGE_ROLES, MANAGE_USERS, MANAGE_SERVICE_ACCOUNTS, USE_MCP])
            .with_second_factor() { name: "Ada", locale: StoredLocale::stored("en") }
    )
    .await
}

fn changes(entry: &AuditEntry) -> Vec<(&str, Option<&Value>, Option<&Value>)> {
    entry
        .changes
        .iter()
        .map(|FieldChange { field, old, new, .. }| (field.as_str(), old.as_ref(), new.as_ref()))
        .collect()
}

fn is_account(actor: &Actor, user: &User) -> bool {
    matches!(actor, Actor::Account { id, .. } if *id == user.id)
}

fn is_token_of(actor: &Actor, user: &User) -> bool {
    matches!(actor, Actor::Token { id, .. } if *id == user.id)
}

#[laravel::test(app = app::testing::working)]
async fn a_role_is_written_down_from_the_page_and_through_mcp(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Roles], false).await?;

    app.post("/administration/roles")
        .acting_as(&ada)
        .json(json!({ "name": "Vertrieb", "permissions": [MANAGE_USERS.name()] }))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .header("x-request-id", "req-role-1")
        .await
        .assert_redirect();
    let sales = Role::query().filter(Role::name.eq("Vertrieb")).first_or_fail().await?;
    let renamed = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": sales.id, "name": "Verkauf", "permissions": [] }),
    )
    .await;
    assert_ne!(renamed["isError"], json!(true), "{renamed}");
    let deleted = mcp_call(&app, &token, "roles_delete", json!({ "role": sales.id })).await;
    assert_ne!(deleted["isError"], json!(true), "{deleted}");

    let entries = audit_trail(&reader().await?, "role", sales.id).await?;
    let [deleted, updated, created] = entries.as_slice() else {
        panic!("{entries:?}");
    };
    assert_eq!(
        (created.action.as_str(), created.subject.label.as_str()),
        ("created", "Vertrieb")
    );
    assert!(is_account(&created.actor, &ada), "{:?}", created.actor);
    assert_eq!(created.request_id.as_deref(), Some("req-role-1"));
    assert_eq!(
        changes(created),
        [
            ("name", None, Some(&json!("Vertrieb"))),
            ("permissions", None, Some(&json!([MANAGE_USERS.name()]))),
        ]
    );
    assert_eq!(
        (updated.action.as_str(), updated.subject.label.as_str()),
        ("updated", "Verkauf")
    );
    assert!(is_token_of(&updated.actor, &ada), "{:?}", updated.actor);
    assert_eq!(
        changes(updated),
        [
            ("name", Some(&json!("Vertrieb")), Some(&json!("Verkauf"))),
            ("permissions", Some(&json!([MANAGE_USERS.name()])), Some(&json!([]))),
        ]
    );
    assert_eq!(deleted.action, "deleted");
    assert!(is_token_of(&deleted.actor, &ada), "{:?}", deleted.actor);
    assert_eq!(
        changes(deleted),
        [
            ("name", Some(&json!("Verkauf")), None),
            ("permissions", Some(&json!([])), None)
        ]
    );

    Ok(())
}

// Roles and permissions given together, in the browser or through a token, are one change: one entry with both.
#[laravel::test(app = app::testing::working)]
async fn the_roles_and_permissions_an_account_is_given_are_written_down(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    // A token can't give a user roles, only the browser can; it can a service account it creates.
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;

    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(json!({
            "name": "Bob",
            "email": "bob@example.com",
            "roles": [sales.id],
            "permissions": [MANAGE_ROLES.name()],
        }))
        .await
        .assert_redirect_to(route!(users::index)?);
    let created = mcp_call(
        &app,
        &token,
        "service_accounts_create",
        json!({ "name": "Import", "roles": [sales.id], "permissions": [MANAGE_USERS.name()] }),
    )
    .await;
    assert_ne!(created["isError"], json!(true), "{created}");

    let rita = reader().await?;
    let entries = audit_trail(&rita, "user", bob.id).await?;
    let [updated] = entries
        .iter()
        .filter(|entry| entry.action == "updated")
        .collect::<Vec<_>>()[..]
    else {
        panic!("one entry for the change of Bob's access: {entries:?}");
    };
    assert_eq!(
        changes(updated),
        [
            ("roles", Some(&json!([])), Some(&json!(["Vertrieb"]))),
            (
                "direct_permissions",
                Some(&json!([])),
                Some(&json!([MANAGE_ROLES.name()]))
            ),
        ]
    );
    assert!(is_account(&updated.actor, &ada), "{updated:?}");
    let import = ServiceAccount::query()
        .filter(ServiceAccount::name.eq("Import"))
        .first_or_fail()
        .await?;
    let entries = audit_trail(&rita, "service_account", import.id).await?;
    let [given] = entries
        .iter()
        .filter(|entry| entry.action == "updated")
        .collect::<Vec<_>>()[..]
    else {
        panic!("one entry for the access Import was made with: {entries:?}");
    };
    assert_eq!(
        changes(given),
        [
            ("roles", Some(&json!([])), Some(&json!(["Vertrieb"]))),
            (
                "direct_permissions",
                Some(&json!([])),
                Some(&json!([MANAGE_USERS.name()]))
            ),
        ]
    );
    assert!(is_token_of(&given.actor, &ada), "{given:?}");

    Ok(())
}

// A change that sends only the roles, or only the permissions, tells just that, and its entry names just that; one
// that sends both and changes only one of them names that one.
#[laravel::test(app = app::testing::working)]
async fn a_change_of_one_of_the_two_names_that_one(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let update = async |arguments: Value| {
        let answer = mcp_call(&app, &token, "service_accounts_update", arguments).await;
        assert_ne!(answer["isError"], json!(true), "{answer}");
    };

    let events = laravel::event::fake()
        .only::<RolesChanged>()
        .only::<DirectPermissionsChanged>()
        .only::<AccessChanged>();
    update(json!({ "service_account": import.id, "name": "Import", "roles": [sales.id] })).await;
    events
        .assert_dispatched_times::<RolesChanged>(1)
        .assert_not_dispatched::<DirectPermissionsChanged>()
        .assert_not_dispatched::<AccessChanged>();
    // The fake keeps the listeners from running, so the entries come from the changes after it.
    drop(events);

    update(json!({ "service_account": import.id, "name": "Import", "roles": [] })).await;
    update(json!({ "service_account": import.id, "name": "Import", "permissions": [MANAGE_USERS.name()] })).await;
    update(json!({
        "service_account": import.id, "name": "Import", "roles": [], "permissions": [],
    }))
    .await;

    let entries = audit_trail(&reader().await?, "service_account", import.id).await?;
    let mut named: Vec<_> = entries
        .iter()
        .filter(|entry| entry.action == "updated")
        .map(changes)
        .collect();
    named.reverse();
    assert_eq!(
        named,
        [
            vec![("roles", Some(&json!(["Vertrieb"])), Some(&json!([])))],
            vec![(
                "direct_permissions",
                Some(&json!([])),
                Some(&json!([MANAGE_USERS.name()]))
            )],
            vec![(
                "direct_permissions",
                Some(&json!([MANAGE_USERS.name()])),
                Some(&json!([]))
            )],
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn each_real_change_of_the_switches_for_mcp_is_written_down(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin() { name: "Sam", locale: StoredLocale::stored("en") }).await?;
    with_second_factor(&sam).await?;

    for _ in 0..2 {
        app.put("/super-admin/mcp/settings")
            .acting_as(&sam)
            .header("accept", "application/json")
            .json(json!({ "enabled": false, "areas": { "audit": "read_only" } }))
            .await
            .assert_ok();
    }

    let entries = audit_trail(&sam, "feature", "mcp").await?;
    let [switched] = entries.as_slice() else {
        panic!("{entries:?}");
    };
    assert_eq!(
        (switched.action.as_str(), switched.subject.label.as_str()),
        ("mcp_access.switched", "MCP")
    );
    assert!(is_account(&switched.actor, &sam), "{:?}", switched.actor);
    assert_eq!(
        changes(switched),
        [
            ("active", Some(&json!(true)), Some(&json!(false))),
            ("area_audit", Some(&json!("on")), Some(&json!("read_only"))),
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_token_issued_and_revoked_is_written_down_without_its_secret(app: Application) -> laravel::Result<()> {
    let bob = create!(User::factory() { name: "Bob" }).await?;
    bob.give_permission(&USE_MCP).await?;

    let issued = app
        .post(route!(profile::mcp_tokens::store)?)
        .acting_as(&bob)
        .from(&route!(profile::edit)?)
        .form([
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("areas[]", "profile"),
            ("current_password", "password"),
        ])
        .await;
    issued.assert_redirect();
    let token = bob.tokens().await?.remove(0);
    let hash: String = db::table("api_tokens").pluck::<String>("secret_hash").await?.concat();
    app.delete(route!(profile::mcp_tokens::destroy, &token)?)
        .acting_as(&bob)
        .from(&route!(profile::edit)?)
        .await
        .assert_redirect();

    let entries: Vec<AuditEntry> = audit_trail(&reader().await?, "user", bob.id)
        .await?
        .into_iter()
        .filter(|entry| entry.action.starts_with("mcp_tokens."))
        .collect();
    let [revoked, issued] = entries.as_slice() else {
        panic!("{entries:?}");
    };
    assert_eq!(issued.action, "mcp_tokens.issued");
    assert!(is_account(&issued.actor, &bob), "{:?}", issued.actor);
    assert_eq!(
        changes(issued)[..3],
        [
            ("mcp_access", None, Some(&json!("Laptop"))),
            ("mcp_access_areas", None, Some(&json!(["profile"]))),
            ("mcp_access_may_write", None, Some(&json!("yes"))),
        ]
    );
    assert_eq!(revoked.action, "mcp_tokens.revoked");
    assert_eq!(changes(revoked), [("mcp_access", Some(&json!(["Laptop"])), None)]);

    let stored: Vec<(db::Json<Value>, Option<db::Json<Value>>)> =
        db::table("audit_entries").select(["changes", "context"]).get().await?;
    let stored = stored
        .iter()
        .map(|(changes, context)| format!("{} {:?}", changes.0, context.as_ref().map(|context| &context.0)))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!hash.is_empty() && !stored.contains(&hash), "{stored}");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_refused_change_leaves_no_entry(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let viewer = User::factory().create().await?;
    viewer.give_permission(&VIEW_AUDIT).await?;
    with_second_factor(&viewer).await?;

    app.post("/administration/roles")
        .json(json!({ "name": "Vertrieb", "permissions": [] }))
        .await
        .assert_unauthorized();
    app.post("/administration/roles")
        .acting_as(&viewer)
        .json(json!({ "name": "Vertrieb", "permissions": [] }))
        .await
        .assert_not_found();
    app.post("/administration/roles")
        .acting_as(&ada)
        .header("accept", "application/json")
        .json(json!({ "name": "", "permissions": [] }))
        .await
        .assert_status(422);
    app.put("/super-admin/mcp/settings")
        .acting_as(&ada)
        .header("accept", "application/json")
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();

    let everything = laravel_rust_audit::list(&reader().await?, &AuditFilter::default())
        .await?
        .into_items();
    assert!(
        everything
            .iter()
            .all(|entry| ["user", "service_account"].contains(&entry.subject.kind.as_str())),
        "{everything:?}"
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn names_are_read_in_each_readers_language(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    mcp_token(&ada, &[Area::Roles, Area::ServiceAccounts], false).await?;
    app.post("/administration/roles")
        .acting_as(&ada)
        .json(json!({ "name": "Vertrieb", "permissions": [MANAGE_USERS.name()] }))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect();
    let sales = Role::query().filter(Role::name.eq("Vertrieb")).first_or_fail().await?;
    let sam = create!(User::factory().super_admin() { name: "Sam" }).await?;
    with_second_factor(&sam).await?;
    app.put("/super-admin/mcp/settings")
        .acting_as(&sam)
        .header("accept", "application/json")
        .json(json!({ "enabled": true, "areas": { "audit": "read_only" } }))
        .await
        .assert_ok();
    // ...and the app's own setting kept by its name, the theme.
    app.put(route!(theme::update)?)
        .acting_as(&sam)
        .json(json!({ "theme": "blue" }))
        .await
        .assert_redirect();
    let [themed] = audit_trail(&sam, "feature", "theme")
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    let [role] = audit_trail(&sam, "role", sales.id)
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    let [switched] = audit_trail(&sam, "feature", "mcp")
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    let [issued] = audit_trail(&sam, "user", ada.id)
        .await?
        .into_iter()
        .filter(|entry| entry.action == "mcp_tokens.issued")
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;

    for (locale, words) in [
        (
            "de",
            [
                "Benutzer verwalten",
                "Nur lesen",
                "Rollen",
                "Dienstkonten",
                "MCP-Zugang",
                "Blau",
                "Ja",
            ],
        ),
        (
            "en",
            [
                "Manage users",
                "Read only",
                "Roles",
                "Service accounts",
                "MCP access",
                "Blue",
                "Yes",
            ],
        ),
    ] {
        let reader = create!(User::factory().super_admin() { locale: StoredLocale::stored(locale) }).await?;
        with_second_factor(&reader).await?;
        app.get(route!(laravel_rust_audit::http::show::<User>, role.id)?)
            .acting_as(&reader)
            .await
            .assert_inertia()
            .equals("entry.changes.1.new", json!([words[0]]));
        app.get(route!(laravel_rust_audit::http::show::<User>, switched.id)?)
            .acting_as(&reader)
            .await
            .assert_inertia()
            .equals("entry.changes.0.new", words[1]);
        app.get(route!(laravel_rust_audit::http::show::<User>, issued.id)?)
            .acting_as(&reader)
            .await
            .assert_inertia()
            .equals("entry.changes.1.new", json!([words[2], words[3]]))
            .equals("entry.changes.2.new", words[6])
            .equals("entry.context_labels.mcp_access_id", words[4]);
        app.get(route!(laravel_rust_audit::http::show::<User>, themed.id)?)
            .acting_as(&reader)
            .await
            .assert_inertia()
            .equals("entry.changes.0.new", words[5]);
    }

    Ok(())
}
