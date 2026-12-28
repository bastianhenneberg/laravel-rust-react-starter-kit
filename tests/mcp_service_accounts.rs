#![cfg(feature = "mcp")]

use std::sync::atomic::Ordering;

use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_MCP, MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP, names};
use app::testing::{count_queries, mcp, mcp_call, mcp_token, mcp_tools};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{McpAction, Origin, Outcome};
use laravel_rust_permissions::{HasPermissions, Role};
use serde_json::Value;

/// The tools of the area, the last one only in a build with OAuth, whose clients it deletes.
const TOOLS: &[&str] = &[
    "service_accounts_list",
    "service_accounts_get",
    "service_accounts_create",
    "service_accounts_update",
    "service_accounts_delete",
    #[cfg(feature = "oauth")]
    "service_account_clients_delete",
];

async fn manager() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([USE_MCP, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS])
            .with_second_factor() { name: "Ada", locale: StoredLocale::stored("de") }
    )
    .await
}

fn refusal(result: &Value) -> (Value, Value) {
    (result["isError"].clone(), result["content"][0]["text"].clone())
}

fn errors(result: &Value) -> Value {
    result["structuredContent"]["errors"].clone()
}

async fn logged() -> laravel::Result<Vec<McpAction>> {
    McpAction::query().order_by(McpAction::id).get().await
}

