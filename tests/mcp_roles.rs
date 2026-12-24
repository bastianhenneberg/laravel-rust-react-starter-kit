#![cfg(feature = "mcp")]

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, USE_MCP, names};
use app::testing::{app_transaction, count_queries, mcp, mcp_call, mcp_call_in, mcp_token, mcp_tools};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{McpAction, Outcome};
use laravel_rust_permissions::{HasPermissions, Role};

async fn manager(locale: &str) -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([USE_MCP, MANAGE_ROLES]) { name: "Ada", locale: StoredLocale::stored(locale) }
    )
    .await
}

fn outcomes(log: &[McpAction]) -> Vec<(&str, Outcome)> {
    log.iter()
        .map(|action| (action.tool.as_str(), action.outcome))
        .collect()
}

#[laravel::test]
async fn only_role_managers_see_the_role_tools(app: Application) -> laravel::Result<()> {
    let bob = create!(User::factory() { name: "Bob" }).await?;
    bob.give_permission(&USE_MCP).await?;
    bob.give_permission(&MANAGE_ROLES).await?;
    let token = mcp_token(&bob, &[Area::Profile, Area::Roles], false).await?;
    let sales = create!(Role { name: "Sales" }).await?;
    bob.revoke_permission(&MANAGE_ROLES).await?;

    assert!(
        !mcp_tools(&app, &token)
            .await
            .iter()
            .any(|tool| tool.starts_with("roles_"))
    );
    mcp(
        &app,
        &token,
        "tools/call",
        json!({ "name": "roles_delete", "arguments": { "role": sales.id } }),
    )
    .await
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: roles_delete" } }));

    bob.give_permission(&MANAGE_ROLES).await?;
    let tools = mcp_tools(&app, &token).await;
    assert_eq!(
        tools
            .iter()
            .skip_while(|tool| *tool != "roles_list")
            .collect::<Vec<_>>(),
        [
            "roles_list",
            "roles_get",
            "permissions_list",
            "roles_create",
            "roles_update",
            "roles_delete"
        ]
    );
    let reading = mcp_token(&bob, &[Area::Roles], true).await?;
    assert_eq!(
        mcp_tools(&app, &reading).await,
        ["roles_list", "roles_get", "permissions_list"]
    );

    app.assert_model_exists(&sales).await;

    Ok(())
}

#[laravel::test]
async fn roles_and_permissions_read_as_on_the_role_pages(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Roles], true).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    sales.grant(&MANAGE_USERS).await?;
    let administrator = Role::query().filter(Role::is_system.eq(true)).first().await?;

    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    let queries = count_queries();
    let roles = mcp_call(&app, &token, "roles_list", json!({})).await;
    let listing = queries.swap(0, Ordering::SeqCst);
    assert_eq!(
        roles["structuredContent"]["roles"]
            .as_array()
            .map(|roles| roles.iter().map(|role| role["name"].clone()).collect::<Vec<_>>()),
        Some(
            [
                administrator.iter().map(|role| json!(role.name)).collect::<Vec<_>>(),
                vec![json!("Vertrieb")]
            ]
            .concat()
        )
    );

    let role = mcp_call(&app, &token, "roles_get", json!({ "role": sales.id })).await;
    let reading = queries.swap(0, Ordering::SeqCst);
    assert_eq!(
        role["structuredContent"],
        json!({ "id": sales.id, "name": "Vertrieb", "is_system": false, "permissions": ["administration.users"] })
    );

    let catalog = mcp_call(&app, &token, "permissions_list", json!({})).await;
    assert_eq!(
        catalog.pointer("/structuredContent/groups/0"),
        Some(&json!({
            "label": "Administration",
            "permissions": [
                { "name": "administration.users", "label": "Benutzer verwalten" },
                { "name": "administration.roles", "label": "Rollen verwalten" },
                { "name": "administration.service_accounts", "label": "Dienstkonten verwalten" },
            ],
        }))
    );

    // More roles, each granting something else and held by someone, read at the same cost, and so does a role that
    // grants more.
    for (name, permission) in [("Lager", MANAGE_ROLES), ("Einkauf", MANAGE_USERS)] {
        let role = create!(Role { name }).await?;
        role.grant(&permission).await?;
        User::factory().create().await?.assign_role(&role).await?;
    }
    sales.grant(&MANAGE_ROLES).await?;
    queries.swap(0, Ordering::SeqCst);
    mcp_call(&app, &token, "roles_list", json!({})).await;
    assert_eq!(queries.swap(0, Ordering::SeqCst), listing);
    mcp_call(&app, &token, "roles_get", json!({ "role": sales.id })).await;
    assert_eq!(queries.swap(0, Ordering::SeqCst), reading);

    let missing = mcp_call(&app, &token, "roles_get", json!({ "role": sales.id + 1000 })).await;
    assert_eq!(
        (missing["isError"].clone(), missing["content"][0]["text"].clone()),
        (json!(true), json!("Nicht gefunden."))
    );
    // MCP's switch, token, user, the other switches and the permissions, then the tool's own; the token's last use is
    // noted at most once a minute.
    assert!(listing <= 6, "roles_list: {listing} queries");
    assert!(reading <= 7, "roles_get: {reading} queries");

    Ok(())
}

