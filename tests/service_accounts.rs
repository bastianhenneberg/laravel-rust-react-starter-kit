#![cfg(feature = "mcp")]

mod common;

use std::sync::atomic::Ordering;

use app::http::handlers::{service_accounts, users};
use app::mcp::Area;
use app::models::{SERVICE_ACCOUNT, ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP, names};
use app::testing::{SESSION_READ, count_queries, flashed, mcp, mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{HasApiTokens, USER};
use laravel_rust_mcp_access::oversight::{actions, tokens};
use laravel_rust_mcp_access::{Holder, McpAction, Origin};
use laravel_rust_permissions::{HasPermissions, Role};
use serde_json::Value;

const PASSWORD: &str = "mein-langes-passwort";

async fn administrator() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS])
            .with_second_factor() { name: "Olga", locale: StoredLocale::stored("de"), password: PASSWORD }
    )
    .await
}

async fn tried(app: &Application, me: &User, fields: Vec<(&str, &str)>) -> laravel::Result<TestResponse> {
    Ok(app
        .post(route!(service_accounts::store)?)
        .with_cookies_from(&common::with_sudo(app, me, PASSWORD).await)
        .acting_as(me)
        .from(&route!(service_accounts::create)?)
        .form(fields)
        .follow_redirects()
        .await)
}

fn from_browser(action: &McpAction) -> bool {
    matches!(action.origin(), Origin::Browser { .. })
}

async fn logged() -> laravel::Result<Vec<McpAction>> {
    McpAction::query().order_by(McpAction::id).get().await
}

#[laravel::test]
async fn guests_and_users_without_the_right_stay_out(app: Application) -> laravel::Result<()> {
    let account = ServiceAccount::factory().create().await?;
    let pages = [
        route!(service_accounts::index)?,
        route!(service_accounts::create)?,
        route!(service_accounts::edit, &account)?,
    ];

    for page in &pages {
        app.get(page).await.assert_redirect_to("/login");
    }
    app.post(route!(service_accounts::store)?)
        .form([("name", "Import")])
        .await
        .assert_redirect_to("/login");

    let bob = create!(User::factory() { password: PASSWORD }).await?;
    bob.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&bob).await?;
    for page in &pages {
        app.get(page).acting_as(&bob).await.assert_not_found();
    }
    app.post(route!(service_accounts::store)?)
        .acting_as(&bob)
        .form([("name", "Import")])
        .await
        .assert_not_found();
    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&bob)
        .form([("name", "Anders")])
        .await
        .assert_not_found();
    app.delete(route!(service_accounts::destroy, &account)?)
        .acting_as(&bob)
        .await
        .assert_not_found();
    app.post(route!(service_accounts::mcp_tokens::store, &account)?)
        .acting_as(&bob)
        .form([
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("areas[]", "users"),
            ("current_password", PASSWORD),
        ])
        .await
        .assert_not_found();

    app.assert_database_count("service_accounts", 1).await;
    app.assert_database_has("service_accounts", json!({ "id": account.id, "name": account.name }))
        .await;
    app.assert_database_count("api_tokens", 0).await;

    Ok(())
}

#[laravel::test]
async fn the_list_is_filtered_and_asks_the_same_however_many(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let importers = create!(Role { name: "Importer" }).await?;
    let import =
        create!(ServiceAccount::factory() { name: "Import", description: "Liest die Warenwirtschaft" }).await?;
    import.assign_role(&importers).await?;
    import.give_permission(&MANAGE_USERS).await?;
    mcp_token(&import, &[Area::Users], false).await?;
    create!(ServiceAccount::factory().inactive() { name: "Monitor" }).await?;

    let list = route!(service_accounts::index)?;
    app.get(&list)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("service-accounts/Index")
        .has_count("accounts", 2)
        .equals("accounts.0.name", "Import")
        .equals("accounts.0.description", "Liest die Warenwirtschaft")
        .equals("accounts.0.roles", json!(["Importer"]))
        .equals("accounts.0.tokens", 1)
        .equals("accounts.1.name", "Monitor")
        .equals("accounts.1.is_active", false)
        .equals("accounts.1.tokens", 0);

    for (query, name) in [
        ("search=waren", "Import"),
        ("status=inactive", "Monitor"),
        ("sort=name&direction=desc", "Monitor"),
    ] {
        app.get(format!("{list}?{query}"))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .equals("accounts.0.name", name);
    }

    let queries = count_queries();
    app.get(&list).acting_as(&olga).await.assert_ok();
    let two = queries.swap(0, Ordering::SeqCst);
    // Each with a role of its own besides the importers', or none, and tokens of their own.
    for index in 0..5 {
        let account = ServiceAccount::factory().create().await?;
        if index % 2 == 0 {
            account.assign_role(&importers).await?;
            account
                .assign_role(
                    &create!(Role {
                        name: format!("Abgleich {index}")
                    })
                    .await?,
                )
                .await?;
        }
        account.give_permission(&MANAGE_USERS).await?;
        for _ in 0..=index % 2 {
            mcp_token(&account, &[Area::Users], false).await?;
        }
    }
    queries.store(0, Ordering::SeqCst);
    app.get(&list).acting_as(&olga).await.assert_ok();
    assert_eq!(two, queries.load(Ordering::SeqCst));
    // The switches with one query, as in production, and one for whether the manager's second factor is on.
    assert!(two <= 8 + SESSION_READ, "{two} queries for the list");

    let account = ServiceAccount::factory().create().await?;
    queries.store(0, Ordering::SeqCst);
    app.get(route!(service_accounts::edit, &account)?)
        .acting_as(&olga)
        .await
        .assert_ok();
    let form = queries.load(Ordering::SeqCst);
    // The switches with one query, as in production, one for whether confirming one's password takes a code, one
    // for whether the manager's second factor is on, and one for the account's clients.
    assert!(form <= 12 + SESSION_READ, "{form} queries for the form");

    Ok(())
}