#[laravel::test]
async fn only_service_account_managers_see_the_tools(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let reading = mcp_token(&ada, &[Area::ServiceAccounts], true).await?;

    assert_eq!(mcp_tools(&app, &token).await, TOOLS);
    assert_eq!(mcp_tools(&app, &reading).await, TOOLS[..2]);

    ada.revoke_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    assert_eq!(mcp_tools(&app, &token).await, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn accounts_are_set_up_changed_and_deleted_as_on_their_pages(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;

    let created = mcp_call(
        &app,
        &token,
        "service_accounts_create",
        json!({ "name": "Import", "description": "Liest die Warenwirtschaft", "roles": [sales.id], "permissions": ["administration.users"] }),
    )
    .await;
    assert_eq!(
        created["structuredContent"]["message"],
        json!("Dienstkonto angelegt. Lege jetzt ein Token an.")
    );
    let import = ServiceAccount::query()
        .filter(ServiceAccount::name.eq("Import"))
        .first()
        .await?
        .expect("the account was set up");
    assert!(import.is_active);
    assert_eq!(import.created_by, Some(ada.id));
    assert_eq!(names(&import.direct_permissions().await?), ["administration.users"]);
    assert_eq!(
        created["structuredContent"]["service_account"]["roles"],
        json!([{ "id": sales.id, "name": "Vertrieb" }])
    );

    let listed = mcp_call(&app, &token, "service_accounts_list", json!({ "search": "waren" })).await;
    assert_eq!(
        listed["structuredContent"]["service_accounts"][0]["name"],
        json!("Import")
    );
    let read = mcp_call(
        &app,
        &token,
        "service_accounts_get",
        json!({ "service_account": import.id }),
    )
    .await;
    assert_eq!(
        read["structuredContent"]["permissions"],
        json!(["administration.users"])
    );
    assert_eq!(read["structuredContent"]["tokens"], json!([]));

    // Left out, the roles and permissions stay; null empties them.
    let queries = count_queries();
    let saved = mcp_call(
        &app,
        &token,
        "service_accounts_update",
        json!({ "service_account": import.id, "name": "Import new", "is_active": false }),
    )
    .await;
    let updating = queries.load(Ordering::SeqCst);
    assert!(updating <= 21, "service_accounts_update: {updating} queries");
    assert_eq!(saved["structuredContent"]["message"], json!("Dienstkonto gespeichert."));
    let import = ServiceAccount::find_or_fail(import.id).await?;
    assert_eq!((import.name.as_str(), import.is_active), ("Import new", false));
    assert_eq!(import.description.as_deref(), Some("Liest die Warenwirtschaft"));
    assert_eq!(import.roles().await?.len(), 1);
    mcp_call(
        &app,
        &token,
        "service_accounts_update",
        json!({ "service_account": import.id, "name": "Import new", "roles": null }),
    )
    .await;
    assert!(import.roles().await?.is_empty());
    assert_eq!(names(&import.direct_permissions().await?), ["administration.users"]);

    let deleted = mcp_call(
        &app,
        &token,
        "service_accounts_delete",
        json!({ "service_account": import.id }),
    )
    .await;
    assert_eq!(deleted["structuredContent"]["message"], json!("Dienstkonto gelöscht."));
    app.assert_database_missing("service_accounts", json!({ "id": import.id }))
        .await;

    let log = logged().await?;
    assert_eq!(
        log.iter()
            .map(|action| (
                action.holder_type.as_str(),
                action.tool.as_str(),
                action.outcome,
                matches!(action.origin(), Origin::Token { .. })
            ))
            .collect::<Vec<_>>(),
        [
            ("user", "service_accounts_create", Outcome::Done, true),
            ("user", "service_accounts_update", Outcome::Done, true),
            ("user", "service_accounts_update", Outcome::Done, true),
            ("user", "service_accounts_delete", Outcome::Done, true),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn nobody_grants_beyond_their_own_and_only_a_super_admin_makes_one(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    create!(ServiceAccount::factory() { name: "Import" }).await?;

    assert_eq!(
        errors(&mcp_call(&app, &token, "service_accounts_create", json!({ "name": "Import" })).await),
        json!({ "name": ["Ein Dienstkonto mit diesem Namen gibt es schon."] })
    );
    assert_eq!(
        errors(
            &mcp_call(
                &app,
                &token,
                "service_accounts_create",
                json!({ "name": "New", "permissions": ["mcp.manage"] }),
            )
            .await
        ),
        json!({ "permissions": ["Du kannst nur vergeben, was du selbst hast."] })
    );
    assert_eq!(
        errors(
            &mcp_call(
                &app,
                &token,
                "service_accounts_create",
                json!({ "name": "New", "may_act_as_super_admin": true }),
            )
            .await
        ),
        json!({ "may_act_as_super_admin": ["Nur ein Super-Admin kann das ändern."] })
    );

    // A super admin's everyday token works as an administrator's would; the opt-in area makes the difference.
    let root = create!(User::factory().super_admin() { locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&root).await?;
    let everyday = mcp_token(&root, &[Area::ServiceAccounts], false).await?;
    let whole = mcp_token(&root, &[Area::ServiceAccounts, Area::SuperAdmin], false).await?;
    assert_eq!(
        errors(
            &mcp_call(
                &app,
                &everyday,
                "service_accounts_create",
                json!({ "name": "Wartung", "may_act_as_super_admin": true }),
            )
            .await
        ),
        json!({ "may_act_as_super_admin": ["Nur ein Super-Admin kann das ändern."] })
    );
    let made = mcp_call(
        &app,
        &whole,
        "service_accounts_create",
        json!({ "name": "Wartung", "may_act_as_super_admin": true }),
    )
    .await;
    assert_eq!(
        made["structuredContent"]["service_account"]["may_act_as_super_admin"],
        json!(true)
    );

    app.assert_database_count("service_accounts", 2).await;

    Ok(())
}

#[laravel::test]
async fn a_service_accounts_token_works_as_it_and_is_logged_as_it(app: Application) -> laravel::Result<()> {
    let mut import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    import.give_permission(&MANAGE_USERS).await?;
    import.give_permission(&MANAGE_ROLES).await?;
    let token = mcp_token(&import, &[Area::Users, Area::Roles], false).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;

    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"users_list".to_owned()));
    assert!(!tools.iter().any(|tool| tool.starts_with("profile_")));
    assert!(!tools.iter().any(|tool| tool.starts_with("service_accounts_")));

    let saved = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Robert", "is_active": true }),
    )
    .await;
    assert_eq!(saved["isError"], json!(false), "{saved}");
    assert_eq!(User::find_or_fail(bob.id).await?.name, "Robert");

    let log = logged().await?;
    assert_eq!(
        (
            log[0].holder_type.as_str(),
            log[0].holder_id,
            log[0].holder_name.as_str(),
            matches!(log[0].origin(), Origin::Token { .. })
        ),
        ("service_account", import.id, "Import", true)
    );

    // Switched off, its tokens stop at once.
    laravel::model::update!(import { is_active: false }).await?;
    mcp(&app, &token, "tools/list", json!({})).await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn an_account_neither_switches_itself_off_nor_deletes_itself(app: Application) -> laravel::Result<()> {
    let keeper = create!(ServiceAccount::factory() { name: "Verwalter" }).await?;
    keeper.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    let token = mcp_token(&keeper, &[Area::ServiceAccounts], false).await?;

    assert_eq!(
        errors(
            &mcp_call(
                &app,
                &token,
                "service_accounts_update",
                json!({ "service_account": keeper.id, "name": "Verwalter", "is_active": false }),
            )
            .await
        )
        .as_object()
        .map(|errors| errors.keys().cloned().collect::<Vec<_>>()),
        Some(vec!["is_active".to_owned()])
    );
    let refused = mcp_call(
        &app,
        &token,
        "service_accounts_delete",
        json!({ "service_account": keeper.id }),
    )
    .await;
    assert_eq!(
        errors(&refused)
            .as_object()
            .map(|errors| errors.keys().cloned().collect::<Vec<_>>()),
        Some(vec!["service_account".to_owned()])
    );

    let keeper = ServiceAccount::find_or_fail(keeper.id).await?;
    assert!(keeper.is_active);
    // An account it set up has no user behind it.
    mcp_call(&app, &token, "service_accounts_create", json!({ "name": "Kind" })).await;
    let child = ServiceAccount::query()
        .filter(ServiceAccount::name.eq("Kind"))
        .first()
        .await?
        .expect("the account was set up");
    assert_eq!(child.created_by, None);

    Ok(())
}

#[laravel::test]
async fn the_right_and_the_record_are_checked_before_the_input(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let stronger = create!(ServiceAccount::factory() { name: "Stark" }).await?;
    stronger.give_permission(&MANAGE_MCP).await?;
    let missing = stronger.id + 1000;
    let flagged = ServiceAccount::factory().acting_as_super_admin().create().await?;
    let invalid = |id: i64| json!({ "service_account": id, "name": "", "is_active": "ja", "roles": "alle", "page": 0 });

    // An account that isn't there, or that a super admin alone may know of, is not found before the changes to it
    // are checked.
    for tool in [
        "service_accounts_get",
        "service_accounts_update",
        "service_accounts_delete",
    ] {
        for id in [missing, flagged.id] {
            let refused = mcp_call(&app, &token, tool, invalid(id)).await;
            assert_eq!(
                refusal(&refused),
                (json!(true), json!("Nicht gefunden.")),
                "{tool} {id}"
            );
        }
    }
    // ...and one holding more than Ada is refused before them too.
    for tool in ["service_accounts_update", "service_accounts_delete"] {
        let refused = mcp_call(&app, &token, tool, invalid(stronger.id)).await;
        assert_eq!(refused["isError"], json!(true), "{tool}");
        assert_eq!(errors(&refused), json!(null), "{tool}: {refused}");
    }
    assert_eq!(ServiceAccount::find_or_fail(stronger.id).await?.name, "Stark");

    // Without the right, no tool even reads the input.
    ada.revoke_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    for tool in TOOLS {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": invalid(stronger.id) }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }
    assert_eq!(
        logged()
            .await?
            .iter()
            .map(|action| (action.tool.as_str(), action.outcome))
            .collect::<Vec<_>>(),
        [
            ("service_accounts_update", Outcome::Denied),
            ("service_accounts_update", Outcome::Denied),
            ("service_accounts_delete", Outcome::Denied),
            ("service_accounts_delete", Outcome::Denied),
            ("service_accounts_update", Outcome::Denied),
            ("service_accounts_delete", Outcome::Denied),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn no_system_role_through_a_service_account(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let everything = create!(Role {
        name: "Alles",
        is_system: true
    })
    .await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;

    let refused = mcp_call(
        &app,
        &token,
        "service_accounts_create",
        json!({ "name": "Alles", "roles": [everything.id] }),
    )
    .await;
    assert!(errors(&refused)["roles"].is_array(), "{refused}");
    app.assert_database_count("service_accounts", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_flagged_accounts_everyday_token_has_no_super_powers(app: Application) -> laravel::Result<()> {
    let wartung = create!(ServiceAccount::factory().acting_as_super_admin() { name: "Wartung" }).await?;
    wartung.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    let token = mcp_token(&wartung, &[Area::ServiceAccounts], false).await?;

    let refused = mcp_call(
        &app,
        &token,
        "service_accounts_create",
        json!({ "name": "Zweite Wartung", "may_act_as_super_admin": true }),
    )
    .await;
    assert!(errors(&refused)["may_act_as_super_admin"].is_array(), "{refused}");
    app.assert_database_count("service_accounts", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_super_admins_token_without_the_super_admin_area_lists_no_flagged_account(
    app: Application,
) -> laravel::Result<()> {
    let root = create!(User::factory().super_admin() { locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&root).await?;
    create!(ServiceAccount::factory().acting_as_super_admin() { name: "Wartung" }).await?;
    create!(ServiceAccount::factory() { name: "Import" }).await?;

    let everyday = mcp_token(&root, &[Area::ServiceAccounts], true).await?;
    let listed = mcp_call(&app, &everyday, "service_accounts_list", json!({}))
        .await
        .to_string();
    assert!(listed.contains("Import") && !listed.contains("Wartung"), "{listed}");

    let super_admin = mcp_token(&root, &[Area::ServiceAccounts, Area::SuperAdmin], true).await?;
    let listed = mcp_call(&app, &super_admin, "service_accounts_list", json!({}))
        .await
        .to_string();
    assert!(listed.contains("Wartung"), "{listed}");

    Ok(())
}

#[laravel::test]
async fn an_update_without_the_switch_leaves_the_account_on_or_off(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let import = ServiceAccount::factory().create().await?;
    let export = ServiceAccount::factory().inactive().create().await?;

    for (account, name) in [(&import, "Import new"), (&export, "Export new")] {
        let saved = mcp_call(
            &app,
            &token,
            "service_accounts_update",
            json!({ "service_account": account.id, "name": name }),
        )
        .await;
        assert_eq!(saved["structuredContent"]["message"], json!("Dienstkonto gespeichert."));
    }

    app.assert_database_has(
        "service_accounts",
        json!({ "id": import.id, "name": "Import new", "is_active": true }),
    )
    .await;
    app.assert_database_has(
        "service_accounts",
        json!({ "id": export.id, "name": "Export new", "is_active": false }),
    )
    .await;

    Ok(())
}

// Left out, a field stays as it is; sent as null, it is emptied, as an empty field in the form.
#[laravel::test]
async fn a_token_keeps_what_it_leaves_out_and_empties_what_it_sends_as_null(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let import =
        create!(ServiceAccount::factory() { name: "Import", description: "Liest die Warenwirtschaft" }).await?;

    mcp_call(
        &app,
        &token,
        "service_accounts_update",
        json!({ "service_account": import.id, "name": "Import new" }),
    )
    .await;
    let kept = ServiceAccount::find_or_fail(import.id).await?;
    assert_eq!(
        (kept.name.as_str(), kept.description.as_deref(), kept.is_active),
        ("Import new", Some("Liest die Warenwirtschaft"), true)
    );

    mcp_call(
        &app,
        &token,
        "service_accounts_update",
        json!({ "service_account": import.id, "name": "Import new", "description": null }),
    )
    .await;
    assert_eq!(ServiceAccount::find_or_fail(import.id).await?.description, None);

    Ok(())
}

// With the lists it read, a token changes only what it added or took away, as the form does: the role someone gave
// meanwhile stays, and so does the name it leaves out. Without them, what it sends replaces what the account holds.
#[laravel::test]
async fn a_token_that_sends_the_lists_it_read_leaves_what_changed_meanwhile(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let [billing, sales, support] = [
        create!(Role { name: "Billing" }).await?,
        create!(Role { name: "Sales" }).await?,
        create!(Role { name: "Support" }).await?,
    ];
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    // Read with Billing alone; Support and the permission came since.
    import
        .sync_access(&[billing.clone(), support.clone()], &[MANAGE_USERS])
        .await?;

    for (arguments, roles, permissions) in [
        (
            json!({
                "service_account": import.id,
                "roles": [sales.id], "roles_seen": [billing.id], "permissions": [], "permissions_seen": [],
            }),
            json!([{ "id": sales.id, "name": "Sales" }, { "id": support.id, "name": "Support" }]),
            json!([MANAGE_USERS.name()]),
        ),
        (
            json!({ "service_account": import.id, "roles": [billing.id], "permissions": [] }),
            json!([{ "id": billing.id, "name": "Billing" }]),
            json!([]),
        ),
    ] {
        let saved = mcp_call(&app, &token, "service_accounts_update", arguments).await;
        let account = &saved["structuredContent"]["service_account"];
        assert_eq!(
            (&account["name"], &account["roles"], &account["direct_permissions"]),
            (&json!("Import"), &roles, &permissions),
            "{saved}"
        );
    }

    Ok(())
}

// An agent knows only what the tool declares: without the two lists there, it would replace what someone else changed.
#[laravel::test]
async fn the_update_declares_the_lists_an_agent_read(app: Application) -> laravel::Result<()> {
    let token = mcp_token(&manager().await?, &[Area::ServiceAccounts], false).await?;

    let listed = mcp(&app, &token, "tools/list", json!({})).await.json();
    let tools = listed["result"]["tools"].as_array().unwrap();
    let schema = |name: &str| &tools.iter().find(|tool| tool["name"] == name).unwrap()["inputSchema"];

    let update = schema("service_accounts_update");
    assert_eq!(update["required"], json!(["service_account"]));
    for (seen, list) in [("roles_seen", "roles"), ("permissions_seen", "permissions")] {
        assert_eq!(update["properties"][seen], update["properties"][list], "{seen}");
        assert!(update["properties"][seen].is_object(), "{seen}");
        assert!(
            schema("service_accounts_create")["properties"][seen].is_null(),
            "{seen}"
        );
    }

    Ok(())
}

// A change through a token grants no more than one on the page: nothing beyond one's own, by a role or directly, and
// the account keeps what it had.
#[laravel::test]
async fn a_change_grants_nothing_beyond_ones_own(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let admins = create!(Role { name: "MCP-Verwaltung" }).await?;
    admins.sync_permissions(&[MANAGE_MCP]).await?;

    for (arguments, field) in [
        (
            json!({ "service_account": import.id, "name": "Import", "permissions": [MANAGE_MCP.name()] }),
            "permissions",
        ),
        (
            json!({ "service_account": import.id, "name": "Import", "roles": [admins.id] }),
            "roles",
        ),
    ] {
        assert_eq!(
            errors(&mcp_call(&app, &token, "service_accounts_update", arguments).await),
            json!({ field: ["Du kannst nur vergeben, was du selbst hast."] })
        );
    }
    assert!(import.roles().await?.is_empty());
    assert!(import.direct_permissions().await?.is_empty());

    Ok(())
}

// A role that grants the same permission comes and goes; the one given directly stays.
#[laravel::test]
async fn an_agent_changing_the_roles_leaves_direct_permissions(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::ServiceAccounts], false).await?;
    let sales = create!(Role { name: "Sales" }).await?;
    sales.sync_permissions(&[MANAGE_USERS]).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    import.give_permission(&MANAGE_USERS).await?;

    for (roles, held) in [
        (json!([sales.id]), 1),
        (json!([]), 0),
        (json!([sales.id]), 1),
        (json!(null), 0),
    ] {
        let changed = mcp_call(
            &app,
            &token,
            "service_accounts_update",
            json!({ "service_account": import.id, "name": "Import", "roles": roles }),
        )
        .await;
        assert_ne!(changed["isError"], json!(true), "{changed}");
        assert_eq!(import.roles().await?.len(), held);
        assert_eq!(names(&import.direct_permissions().await?), [MANAGE_USERS.name()]);
    }

    Ok(())
}
