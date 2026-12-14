//! What people were given of a module stays while it is switched off, however their roles and accounts are saved
//! meanwhile, and counts again once the module is back on.

mod common;

use app::http::handlers::users;
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::User;
use app::modules::fixture::{MODULE, USE_FIXTURE, index};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_SERVICE_ACCOUNTS, USE_MCP};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
use app::testing::{with_fixture, with_second_factor};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role, roles};

/// A permission an earlier version of the app declared, and none declares any more.
const REMOVED: &str = "fixture.export";

/// Who manages roles and accounts, holding the module's permission too: changing what someone stores of a switched-off
/// module needs it, as when the module is on.
async fn manager() -> laravel::Result<User> {
    let ada = User::factory().create().await?;
    for permission in [
        MANAGE_ROLES,
        MANAGE_USERS,
        USE_FIXTURE,
        #[cfg(feature = "mcp")]
        MANAGE_SERVICE_ACCOUNTS,
        #[cfg(feature = "mcp")]
        USE_MCP,
    ] {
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

/// A role holding the module's permission and the one no code declares any more.
async fn role_with_the_module(name: &str) -> laravel::Result<Role> {
    let role = create!(Role { name: name }).await?;
    role.grant(&USE_FIXTURE).await?;
    db::table("role_permissions")
        .insert(db::Values::new().set("role_id", role.id).set("permission", REMOVED))
        .await?;

    Ok(role)
}

/// Whether `role` still grants the module, and no longer the permission no code declares.
async fn assert_keeps_only_the_module(app: &Application, role: &Role) -> laravel::Result<()> {
    assert!(
        grants_fixture("role_permissions", "role_id", role.id).await?,
        "{}",
        role.name
    );
    app.assert_database_missing("role_permissions", json!({ "role_id": role.id, "permission": REMOVED }))
        .await;

    Ok(())
}

#[laravel::test]
async fn saving_while_the_module_is_off_keeps_its_permission_for_when_it_is_back(
    app: Application,
) -> laravel::Result<()> {
    with_fixture().await?;
    let ada = manager().await?;
    let editors = role_with_the_module("Redaktion").await?;
    let carol = User::factory().create().await?;
    carol.assign_role(&editors).await?;
    let bob = User::factory().create().await?;
    bob.give_permission(&USE_FIXTURE).await?;

    MODULE.switch(false).await?;

    for user in [&carol, &bob] {
        app.get(route!(index)?).acting_as(user).await.assert_not_found();
    }

    app.put(route!(roles::update, &editors)?)
        .acting_as(&ada)
        .json(json!({ "name": "Editors new", "permissions": [], "current_password": "password" }))
        .await
        .assert_ok();
    // Without the module's permission, nobody changes an account storing it, switched off or not.
    let eve = User::factory().create().await?;
    eve.give_permission(&MANAGE_USERS).await?;
    with_second_factor(&eve).await?;
    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &eve, "password").await)
        .acting_as(&eve)
        .json(json!({ "name": "Eve war hier", "email": bob.email, "roles": [], "permissions": [] }))
        .await
        .assert_forbidden();

    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(json!({ "name": bob.name, "email": bob.email, "roles": [], "permissions": [] }))
        .await
        .assert_redirect_to(route!(users::index)?);

    assert_eq!(Role::find_or_fail(editors.id).await?.name, "Editors new");
    app.assert_database_count("role_permissions", 1).await;
    assert_keeps_only_the_module(&app, &editors).await?;
    assert!(grants_fixture("user_permissions", "user_id", bob.id).await?);

    with_fixture().await?;

    for user in [&carol, &bob] {
        app.get(route!(index)?).acting_as(user).await.assert_ok();
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn saving_through_a_token_while_the_module_is_off_keeps_its_permission(app: Application) -> laravel::Result<()> {
    with_fixture().await?;
    let ada = manager().await?;
    let reviewers = role_with_the_module("Lektorat").await?;
    let import = ServiceAccount::factory().create().await?;
    import.give_permission(&USE_FIXTURE).await?;
    let token = mcp_token(&ada, &[Area::Roles, Area::ServiceAccounts], false).await?;

    MODULE.switch(false).await?;

    for (tool, arguments) in [
        (
            "roles_update",
            json!({ "role": reviewers.id, "name": "Proofreading new", "permissions": [] }),
        ),
        (
            "service_accounts_update",
            json!({ "service_account": import.id, "name": "Import", "permissions": [] }),
        ),
    ] {
        let saved = mcp_call(&app, &token, tool, arguments).await;
        assert_ne!(saved["isError"], json!(true), "{tool}: {saved}");
    }

    assert_eq!(Role::find_or_fail(reviewers.id).await?.name, "Proofreading new");
    app.assert_database_count("role_permissions", 1).await;
    assert_keeps_only_the_module(&app, &reviewers).await?;
    assert!(grants_fixture("service_account_permissions", "service_account_id", import.id).await?);

    Ok(())
}