// The notice sends its maker on to a token only where the account's page offers one.
#[laravel::test]
async fn the_notice_names_a_token_only_when_the_account_can_get_one(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&USE_MCP).await?;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;

    for (name, permission, notice) in [
        ("Ohne Bereich", None, "Service account created."),
        (
            "Agent",
            Some("administration.users"),
            "Service account created. Now create a token.",
        ),
    ] {
        let mut form = vec![("name", name), ("is_active", "1")];
        form.extend(permission.map(|permission| ("permissions[]", permission)));
        let created = app
            .post(route!(service_accounts::store)?)
            .with_cookies_from(&sudo)
            .acting_as(&olga)
            .form(form)
            .await;

        assert_eq!(
            flashed(&created, "toast"),
            Some(json!({ "type": "success", "message": notice })),
            "{name}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_account_is_set_up_with_what_its_maker_holds_and_logged(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let users_before = User::query().count().await?;

    let created = app
        .post(route!(service_accounts::store)?)
        .with_cookies_from(&common::with_sudo(&app, &olga, PASSWORD).await)
        .acting_as(&olga)
        .from(&route!(service_accounts::create)?)
        .form([
            ("name", "Import"),
            ("description", "Liest die Warenwirtschaft"),
            ("is_active", "1"),
            ("permissions[]", "administration.users"),
        ])
        .await;
    let import = ServiceAccount::query()
        .filter(ServiceAccount::name.eq("Import"))
        .first()
        .await?
        .expect("the account was set up");
    created.assert_redirect_to(route!(service_accounts::edit, &import)?);
    assert_eq!(
        flashed(&created, "toast"),
        Some(json!({ "type": "success", "message": "Service account created." })),
        "who may not use MCP makes no token"
    );
    assert!(import.is_active);
    assert_eq!(import.created_by, Some(olga.id));
    assert_eq!(names(&import.direct_permissions().await?), ["administration.users"]);
    app.assert_database_has(
        "service_account_permissions",
        json!({ "service_account_id": import.id, "permission": "administration.users" }),
    )
    .await;
    // Its permissions are its own, not a user's.
    app.assert_database_count("user_permissions", 2).await;
    assert_eq!(User::query().count().await?, users_before);

    let log = logged().await?;
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].holder_type.as_str(), log[0].holder_id, log[0].tool.as_str()),
        ("service_account", import.id, "service_accounts_create")
    );
    assert_eq!(
        log[0].origin(),
        Origin::Browser {
            by: Holder::new(USER, olga.id),
            name: "Olga".to_owned()
        }
    );

    Ok(())
}