#[laravel::test]
async fn a_role_is_created_changed_and_deleted(app: Application) -> laravel::Result<()> {
    let ada = manager("en").await?;
    let token = mcp_token(&ada, &[Area::Roles], false).await?;

    // Nothing beyond what Ada holds herself, in her language.
    let refused = mcp_call(
        &app,
        &token,
        "roles_create",
        json!({ "name": "Support", "permissions": ["administration.users"] }),
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({ "permissions": ["You can only grant what you hold yourself."] })
    );
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;

    let created = mcp_call(
        &app,
        &token,
        "roles_create",
        json!({ "name": "Support", "permissions": ["administration.users"] }),
    )
    .await;
    assert_eq!(created["structuredContent"]["message"], "Role created.");
    let support = Role::query().filter(Role::name.eq("Support")).first_or_fail().await?;
    assert_eq!(names(&support.permissions().await?), ["administration.users"]);

    let queries = count_queries();
    let saved = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": support.id, "name": "Service", "permissions": [] }),
    )
    .await;
    let writing = queries.load(Ordering::SeqCst);
    assert_eq!(
        saved["structuredContent"],
        json!({
            "message": "Role saved.",
            "role": { "id": support.id, "name": "Service", "is_system": false, "permissions": [] },
        })
    );
    let service = Role::find_or_fail(support.id).await?;
    assert_eq!(
        (service.name.as_str(), service.permissions().await?),
        ("Service", Vec::new())
    );

    let deleted = mcp_call(&app, &token, "roles_delete", json!({ "role": support.id })).await;
    assert_eq!(deleted["structuredContent"]["message"], "Role deleted.");
    app.assert_model_missing(&support).await;

    assert_eq!(
        outcomes(&McpAction::query().order_by(McpAction::id).get().await?),
        [
            ("roles_create", Outcome::Invalid),
            ("roles_create", Outcome::Done),
            ("roles_update", Outcome::Done),
            ("roles_delete", Outcome::Done)
        ]
    );
    // One more than before the rule on granting: the role's permissions, so that only what the change adds counts; one
    // for whether a person holds the role, asked under the lock the package takes on the role's row anyway; and one
    // for comparing the new name with the others for look-alikes (homoglyphs) under an advisory lock, so two roles
    // can't take look-alike names at the same moment; and MCP's switch and the other switches, read from the database
    // as in production; and whether the manager's second factor is on, and the audit log's entry, written in the same
    // transaction.
    assert!(writing <= 22, "roles_update: {writing} queries");

    Ok(())
}

