//! What people were given of a module stays while it is switched off, however their roles and accounts are saved
//! meanwhile, and counts again once the module is back on.

mod common;

use app::http::handlers::users;
use app::mcp::Area;
use app::models::{ServiceAccount, User};
use app::modules::notes::MODULE;
use app::permissions::{MANAGE_NOTES, MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use app::testing::{mcp_call, mcp_token, mcp_tools, with_notes, with_second_factor};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role, roles};

/// A permission an earlier version of the app declared, and none declares any more.
const REMOVED: &str = "notes.export";

async fn manager() -> laravel::Result<User> {
    let ada = User::factory().create().await?;
    for permission in [MANAGE_ROLES, MANAGE_USERS, MANAGE_SERVICE_ACCOUNTS, USE_MCP] {
        ada.give_permission(&permission).await?;
    }
    with_second_factor(&ada).await?;

    Ok(ada)
}

async fn grants_notes(table: &str, key: &str, id: i64) -> laravel::Result<bool> {
    let count = db::table(table)
        .filter(db::col(key).eq(id) & db::col("permission").eq(MANAGE_NOTES.name()))
        .count()
        .await?;

    Ok(count == 1)
}

#[laravel::test]
async fn saving_while_the_module_is_off_keeps_its_permission_for_when_it_is_back(
    app: Application,
) -> laravel::Result<()> {
    with_notes().await?;
    let ada = manager().await?;
    let editors = create!(Role { name: "Redaktion" }).await?;
    editors.grant(&MANAGE_NOTES).await?;
    let reviewers = create!(Role { name: "Lektorat" }).await?;
    reviewers.grant(&MANAGE_NOTES).await?;
    for role in [&editors, &reviewers] {
        db::table("role_permissions")
            .insert(db::Values::new().set("role_id", role.id).set("permission", REMOVED))
            .await?;
    }
    let carol = User::factory().create().await?;
    carol.assign_role(&editors).await?;
    carol.give_permission(&USE_MCP).await?;
    let bob = User::factory().create().await?;
    bob.give_permission(&MANAGE_NOTES).await?;
    bob.give_permission(&USE_MCP).await?;
    let import = ServiceAccount::factory().create().await?;
    import.give_permission(&MANAGE_NOTES).await?;
    // Each asks in a request of its own, as a client does: what someone holds is remembered for one request...
    let notes_tokens = [
        mcp_token(&carol, &[Area::Notes], false).await?,
        mcp_token(&bob, &[Area::Notes], false).await?,
        mcp_token(&import, &[Area::Notes], false).await?,
    ];
    let token = mcp_token(&ada, &[Area::Roles, Area::ServiceAccounts], false).await?;

    MODULE.switch(false).await?;

    for notes_token in &notes_tokens {
        assert_eq!(mcp_tools(&app, notes_token).await, Vec::<String>::new());
    }

    app.put(route!(roles::update, &editors)?)
        .acting_as(&ada)
        .json(json!({ "name": "Redaktion neu", "permissions": [], "current_password": "password" }))
        .await
        .assert_ok();
    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(json!({ "name": bob.name, "email": bob.email, "roles": [], "permissions": [USE_MCP.name()] }))
        .await
        .assert_redirect_to(route!(users::index)?);
    for (tool, arguments) in [
        (
            "roles_update",
            json!({ "role": reviewers.id, "name": "Lektorat neu", "permissions": [] }),
        ),
        (
            "service_accounts_update",
            json!({ "service_account": import.id, "name": "Import", "permissions": [] }),
        ),
    ] {
        let saved = mcp_call(&app, &token, tool, arguments).await;
        assert_ne!(saved["isError"], json!(true), "{tool}: {saved}");
    }

    assert_eq!(Role::find_or_fail(editors.id).await?.name, "Redaktion neu");
    assert_eq!(Role::find_or_fail(reviewers.id).await?.name, "Lektorat neu");
    app.assert_database_count("role_permissions", 2).await;
    for role in [&editors, &reviewers] {
        assert!(
            grants_notes("role_permissions", "role_id", role.id).await?,
            "{}",
            role.name
        );
        app.assert_database_missing("role_permissions", json!({ "role_id": role.id, "permission": REMOVED }))
            .await;
    }
    assert!(grants_notes("user_permissions", "user_id", bob.id).await?);
    assert!(grants_notes("service_account_permissions", "service_account_id", import.id).await?);

    with_notes().await?;

    for notes_token in &notes_tokens {
        assert_eq!(mcp_tools(&app, notes_token).await.len(), 5);
    }

    Ok(())
}