#[laravel::test]
async fn wrong_input_sets_nothing_up_and_is_explained(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    create!(ServiceAccount::factory() { name: "Import" }).await?;

    tried(&app, &olga, vec![("name", "")])
        .await?
        .assert_inertia()
        .component("service-accounts/Form")
        .has("errors.name")
        .missing_flash("toast");
    tried(&app, &olga, vec![("name", "Import")])
        .await?
        .assert_inertia()
        .equals("errors.name", "Ein Dienstkonto mit diesem Namen gibt es schon.");
    // Only what Olga holds herself, and only a super admin lets an account act as one.
    tried(&app, &olga, vec![("name", "New"), ("permissions[]", "mcp.manage")])
        .await?
        .assert_inertia()
        .equals("errors.permissions", "Du kannst nur vergeben, was du selbst hast.");
    tried(&app, &olga, vec![("name", "New"), ("may_act_as_super_admin", "1")])
        .await?
        .assert_inertia()
        .equals("errors.may_act_as_super_admin", "Nur ein Super-Admin kann das ändern.");

    app.assert_database_count("service_accounts", 1).await;
    assert!(logged().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_super_admin_alone_lets_an_account_act_as_one(app: Application) -> laravel::Result<()> {
    let root =
        create!(User::factory().super_admin() { locale: StoredLocale::stored("de"), password: PASSWORD }).await?;
    app::testing::with_second_factor(&root).await?;
    let olga = administrator().await?;
    let account = ServiceAccount::factory().create().await?;

    app.put(route!(service_accounts::update, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &root, PASSWORD).await)
        .acting_as(&root)
        .form([("name", "Wartung"), ("is_active", "1"), ("may_act_as_super_admin", "1")])
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    let account = ServiceAccount::find_or_fail(account.id).await?;
    assert!(account.may_act_as_super_admin);

    // Now it is out of Olga's reach and sight, as a super admin is.
    app.get(route!(service_accounts::edit, &account)?)
        .acting_as(&olga)
        .await
        .assert_not_found();
    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&olga)
        .form([("name", "Taken over"), ("is_active", "1")])
        .await
        .assert_not_found();

    // ...until a super admin unticks the box. The log then tells her who changed it, yet not by the name of a super
    // admin, in the browser as through MCP.
    app.put(route!(service_accounts::update, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &root, PASSWORD).await)
        .acting_as(&root)
        .json(json!({ "name": "Wartung", "may_act_as_super_admin": false }))
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    olga.give_permission(&MANAGE_MCP).await?;
    olga.give_permission(&USE_MCP).await?;
    let log = format!("{}?holder=service_account:{}", route!(actions::index)?, account.id);
    app.get(&log)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("actions.0.by", "Super-Admin")
        .satisfies("actions.0.arguments", |arguments: Value| arguments.get("by").is_none());
    app.get(&log)
        .acting_as(&root)
        .await
        .assert_inertia()
        .equals("actions.0.by", root.name.as_str());
    let token = mcp_token(&olga, &[Area::Mcp], true).await?;
    let listed = mcp_call(
        &app,
        &token,
        "mcp_actions_list",
        json!({ "holder": format!("service_account:{}", account.id) }),
    )
    .await;
    assert_eq!(
        listed["structuredContent"]["actions"][0]["by"], "Super-Admin",
        "{listed}"
    );
    assert!(
        listed["structuredContent"]["actions"][0]["arguments"]
            .get("by")
            .is_none()
    );
    let account = ServiceAccount::find_or_fail(account.id).await?;
    assert!(!account.may_act_as_super_admin);
    assert_eq!(account.name, "Wartung");

    Ok(())
}

#[laravel::test]
async fn an_account_acting_as_a_super_admin_is_out_of_others_sight(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory().super_admin() { name: "Wurzel", locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&root).await?;
    let olga = administrator().await?;
    olga.give_permission(&MANAGE_MCP).await?;
    olga.give_permission(&USE_MCP).await?;
    let wartung = create!(ServiceAccount::factory().acting_as_super_admin() { name: "Wartung" }).await?;
    create!(ServiceAccount::factory() { name: "Import" }).await?;

    // Wartung works on someone through its token, as only a super admin may see.
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let token = mcp_token(&wartung, &[Area::Users, Area::SuperAdmin], false).await?;
    let done = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Wurzel Geheim", "is_active": true }),
    )
    .await;
    assert_eq!(done["isError"], json!(false), "{done}");
    let token_id = wartung.tokens().await?[0].id;

    // Olga learns of it nowhere: not in the list, the log, the token overview or their filters, not by name, not by
    // what it did.
    app.get(route!(service_accounts::index)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("accounts", 1)
        .equals("accounts.0.name", "Import");
    let log = route!(actions::index)?;
    let tokens = route!(tokens::index)?;
    let holder = format!("service_account:{}", wartung.id);
    app.get(&log)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("pages.total", 0);
    for url in [
        log.clone(),
        format!("{log}?holder={holder}"),
        format!("{log}?token={token_id}"),
        tokens.clone(),
        format!("{tokens}?holder={holder}"),
    ] {
        let text = app.get(&url).acting_as(&olga).await.text();
        assert!(!text.contains("Wartung"), "{url} names the account");
        assert!(!text.contains("Wurzel Geheim"), "{url} tells what it did");
    }
    // ...nor through MCP.
    let mine = mcp_token(&olga, &[Area::ServiceAccounts, Area::Mcp], true).await?;
    for (tool, arguments) in [
        ("service_accounts_list", json!({})),
        ("mcp_tokens_list", json!({})),
        ("mcp_tokens_list", json!({ "holder": holder })),
        ("mcp_actions_list", json!({})),
        ("mcp_actions_list", json!({ "holder": holder })),
        ("mcp_actions_list", json!({ "token": token_id })),
    ] {
        let listed = mcp_call(&app, &mine, tool, arguments.clone()).await.to_string();
        assert!(
            !listed.contains("Wartung") && !listed.contains("Wurzel Geheim"),
            "{tool} {arguments}: {listed}"
        );
    }
    let got = mcp_call(
        &app,
        &mine,
        "service_accounts_get",
        json!({ "service_account": wartung.id }),
    )
    .await;
    assert_eq!(got["content"][0]["text"], "Nicht gefunden.", "{got}");

    // The super admin sees it all.
    app.get(route!(service_accounts::index)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .has_count("accounts", 2);
    assert!(app.get(&log).acting_as(&root).await.text().contains("Wurzel Geheim"));

    Ok(())
}

#[laravel::test]
async fn every_way_to_an_account_acting_as_a_super_admin_is_not_found(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&MANAGE_MCP).await?;
    olga.give_permission(&USE_MCP).await?;
    let wartung = create!(ServiceAccount::factory().acting_as_super_admin() { name: "Wartung" }).await?;
    mcp_token(&wartung, &[Area::Users], false).await?;
    let token_id = wartung.tokens().await?[0].id;

    // Not found rather than refused, as for an account that isn't there.
    app.get(route!(service_accounts::edit, &wartung)?)
        .acting_as(&olga)
        .await
        .assert_not_found();
    app.delete(route!(service_accounts::destroy, &wartung)?)
        .acting_as(&olga)
        .await
        .assert_not_found();
    // ...even with input that would be refused, whose errors would tell it from a missing account.
    let backdoor = [
        ("name", "Hintertür"),
        ("expires_in_days", "365"),
        ("access", "read_write"),
        ("areas[]", "users"),
        ("current_password", PASSWORD),
    ];
    for form in [&backdoor[..], &[("name", "")]] {
        app.post(route!(service_accounts::mcp_tokens::store, &wartung)?)
            .acting_as(&olga)
            .form(form.to_vec())
            .await
            .assert_not_found();
    }
    for revoke in [
        route!(tokens::revoke_all, SERVICE_ACCOUNT, wartung.id)?,
        route!(tokens::destroy, token_id)?,
        format!("{}/{token_id}", route!(service_accounts::mcp_tokens::store, &wartung)?),
    ] {
        app.delete(&revoke).acting_as(&olga).await.assert_not_found();
    }
    app.assert_database_count("api_tokens", 1).await;

    Ok(())
}

#[laravel::test]
async fn an_account_holding_more_is_only_looked_at(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&USE_MCP).await?;
    let stronger = ServiceAccount::factory().create().await?;
    stronger.give_permission(&MANAGE_MCP).await?;
    mcp_token(&stronger, &[Area::Mcp], true).await?;

    // Looking is all: no token to make, none to revoke.
    app.get(route!(service_accounts::edit, &stronger)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("service-accounts/Form")
        .equals("account.locked", true)
        .equals("account.lacking", json!(["MCP verwalten"]))
        .equals("account.mcp.may_issue", false)
        .has_count("account.mcp.tokens", 1)
        .equals("account.mcp.tokens.0.revoke", Value::Null);
    app.put(route!(service_accounts::update, &stronger)?)
        .acting_as(&olga)
        .form([("name", "Taken over"), ("is_active", "1")])
        .await
        .assert_forbidden();
    app.delete(route!(service_accounts::destroy, &stronger)?)
        .acting_as(&olga)
        .await
        .assert_forbidden();
    app.post(route!(service_accounts::mcp_tokens::store, &stronger)?)
        .acting_as(&olga)
        .form([
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("areas[]", "mcp"),
            ("current_password", PASSWORD),
        ])
        .await
        .assert_forbidden();

    assert_eq!(ServiceAccount::find_or_fail(stronger.id).await?.name, stronger.name);
    app.assert_database_count("api_tokens", 1).await;

    Ok(())
}

// An account that may use MCP but holds no right an area covers has no area to give a token: the page offers none, and
// says why instead of the dialog. With a right in an area, that area is offered.
#[laravel::test]
async fn an_account_whose_rights_open_no_area_is_offered_none(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&USE_MCP).await?;
    let import = ServiceAccount::factory().create().await?;
    import.give_permission(&USE_MCP).await?;
    let page = route!(service_accounts::edit, &import)?;

    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("account.mcp.may_issue", true)
        .equals("account.mcp.areas", json!([]));

    import.give_permission(&MANAGE_USERS).await?;
    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("account.mcp.areas.0.name", "users")
        .has_count("account.mcp.areas", 1);

    Ok(())
}