#[laravel::test]
async fn changes_are_refused_as_on_the_role_pages(app: Application) -> laravel::Result<()> {
    for (locale, taken, undeclared, required, unreadable) in [
        (
            "de",
            "Eine andere Rolle hat diesen Namen schon.",
            "Das gewählte Recht gibt es nicht.",
            "Das Feld Rolle ist erforderlich.",
            "Der Wert passt nicht zum Schema des Werkzeugs.",
        ),
        (
            "en",
            "Another role already has this name.",
            "The selected permission does not exist.",
            "The role field is required.",
            "The value doesn't fit the tool's schema.",
        ),
    ] {
        let ada = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        ada.give_permission(&USE_MCP).await?;
        ada.give_permission(&MANAGE_ROLES).await?;
        let token = mcp_token(&ada, &[Area::Roles], false).await?;
        let sales = create!(Role {
            name: format!("Sales {locale}")
        })
        .await?;
        let support = create!(Role {
            name: format!("Support {locale}")
        })
        .await?;

        let refused = mcp_call(
            &app,
            &token,
            "roles_create",
            json!({ "name": sales.name, "permissions": [] }),
        )
        .await;
        assert_eq!(refused["isError"], true);
        assert_eq!(refused.pointer("/structuredContent/errors/name/0"), Some(&json!(taken)));
        let refused = mcp_call(
            &app,
            &token,
            "roles_update",
            json!({ "role": support.id, "name": sales.name }),
        )
        .await;
        assert_eq!(refused.pointer("/structuredContent/errors/name/0"), Some(&json!(taken)));
        let refused = mcp_call(
            &app,
            &token,
            "roles_create",
            json!({ "name": "New", "permissions": ["reports.export"] }),
        )
        .await;
        assert_eq!(
            refused.pointer("/structuredContent/errors/permissions/0"),
            Some(&json!(undeclared))
        );
        let refused = mcp_call(&app, &token, "roles_get", json!({ "role": "Sales" })).await;
        assert_eq!(
            refused.pointer("/structuredContent/errors/role/0"),
            Some(&json!(unreadable))
        );
        let refused = mcp_call(&app, &token, "roles_delete", json!({})).await;
        assert_eq!(
            refused.pointer("/structuredContent/errors/role/0"),
            Some(&json!(required))
        );

        assert_eq!(Role::find_or_fail(support.id).await?.name, support.name);
    }
    assert_eq!(Role::query().filter(Role::name.eq("New")).count().await?, 0);
    assert_eq!(
        McpAction::query()
            .filter(McpAction::outcome.eq(Outcome::Invalid))
            .count()
            .await?,
        8
    );

    Ok(())
}

// A service account holds roles too, and keeps what it works with as a person would.
#[laravel::test]
async fn the_system_role_and_kept_permissions_stay(app: Application) -> laravel::Result<()> {
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let managers = create!(Role { name: "Rollen-Team" }).await?;
    managers.sync_permissions(&[USE_MCP, MANAGE_ROLES]).await?;
    import.assign_role(&managers).await?;
    let token = mcp_token(&import, &[Area::Roles], false).await?;
    let administrator = create!(Role {
        name: "System",
        is_system: true
    })
    .await?;

    let refused = mcp_call_in(
        &app,
        &token,
        "de",
        "roles_update",
        json!({ "role": administrator.id, "name": "New" }),
    )
    .await;
    assert_eq!(
        refused.pointer("/structuredContent/errors/role/0"),
        Some(&json!("Eine Systemrolle lässt sich nicht ändern oder löschen."))
    );
    let refused = mcp_call(&app, &token, "roles_delete", json!({ "role": administrator.id })).await;
    assert_eq!(refused["isError"], true);

    let refused = mcp_call_in(
        &app,
        &token,
        "de",
        "roles_update",
        json!({ "role": managers.id, "name": "Umbenannt", "permissions": ["mcp.use"] }),
    )
    .await;
    assert_eq!(
        refused.pointer("/structuredContent/errors/permissions/0"),
        Some(&json!("Dieses Recht kannst du dir nicht selbst entziehen."))
    );
    let refused = mcp_call(&app, &token, "roles_delete", json!({ "role": managers.id })).await;
    assert_eq!(refused["isError"], true);

    app.assert_model_exists(&administrator).await;
    let managers = Role::find_or_fail(managers.id).await?;
    assert_eq!(managers.name, "Rollen-Team");
    assert!(import.has_permission(&MANAGE_ROLES).await?);
    assert_eq!(
        outcomes(&McpAction::query().order_by(McpAction::id).get().await?),
        [
            ("roles_update", Outcome::Invalid),
            ("roles_delete", Outcome::Invalid),
            ("roles_update", Outcome::Invalid),
            ("roles_delete", Outcome::Invalid),
        ]
    );

    Ok(())
}

