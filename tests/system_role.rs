mod common;

use app::http::handlers::{profile, super_admin::modules, users};
use app::models::User;
use app::modules::fixture;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role};

async fn administrator() -> laravel::Result<(User, Role)> {
    let role = create!(Role {
        name: "Administrator",
        is_system: true,
    })
    .await?;
    let user = User::factory().create().await?;
    user.assign_role(&role).await?;
    app::testing::with_second_factor(&user).await?;

    Ok((user, role))
}

#[laravel::test]
async fn no_form_makes_a_role_a_system_role(app: Application) -> laravel::Result<()> {
    let (admin, _) = administrator().await?;

    // Sent as the role page sends its form, as JSON...
    app.post("/administration/roles")
        .acting_as(&admin)
        .json(json!({ "name": "Vertrieb", "permissions": [], "is_system": true }))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect();

    let sales = create!(Role { name: "Lager" }).await?;

    app.put(format!("/administration/roles/{}", sales.id))
        .acting_as(&admin)
        .json(json!({ "name": "Lager", "permissions": [], "is_system": true }))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect();

    app.assert_database_has("roles", json!({ "name": "Vertrieb", "is_system": false }))
        .await;
    app.assert_database_has("roles", json!({ "name": "Lager", "is_system": false }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_system_role_brings_no_super_admin_powers(app: Application) -> laravel::Result<()> {
    let (admin, _) = administrator().await?;
    let operator = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&operator).await?;
    app::testing::with_fixture().await?;

    assert!(admin.has_all_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?);

    app.get(route!(profile::edit)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .missing("super_admin_menu");

    app.get(route!(modules::index)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    app.put(route!(modules::update, "fixture")?)
        .acting_as(&admin)
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();

    app.get(route!(users::edit, &operator)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    app.get(route!(users::index)?)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_dont_see("is_super_admin")
        .assert_dont_see(operator.email.as_str());

    assert!(fixture::MODULE.is_enabled().await?);

    Ok(())
}

#[laravel::test]
async fn whoever_holds_everything_through_the_system_role_keeps_it(app: Application) -> laravel::Result<()> {
    let (admin, role) = administrator().await?;

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({ "name": admin.name, "email": admin.email, "roles": [], "permissions": [] }))
        .await
        .assert_invalid(&["permissions"]);

    assert_eq!(admin.roles().await?.len(), 1);

    // Another role granting the same may still go, the system role covers it...
    let leads = create!(Role { name: "Leitung" }).await?;
    leads.grant(&MANAGE_ROLES).await?;
    admin.assign_role(&leads).await?;

    app.delete(format!("/administration/roles/{}", leads.id))
        .acting_as(&admin)
        .form([("current_password", "password")])
        .await
        .assert_redirect();

    app.assert_database_missing("roles", json!({ "id": leads.id })).await;
    app.assert_database_has("roles", json!({ "id": role.id, "is_system": true }))
        .await;

    Ok(())
}