#[laravel::test]
async fn a_token_is_made_with_the_makers_password_and_shown_once(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let import = ServiceAccount::factory().create().await?;
    import.give_permission(&MANAGE_USERS).await?;
    let page = route!(service_accounts::edit, &import)?;
    let store = route!(service_accounts::mcp_tokens::store, &import)?;

    // Without the right to use MCP herself, Olga makes none: an account's token would be her way around it.
    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("account.mcp.may_issue", false);
    app.post(&store)
        .acting_as(&olga)
        .from(&page)
        .form([
            ("name", "Hintertür"),
            ("expires_in_days", "365"),
            ("access", "read_write"),
            ("areas[]", "users"),
            ("current_password", PASSWORD),
        ])
        .await
        .assert_forbidden();
    app.assert_database_count("api_tokens", 0).await;
    olga.give_permission(&USE_MCP).await?;
    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("account.mcp.may_issue", true);

    app.post(&store)
        .acting_as(&olga)
        .from(&page)
        .form([
            ("name", "Server"),
            ("expires_in_days", "365"),
            ("access", "read_write"),
            ("areas[]", "users"),
            ("current_password", "falsch"),
        ])
        .await
        .assert_redirect_back_with_errors(&["current_password"]);
    app.assert_database_count("api_tokens", 0).await;

    let made = app
        .post(&store)
        .acting_as(&olga)
        .from(&page)
        .form([
            ("name", "Server"),
            ("expires_in_days", "365"),
            ("access", "read_write"),
            ("areas[]", "users"),
            ("current_password", PASSWORD),
        ])
        .await;
    made.assert_redirect_to(&page);
    let shown = flashed(&made, "mcp_token").expect("the token is shown once");
    assert_eq!(shown["name"], json!("Server"));
    app.assert_database_has(
        "api_tokens",
        json!({ "holder_type": "service_account", "holder_id": import.id, "name": "Server" }),
    )
    .await;
    // Olga made it, but it is the account's.
    assert!(olga.tokens().await?.is_empty());

    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("account.mcp.tokens", 1)
        .equals("account.mcp.tokens.0.name", "Server")
        .equals("account.mcp_log", json!(null));
    olga.give_permission(&MANAGE_MCP).await?;
    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .satisfies("account.mcp_log", |log: String| {
            log.ends_with(&format!(
                "/administration/mcp/actions?holder=service_account%3A{}",
                import.id
            ))
        });

    let log = logged().await?;
    assert_eq!(
        (
            log[0].tool.as_str(),
            from_browser(&log[0]),
            log[0].arguments.0["name"].clone()
        ),
        ("service_account_tokens_create", true, json!("Server"))
    );

    Ok(())
}