// Input that can't be read is refused before anyone holding the role is asked for, so the answer tells nothing of them.
#[laravel::test]
async fn a_token_learns_nothing_of_a_roles_holders_from_unreadable_input(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    let token = mcp_token(&ada, &[Area::Roles], false).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    bob.assign_role(&sales).await?;

    let unreadable = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": sales.id, "name": "Vertrieb", "permissions": null }),
    )
    .await;
    let errors = &unreadable["structuredContent"]["errors"];
    assert!(
        errors["permissions"].is_array() && errors.get("role").is_none(),
        "{unreadable}"
    );

    Ok(())
}

// What a role grants is the access of the people holding it, and its name is what an
// administrator goes by when giving it, so a token changes a role nobody holds, never one a person holds.
#[laravel::test]
async fn a_token_changes_no_role_people_hold(app: Application) -> laravel::Result<()> {
    let mut ada = manager("de").await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    let token = mcp_token(&ada, &[Area::Roles], false).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    sales.sync_permissions(&[USE_MCP]).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    bob.assign_role(&sales).await?;

    for (locale, message) in [
        (
            "de",
            "Diese Rolle haben Personen. Ändern oder löschen lässt sie sich nur im Browser.",
        ),
        ("en", "People hold this role. It changes or goes only in the browser."),
    ] {
        update!(ada {
            locale: StoredLocale::stored(locale)
        })
        .await?;
        for (name, permissions) in [
            ("Vertrieb", json!(["mcp.use", "administration.users"])),
            ("Vertrieb", json!([])),
            ("Nur Lesen", json!(["mcp.use"])),
        ] {
            let refused = mcp_call(
                &app,
                &token,
                "roles_update",
                json!({ "role": sales.id, "name": name, "permissions": permissions }),
            )
            .await;
            assert_eq!(
                refused["structuredContent"]["errors"],
                json!({ "role": [message] }),
                "{name} {permissions}"
            );
        }
        let refused = mcp_call(&app, &token, "roles_delete", json!({ "role": sales.id })).await;
        assert_eq!(refused["structuredContent"]["errors"], json!({ "role": [message] }));
    }
    let kept = Role::find_or_fail(sales.id).await?;
    assert_eq!(kept.name, "Vertrieb");
    assert_eq!(names(&kept.permissions().await?), ["mcp.use"]);
    assert!(bob.has_permission(&USE_MCP).await?);

    // ...and once nobody holds it any more, the token changes it as before.
    bob.remove_role(&sales).await?;
    let saved = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": sales.id, "name": "Verkauf", "permissions": ["administration.users"] }),
    )
    .await;
    assert_eq!(saved["isError"], json!(false), "{saved}");
    assert_eq!(
        names(&Role::find_or_fail(sales.id).await?.permissions().await?),
        ["administration.users"]
    );
    // Left out, the permissions stay; null is no list and changes nothing; [] takes them all.
    let renamed = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": sales.id, "name": "Außendienst" }),
    )
    .await;
    assert_eq!(renamed["isError"], json!(false), "{renamed}");
    let renamed = Role::find_or_fail(sales.id).await?;
    assert_eq!(renamed.name, "Außendienst");
    assert_eq!(names(&renamed.permissions().await?), ["administration.users"]);
    let refused = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": sales.id, "name": "Leer", "permissions": null }),
    )
    .await;
    assert_eq!(refused["isError"], json!(true), "{refused}");
    assert_eq!(Role::find_or_fail(sales.id).await?.name, "Außendienst");
    let emptied = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": sales.id, "name": "Außendienst", "permissions": [] }),
    )
    .await;
    assert_eq!(emptied["isError"], json!(false), "{emptied}");
    assert_eq!(
        names(&Role::find_or_fail(sales.id).await?.permissions().await?),
        Vec::<&str>::new()
    );
    let deleted = mcp_call(&app, &token, "roles_delete", json!({ "role": sales.id })).await;
    assert_eq!(deleted["isError"], json!(false), "{deleted}");
    app.assert_model_missing(&sales).await;

    Ok(())
}

