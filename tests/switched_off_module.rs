//! What people were given of a module stays while it is switched off, however their roles and accounts are saved
//! meanwhile, and counts again once the module is back on.

mod common;

use app::http::handlers::users;
use app::mcp::Area;
use app::models::{ServiceAccount, User};
use app::modules::fixture::{MODULE, USE_FIXTURE, index};
use app::permissions::{MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use app::testing::{mcp_call, mcp_token, with_fixture, with_second_factor};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role, roles};

/// A permission an earlier version of the app declared, and none declares any more.
const REMOVED: &str = "fixture.export";

async fn manager() -> laravel::Result<User> {
    let ada = User::factory().create().await?;
    for permission in [MANAGE_ROLES, MANAGE_USERS, MANAGE_SERVICE_ACCOUNTS, USE_MCP] {
        ada.give_permission(&permission).await?;
    }
    with_second_factor(&ada).await?;

    Ok(ada)
}

async fn grants_fixture(table: &str, key: &str, id: i64) -> laravel::Result<bool> {
    let count = db::table(table)
        .filter(db::col(key).eq(id) & db::col("permission").eq(USE_FIXTURE.name()))
        .count()
        .await?;

    Ok(count == 1)
}

#[laravel::test]
async fn saving_while_the_module_is_off_keeps_its_permission_for_when_it_is_back(
    app: Application,
) -> laravel::Result<()> {
    with_fixture().await?;
    let ada = manager().await?;
    let editors = create!(Role { name: "Redaktion" }).await?;
    editors.grant(&USE_FIXTURE).await?;
    let reviewers = create!(Role { name: "Lektorat" }).await?;
    reviewers.grant(&USE_FIXTURE).await?;
    for role in [&editors, &reviewers] {
        db::table("role_permissions")
            .insert(db::Values::new().set("role_id", role.id).set("permission", REMOVED))
            .await?;
    }
    let carol = User::factory().create().await?;
    carol.assign_role(&editors).await?;
    let bob = User::factory().create().await?;
    bob.give_permission(&USE_FIXTURE).await?;
    let import = ServiceAccount::factory().create().await?;
    import.give_permission(&USE_FIXTURE).await?;
    let token = mcp_token(&ada, &[Area::Roles, Area::ServiceAccounts], false).await?;

    MODULE.switch(false).await?;

    for user in [&carol, &bob] {
        app.get(route!(index)?).acting_as(user).await.assert_not_found();
    }

    app.put(route!(roles::update, &editors)?)
        .acting_as(&ada)
        .json(json!({ "name": "Redaktion neu", "permissions": [], "current_password": "password" }))
        .await
        .assert_ok();
    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(json!({ "name": bob.name, "email": bob.email, "roles": [], "permissions": [] }))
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
            grants_fixture("role_permissions", "role_id", role.id).await?,
            "{}",
            role.name
        );
        app.assert_database_missing("role_permissions", json!({ "role_id": role.id, "permission": REMOVED }))
            .await;
    }
    assert!(grants_fixture("user_permissions", "user_id", bob.id).await?);
    assert!(grants_fixture("service_account_permissions", "service_account_id", import.id).await?);

    with_fixture().await?;

    for user in [&carol, &bob] {
        app.get(route!(index)?).acting_as(user).await.assert_ok();
    }

    Ok(())
}