#[laravel::test]
async fn deleting_an_account_ends_its_tokens_and_the_log_keeps_its_name(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    import.assign_role(&sales).await?;
    import.give_permission(&MANAGE_USERS).await?;
    let token = mcp_token(&import, &[Area::Users], false).await?;
    let bob = User::factory().create().await?;
    bob.give_permission(&USE_MCP).await?;
    let bobs = mcp_token(&bob, &[Area::Profile], false).await?;

    let deleted = app
        .delete(route!(service_accounts::destroy, &import)?)
        .acting_as(&olga)
        .await;
    deleted.assert_redirect_to(route!(service_accounts::index)?);
    assert_eq!(
        flashed(&deleted, "toast"),
        Some(json!({ "type": "success", "message": "Service account deleted." }))
    );

    app.assert_database_missing("service_accounts", json!({ "id": import.id }))
        .await;
    app.assert_database_count("service_account_roles", 0).await;
    app.assert_database_count("service_account_permissions", 0).await;
    app.assert_database_count("api_tokens", 1).await;
    app.assert_database_has("roles", json!({ "id": sales.id })).await;
    app::testing::mcp(&app, &token, "tools/list", json!({}))
        .await
        .assert_status(401);
    app::testing::mcp(&app, &bobs, "tools/list", json!({}))
        .await
        .assert_ok();

    let log = logged().await?;
    assert_eq!(
        (log[0].tool.as_str(), log[0].holder_name.as_str(), from_browser(&log[0])),
        ("service_accounts_delete", "Import", true)
    );
    // The users page knows nothing of it.
    app.get(route!(users::index)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .satisfies("users", |users: Vec<Value>| {
            users.iter().all(|user| user["name"] != "Import")
        });

    Ok(())
}

#[laravel::test]
async fn the_mcp_overview_shows_and_ends_an_accounts_tokens(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&MANAGE_MCP).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    import.give_permission(&MANAGE_USERS).await?;
    mcp_token(&import, &[Area::Users], false).await?;
    mcp_token(&import, &[Area::Users], true).await?;
    let list = route!(tokens::index)?;
    let holder = format!("service_account:{}", import.id);

    app.get(format!("{list}?holder={holder}"))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("tokens", 2)
        .equals("tokens.0.holder.name", "Import")
        .equals("tokens.0.holder.kind", "Dienstkonto")
        .equals("tokens.0.holder.href", route!(service_accounts::edit, &import)?)
        .equals("holder_name", "Import")
        .satisfies("holders", |holders: Vec<Value>| {
            holders
                .iter()
                .any(|choice| choice["id"] == holder && choice["name"] == "Import (Dienstkonto)")
        })
        .equals("revoke_all", route!(tokens::revoke_all, SERVICE_ACCOUNT, import.id)?);

    let first = import.tokens().await?[0].id;
    app.delete(route!(tokens::destroy, first)?)
        .acting_as(&olga)
        .from(&list)
        .await
        .assert_redirect_to(&list);
    app.delete(route!(tokens::revoke_all, SERVICE_ACCOUNT, import.id)?)
        .acting_as(&olga)
        .from(&list)
        .await
        .assert_redirect_to(&list);
    app.assert_database_count("api_tokens", 0).await;

    let log = logged().await?;
    assert_eq!(
        log.iter()
            .map(|action| (action.tool.as_str(), action.holder_type.as_str(), from_browser(action)))
            .collect::<Vec<_>>(),
        [
            ("service_account_tokens_delete", "service_account", true),
            ("service_account_tokens_delete", "service_account", true)
        ]
    );
    app.get(format!("{}?holder={holder}", route!(actions::index)?))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("actions", 2)
        .equals("actions.0.holder_kind", "Dienstkonto")
        .equals("actions.0.via_browser", true)
        .equals("actions.0.by", "Olga");

    // Without tokens, its name is told only to whoever manages service accounts anyway.
    let filtered = format!("{list}?holder={holder}");
    app.get(&filtered)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("holder_name", "Import");
    let mona = create!(User::factory() { locale: StoredLocale::stored("de") }).await?;
    mona.give_permission(&MANAGE_MCP).await?;
    app.get(&filtered)
        .acting_as(&mona)
        .await
        .assert_inertia()
        .equals("holder_name", json!(null))
        .equals("revoke_all", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_weaker_administrator_ends_no_token_of_a_stronger_account(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&MANAGE_MCP).await?;
    olga.give_permission(&USE_MCP).await?;
    let stronger = create!(ServiceAccount::factory() { name: "Stark" }).await?;
    stronger.give_permission(&MANAGE_USERS).await?;
    stronger.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    olga.revoke_permission(&MANAGE_USERS).await?;
    mcp_token(&stronger, &[Area::ServiceAccounts], false).await?;
    let token = stronger.tokens().await?[0].id;

    // Every way to end its access is refused, by direct request too.
    for revoke in [
        route!(tokens::revoke_all, SERVICE_ACCOUNT, stronger.id)?,
        route!(tokens::destroy, token)?,
        format!("{}/{token}", route!(service_accounts::mcp_tokens::store, &stronger)?),
    ] {
        app.delete(&revoke).acting_as(&olga).await.assert_forbidden();
    }
    app.assert_database_count("api_tokens", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_token_is_revoked_only_through_its_own_account(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let mine = create!(ServiceAccount::factory() { name: "Meins" }).await?;
    let theirs = create!(ServiceAccount::factory() { name: "Fremd" }).await?;
    theirs.give_permission(&MANAGE_USERS).await?;
    mcp_token(&theirs, &[Area::Users], false).await?;
    let token = theirs.tokens().await?[0].id;
    let stronger = create!(ServiceAccount::factory() { name: "Stark" }).await?;
    stronger.give_permission(&MANAGE_MCP).await?;

    // Someone else's token isn't there through an account she may change...
    app.delete(format!(
        "{}/{token}",
        route!(service_accounts::mcp_tokens::store, &mine)?
    ))
    .acting_as(&olga)
    .await
    .assert_not_found();
    // ...nor through one she may only look at, where a token that exists and one that never did look alike.
    for id in [token, token + 1000] {
        app.delete(route!(service_accounts::mcp_tokens::destroy, &stronger, id)?)
            .acting_as(&olga)
            .await
            .assert_not_found();
    }
    app.assert_database_count("api_tokens", 1).await;

    Ok(())
}

// The handler asks first whose the token is; read again under the hold, it is still only the account's own.
#[laravel::test]
async fn a_token_read_again_under_the_hold_is_only_the_accounts_own(_app: Application) -> laravel::Result<()> {
    let mine = create!(ServiceAccount::factory() { name: "Meins" }).await?;
    let theirs = create!(ServiceAccount::factory() { name: "Fremd" }).await?;
    theirs.give_permission(&MANAGE_USERS).await?;
    mcp_token(&theirs, &[Area::Users], false).await?;
    let token = theirs.tokens().await?[0].id;

    assert_eq!(
        app::actions::service_accounts::token_of(&theirs, token).await?.id,
        token
    );
    for id in [token, token + 1000] {
        let refused = app::actions::service_accounts::token_of(&mine, id)
            .await
            .map(|token| token.id);
        assert_eq!(
            refused.map_err(|error| error.status()),
            Err(StatusCode::NOT_FOUND),
            "token {id}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_accounts_token_reaches_no_further_than_the_account(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory().super_admin() { password: PASSWORD }).await?;
    app::testing::with_second_factor(&root).await?;
    let plain = create!(ServiceAccount::factory() { name: "Plain" }).await?;
    plain.give_permission(&MANAGE_USERS).await?;
    let page = route!(service_accounts::edit, &plain)?;

    // Never the profile it lacks, nor what it holds no right to, nor `super_admin` without the box.
    for area in ["profile", "super_admin", "roles", "mcp"] {
        app.post(route!(service_accounts::mcp_tokens::store, &plain)?)
            .acting_as(&root)
            .from(&page)
            .form([
                ("name", "X"),
                ("expires_in_days", "365"),
                ("access", "read_write"),
                ("areas[]", area),
                ("current_password", PASSWORD),
            ])
            .await
            .assert_redirect_back_with_errors(&["areas"]);
    }
    app.assert_database_count("api_tokens", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_deleted_accounts_token_stops_and_wrong_passwords_are_throttled(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&USE_MCP).await?;
    let gone = create!(ServiceAccount::factory() { name: "Weg" }).await?;
    gone.give_permission(&MANAGE_USERS).await?;
    let token = mcp_token(&gone, &[Area::Users], false).await?;
    mcp(&app, &token, "tools/list", json!({})).await.assert_ok();
    app.delete(route!(service_accounts::destroy, &gone)?)
        .acting_as(&olga)
        .await
        .assert_redirect();
    mcp(&app, &token, "tools/list", json!({})).await.assert_status(401);
    app.assert_database_count("api_tokens", 0).await;

    let other = create!(ServiceAccount::factory() { name: "Andere" }).await?;
    other.give_permission(&MANAGE_USERS).await?;
    let page = route!(service_accounts::edit, &other)?;
    let try_with = |password: &'static str| {
        app.post(route!(service_accounts::mcp_tokens::store, &other).unwrap_or_default())
            .acting_as(&olga)
            .from(&page)
            .form([
                ("name", "X"),
                ("expires_in_days", "365"),
                ("access", "read_write"),
                ("areas[]", "users"),
                ("current_password", password),
            ])
    };
    for _ in 0..6 {
        try_with("falsch")
            .await
            .assert_redirect_back_with_errors(&["current_password"]);
    }
    // Six tries a minute issue a token, counted before the password is checked: the seventh doesn't get that far, not
    // even with the right password.
    let refused = try_with(PASSWORD).await;
    refused.assert_redirect_back_with_errors(&["name"]);
    let errors = refused.session("errors").cloned().unwrap_or_default();
    assert!(
        errors
            .to_string()
            .contains("Zu viele Versuche, ein Token auszustellen."),
        "{errors}"
    );
    assert!(other.tokens().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn changing_an_account_grants_nothing_beyond_ones_own(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.give_permission(&USE_MCP).await?;
    let account = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let page = route!(service_accounts::edit, &account)?;

    app.put(route!(service_accounts::update, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &olga, PASSWORD).await)
        .acting_as(&olga)
        .from(&page)
        .form([("name", "Import"), ("is_active", "1"), ("permissions[]", "mcp.manage")])
        .await
        .assert_redirect_back_with_errors(&["permissions"]);
    let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
    let refused = mcp_call(
        &app,
        &token,
        "service_accounts_update",
        json!({ "service_account": account.id, "name": "Import", "permissions": ["mcp.manage"] }),
    )
    .await;
    assert!(
        refused["structuredContent"]["errors"]["permissions"].is_array(),
        "{refused}"
    );
    assert!(!account.has_permission(&MANAGE_MCP).await?);

    // Nor does an administrator tick the super admin box of an existing account.
    app.put(route!(service_accounts::update, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &olga, PASSWORD).await)
        .acting_as(&olga)
        .from(&page)
        .form([("name", "Import"), ("is_active", "1"), ("may_act_as_super_admin", "1")])
        .await
        .assert_redirect_back_with_errors(&["may_act_as_super_admin"]);
    assert!(!ServiceAccount::find_or_fail(account.id).await?.may_act_as_super_admin);

    Ok(())
}

#[laravel::test]
async fn the_log_and_the_tokens_name_no_super_admin_to_others(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory().super_admin() { name: "Wurzel" }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    let olga = administrator().await?;
    olga.give_permission(&MANAGE_MCP).await?;
    olga.give_permission(&USE_MCP).await?;
    let account = create!(ServiceAccount::factory() { name: "Import" }).await?;

    // Root changes an account in the browser and works through MCP.
    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&root)
        .form([("name", "Import2"), ("is_active", "1")])
        .await
        .assert_redirect();
    let root_token = mcp_token(&root, &[Area::Users], false).await?;
    mcp_call(&app, &root_token, "users_list", json!({})).await;
    let root_token = root.tokens().await?[0].id;

    let log = route!(actions::index)?;
    let tokens = route!(tokens::index)?;
    for url in [
        log.clone(),
        format!("{log}?holder=user:{}", root.id),
        format!("{log}?token={root_token}"),
        format!("{log}?tool=service_accounts_update"),
        tokens.clone(),
        format!("{tokens}?holder=user:{}", root.id),
    ] {
        assert!(
            !app.get(&url).acting_as(&olga).await.text().contains("Wurzel"),
            "{url} names root"
        );
    }

    let mine = mcp_token(&olga, &[Area::Mcp], true).await?;
    for arguments in [
        json!({}),
        json!({ "holder": format!("user:{}", root.id) }),
        json!({ "token": root_token }),
    ] {
        for tool in ["mcp_actions_list", "mcp_tokens_list"] {
            let listed = mcp_call(&app, &mine, tool, arguments.clone()).await.to_string();
            assert!(!listed.contains("Wurzel"), "{tool} {arguments}: {listed}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn a_change_without_the_switch_leaves_the_account_on_or_off(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let import = ServiceAccount::factory().create().await?;
    let export = ServiceAccount::factory().inactive().create().await?;

    app.put(route!(service_accounts::update, &import)?)
        .acting_as(&olga)
        .form([("name", "Import")])
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    app.put(route!(service_accounts::update, &import)?)
        .acting_as(&olga)
        .json(json!({ "name": "Import" }))
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    app.put(route!(service_accounts::update, &export)?)
        .acting_as(&olga)
        .json(json!({ "name": "Export" }))
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    app.assert_database_has("service_accounts", json!({ "id": import.id, "is_active": true }))
        .await;
    app.assert_database_has("service_accounts", json!({ "id": export.id, "is_active": false }))
        .await;

    app.put(route!(service_accounts::update, &import)?)
        .acting_as(&olga)
        .json(json!({ "name": "Import", "is_active": "vielleicht" }))
        .await
        .assert_invalid(&["is_active"]);
    app.put(route!(service_accounts::update, &import)?)
        .acting_as(&olga)
        .json(json!({ "name": "Import", "is_active": false }))
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    app.assert_database_has("service_accounts", json!({ "id": import.id, "is_active": false }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_change_without_the_lists_leaves_what_the_account_may_do(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory().super_admin() { locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&root).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let account = ServiceAccount::factory().acting_as_super_admin().create().await?;
    account.assign_role(&sales).await?;
    account.give_permission(&MANAGE_USERS).await?;

    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&root)
        .form([("name", "Wartung")])
        .await
        .assert_redirect_to(route!(service_accounts::index)?);
    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&root)
        .json(json!({ "name": "Wartung" }))
        .await
        .assert_redirect_to(route!(service_accounts::index)?);

    let account = ServiceAccount::find_or_fail(account.id).await?;
    assert!(account.may_act_as_super_admin);
    assert!(account.is_active);
    assert_eq!(account.roles().await?.len(), 1);
    assert_eq!(names(&account.direct_permissions().await?), [MANAGE_USERS.name()]);

    // The log says what holds after the change, not what the request left out.
    let log = logged().await?;
    assert_eq!(log.len(), 2);
    assert_eq!(log[1].arguments.0["is_active"], json!(true));
    assert_eq!(log[1].arguments.0["may_act_as_super_admin"], json!(true));
    for entry in &log {
        assert_eq!(entry.arguments.0["roles"], json!([sales.id]));
        assert_eq!(entry.arguments.0["permissions"], json!([MANAGE_USERS.name()]));
    }

    Ok(())
}

// Wanda opens the form; before she saves, Vera renames the account, switches it off, gives it Support and takes a
// permission. Wanda's form sends only what she changed, roles and permissions against those it showed: Vera's changes
// stay, Wanda's are added to them, and the log names the account as it stands with both.
#[laravel::test]
async fn a_form_saved_after_someone_else_changed_the_account_keeps_their_changes(
    app: Application,
) -> laravel::Result<()> {
    let [vera, wanda] = [administrator().await?, administrator().await?];
    for admin in [&vera, &wanda] {
        admin.give_permission(&USE_MCP).await?;
    }
    let [billing, sales, support] = [
        create!(Role { name: "Billing" }).await?,
        create!(Role { name: "Sales" }).await?,
        create!(Role { name: "Support" }).await?,
    ];
    let import = create!(ServiceAccount::factory() { name: "Import", description: "Orders" }).await?;
    import
        .sync_access(std::slice::from_ref(&billing), &[MANAGE_USERS])
        .await?;
    let seen = (json!([billing.id]), json!([MANAGE_USERS.name()]));

    for (admin, body) in [
        (
            &vera,
            json!({
                "name": "Export", "is_active": false,
                "roles": [billing.id, support.id], "roles_seen": seen.0,
                "permissions": [], "permissions_seen": seen.1,
            }),
        ),
        (
            &wanda,
            json!({
                "description": "Weekly orders",
                "roles": [sales.id], "roles_seen": seen.0,
                "permissions": [MANAGE_USERS.name(), USE_MCP.name()], "permissions_seen": seen.1,
            }),
        ),
    ] {
        app.put(route!(service_accounts::update, &import)?)
            .with_cookies_from(&common::with_sudo(&app, admin, PASSWORD).await)
            .acting_as(admin)
            .json(body)
            .await
            .assert_redirect_to(route!(service_accounts::index)?);
    }

    app.assert_database_has(
        "service_accounts",
        json!({ "id": import.id, "name": "Export", "description": "Weekly orders", "is_active": false }),
    )
    .await;
    let mut roles: Vec<i64> = import.roles().await?.iter().map(|role| role.id).collect();
    roles.sort_unstable();
    assert_eq!(roles, [sales.id, support.id]);
    assert_eq!(names(&import.direct_permissions().await?), [USE_MCP.name()]);
    let log = logged().await?;
    let last = &log[log.len() - 1].arguments.0;
    assert_eq!(
        (&last["name"], &last["is_active"], &last["permissions"]),
        (&json!("Export"), &json!(false), &json!([USE_MCP.name()]))
    );

    Ok(())
}

// What the form showed is only what the request says it showed: claimed for what the account lacks, it gives nothing,
// and what the account doesn't hold yet is given only by someone who holds it, whatever else is claimed.
#[laravel::test]
async fn claiming_what_the_form_showed_gives_nothing_beyond_ones_own(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let big = create!(Role { name: "Groß" }).await?;
    big.sync_permissions(&[MANAGE_MCP]).await?;
    let import = ServiceAccount::factory().create().await?;
    let browser = common::with_sudo(&app, &olga, PASSWORD).await;
    let update = route!(service_accounts::update, &import)?;
    let saved = |body: Value| app.put(&update).with_cookies_from(&browser).acting_as(&olga).json(body);

    saved(json!({
        "roles": [big.id], "roles_seen": [big.id],
        "permissions": [MANAGE_MCP.name()], "permissions_seen": [MANAGE_MCP.name()],
    }))
    .await
    .assert_redirect_to(route!(service_accounts::index)?);
    for seen in [json!([]), json!(null), json!([999_999])] {
        saved(json!({ "roles": [big.id], "roles_seen": seen }))
            .await
            .assert_invalid(&["roles"]);
    }
    saved(json!({ "permissions": [MANAGE_MCP.name()], "permissions_seen": ["no.such"] }))
        .await
        .assert_invalid(&["permissions"]);

    assert!(import.roles().await?.is_empty());
    assert!(import.direct_permissions().await?.is_empty());

    // What is left out stays; what is sent must not be empty.
    saved(json!({ "name": "" })).await.assert_invalid(&["name"]);

    Ok(())
}

// Giving or taking access in the browser needs whoever does it to have confirmed who they are,
// and the rest of the form needs nothing.
#[laravel::test]
async fn access_changes_need_the_makers_sudo(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let sam = create!(User::factory().super_admin() { locale: StoredLocale::stored("en"), password: PASSWORD }).await?;
    app::testing::with_second_factor(&sam).await?;
    let account = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let update = route!(service_accounts::update, &account)?;
    let changed = |me: &User, fields: Vec<(&'static str, &'static str)>| app.put(&update).acting_as(me).form(fields);

    changed(
        &olga,
        vec![("name", "Import"), ("permissions[]", "administration.users")],
    )
    .await
    .assert_invalid_messages(&[("confirmation", "Bestätige zuerst dein Passwort.")]);
    changed(&sam, vec![("name", "Import"), ("may_act_as_super_admin", "1")])
        .await
        .assert_invalid_messages(&[("confirmation", "Confirm your password first.")]);
    app.post(route!(service_accounts::store)?)
        .acting_as(&olga)
        .form([("name", "New"), ("permissions[]", "administration.users")])
        .await
        .assert_invalid_messages(&[("confirmation", "Bestätige zuerst dein Passwort.")]);

    let account = ServiceAccount::find_or_fail(account.id).await?;
    assert!(!account.may_act_as_super_admin);
    assert_eq!(names(&account.direct_permissions().await?), Vec::<String>::new());
    assert_eq!(ServiceAccount::query().count().await?, 1);

    changed(&olga, vec![("name", "Umbenannt"), ("is_active", "1")])
        .await
        .assert_redirect();
    assert_eq!(ServiceAccount::find_or_fail(account.id).await?.name, "Umbenannt");

    Ok(())
}

// A service account never learns of a super admin who is a person, not from the log either, nor by asking for
// their tokens or entries by name; such an account answers as one that doesn't exist.
#[laravel::test(app = app::testing::in_german)]
async fn no_service_account_learns_of_a_super_admin_from_the_log(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory().super_admin() { name: "Wurzel" }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    let account = create!(ServiceAccount::factory() { name: "Import" }).await?;
    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&root)
        .form([("name", "Import2"), ("is_active", "1")])
        .await
        .assert_redirect();
    let root_token = mcp_token(&root, &[Area::Users], false).await?;
    mcp_call(&app, &root_token, "users_list", json!({})).await;
    let root_token = root.tokens().await?[0].id;

    let wartung = create!(ServiceAccount::factory().acting_as_super_admin() { name: "Wartung" }).await?;
    let plain = create!(ServiceAccount::factory() { name: "Plain" }).await?;
    for (who, areas) in [
        (&wartung, &[Area::Users, Area::Mcp, Area::SuperAdmin][..]),
        (&plain, &[Area::Users, Area::Mcp][..]),
    ] {
        who.give_permission(&MANAGE_MCP).await?;
        who.give_permission(&MANAGE_USERS).await?;
        let token = mcp_token(who, areas, true).await?;
        for arguments in [
            json!({}),
            json!({ "holder": format!("user:{}", root.id) }),
            json!({ "token": root_token }),
        ] {
            for tool in ["mcp_actions_list", "mcp_tokens_list"] {
                let listed = mcp_call(&app, &token, tool, arguments.clone()).await.to_string();
                assert!(!listed.contains("Wurzel"), "{} {tool} {arguments}: {listed}", who.name);
            }
        }
        // ...while it sees the change itself, made by "a super admin".
        let listed = mcp_call(&app, &token, "mcp_actions_list", json!({})).await;
        let change = &listed["structuredContent"]["actions"][0];
        assert_eq!(
            (change["arguments"]["name"].clone(), change["by"].clone()),
            (json!("Import2"), json!("Super-Admin")),
            "{}: {listed}",
            who.name
        );
        let missing = mcp_call(&app, &token, "users_get", json!({ "user": 999_999 })).await;
        let hidden = mcp_call(&app, &token, "users_get", json!({ "user": root.id })).await;
        assert_eq!(missing, hidden, "{}", who.name);
    }

    Ok(())
}

// A change and its line in the MCP log are one: when the second of the two fails, the first is undone, so the log
// never names a change that didn't happen, nor misses one that did.
#[laravel::test]
async fn the_log_names_no_change_that_failed(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let account = create!(ServiceAccount::factory() { name: "Import" }).await?;
    laravel::db::query!(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refused''; END';
         CREATE TRIGGER refuse_the_line_of_a_save BEFORE INSERT ON mcp_actions
             FOR EACH ROW WHEN (NEW.tool = 'service_accounts_update') EXECUTE FUNCTION refuse();
         CREATE TRIGGER refuse_deleting BEFORE DELETE ON service_accounts FOR EACH ROW EXECUTE FUNCTION refuse();"
    )
    .unprepared()
    .await?;

    app.put(route!(service_accounts::update, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &olga, PASSWORD).await)
        .acting_as(&olga)
        .form([("name", "Export"), ("is_active", "1")])
        .await
        .assert_server_error();
    app.delete(route!(service_accounts::destroy, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &olga, PASSWORD).await)
        .acting_as(&olga)
        .await
        .assert_server_error();

    app.assert_database_has("service_accounts", json!({ "id": account.id, "name": "Import" }))
        .await;
    app.assert_database_count("mcp_actions", 0).await;

    Ok(())
}