#[laravel::test]
async fn the_right_and_the_record_are_checked_before_the_input(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Roles], false).await?;
    let missing = Role::query().count().await? + 1000;
    let invalid = json!({ "role": missing, "name": "", "permissions": ["reports.export"] });

    // A role that isn't there is not found before its new name is checked, so errors tell nothing about it.
    for tool in ["roles_get", "roles_update", "roles_delete"] {
        let refused = mcp_call(&app, &token, tool, invalid.clone()).await;
        assert_eq!(
            (refused["isError"].clone(), refused["content"][0]["text"].clone()),
            (json!(true), json!("Nicht gefunden.")),
            "{tool}"
        );
    }

    // Without the right, no tool even reads the input.
    ada.revoke_permission(&MANAGE_ROLES).await?;
    for tool in [
        "roles_list",
        "roles_get",
        "permissions_list",
        "roles_create",
        "roles_update",
        "roles_delete",
    ] {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": invalid }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }
    assert_eq!(
        outcomes(&McpAction::query().order_by(McpAction::id).get().await?),
        [("roles_update", Outcome::Denied), ("roles_delete", Outcome::Denied)]
    );

    Ok(())
}

// A role given to someone while a token changes it: both would pass the check, one after the other, and the person
// would end up holding what the token put in. The test application sends requests one after the other over one
// connection, so the test holds the mechanism: the role's row is locked before anyone holding it is looked for, in
// the transaction that then writes the role. Giving the role checks that row for its foreign key, so it waits.
#[laravel::test]
async fn a_token_locks_the_role_before_looking_for_its_holders(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Roles], false).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let statements = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&statements);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.sql.to_lowercase());
    });

    for (tool, arguments, write) in [
        (
            "roles_update",
            json!({ "role": sales.id, "name": "Verkauf", "permissions": [] }),
            r#"update "roles""#,
        ),
        ("roles_delete", json!({ "role": sales.id }), r#"delete from "roles""#),
    ] {
        let done = mcp_call(&app, &token, tool, arguments).await;
        assert_eq!(done["isError"], json!(false), "{done}");

        let statements = std::mem::take(&mut *statements.lock().unwrap_or_else(PoisonError::into_inner));
        let position = |found: &dyn Fn(&str) -> bool| statements.iter().position(|statement| found(statement));
        let transaction = app_transaction(&statements);
        let lock = position(&|statement| {
            statement.starts_with("select ")
                && statement.contains(r#" from "roles" where "#)
                && statement.ends_with("for update")
        });
        let holders = position(&|statement| statement.contains(r#"from "user_roles" where "role_id" = $1"#));
        let written = position(&|statement| statement.starts_with(write));
        match (transaction, lock, holders, written) {
            (Some((begin, commit)), Some(lock), Some(holders), Some(written)) => {
                assert!(
                    begin < lock && lock < holders && holders < written,
                    "{tool}: {statements:#?}"
                );
                assert!(!statements[begin..written].contains(&commit), "{tool}: {statements:#?}");
            }
            _ => panic!("{tool}: no lock before looking for holders: {statements:#?}"),
        }
    }

    Ok(())
}
