use app::http::handlers::{profile, users};
use app::models::User;
#[cfg(feature = "mcp")]
use app::permissions::MANAGE_MCP;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, VIEW_AUDIT, names};
use app::testing::flashed;
use laravel::feature;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role, roles};

#[laravel::test(app = app::testing::in_german)]
async fn role_managers_find_the_roles_in_the_menu_and_open_them(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    user.give_permission(&MANAGE_ROLES).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("administration.title", "Administration")
        .equals("administration.href", "/administration/roles")
        .equals("administration.active", false);

    app.get(route!(roles::index)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("vendor/permissions/roles/Index")
        .equals("administration.active", true)
        .has_count("navigation", 1)
        .equals("navigation.0.title", "Rollen");

    Ok(())
}

#[laravel::test]
async fn everyone_else_neither_sees_nor_opens_them(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("administration", json!(null));

    app.get(route!(roles::create)?)
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_package_switched_off_leaves_no_page_in_the_menu(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    for permission in [
        &MANAGE_USERS,
        &MANAGE_ROLES,
        #[cfg(feature = "mcp")]
        &MANAGE_MCP,
        &VIEW_AUDIT,
    ] {
        user.give_permission(permission).await?;
    }
    app::testing::with_second_factor(&user).await?;
    app.get(route!(users::index)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        // Users, roles and the audit log, and with MCP its tokens and its log.
        .has_count("navigation", if cfg!(feature = "mcp") { 5 } else { 3 });

    feature::deactivate(laravel_rust_permissions::administration).await?;
    #[cfg(feature = "mcp")]
    feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
    laravel_rust_audit::deactivate().await?;

    app.get(route!(users::index)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("navigation", 1)
        .equals("navigation.0.title", "Benutzer");
    app.get(route!(roles::index)?).acting_as(&user).await.assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_permission_the_app_does_not_declare_is_refused_in_german(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    user.give_permission(&MANAGE_ROLES).await?;

    app.post(route!(roles::store)?)
        .acting_as(&user)
        .form([("name", "Vertrieb"), ("permissions[]", "crm.contacts.export")])
        .await
        .assert_invalid_messages(&[("permissions", "Das gewählte Recht gibt es nicht.")]);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn the_last_administrator_cannot_lock_themselves_out_through_a_role(app: Application) -> laravel::Result<()> {
    let leads = create!(Role { name: "Leitung" }).await?;
    leads.sync_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?;
    let admin = User::factory().create().await?;
    admin.assign_role(&leads).await?;
    app::testing::with_second_factor(&admin).await?;
    let message = "Dieses Recht kannst du dir nicht selbst nehmen.";

    app.put(route!(roles::update, &leads)?)
        .acting_as(&admin)
        .form([
            ("name", "Leitung"),
            ("permissions[]", "administration.roles"),
            ("current_password", "password"),
        ])
        .await
        .assert_invalid_messages(&[("permissions", message)]);

    app.put(route!(roles::update, &leads)?)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form([
            ("name", "Leitung"),
            ("permissions[]", "administration.users"),
            ("current_password", "password"),
        ])
        .await
        .assert_invalid_messages(&[("permissions", "You cannot take this permission from yourself.")]);

    app.delete(route!(roles::destroy, &leads)?)
        .acting_as(&admin)
        .form([("current_password", "password")])
        .await
        .assert_invalid_messages(&[("permissions", message)]);

    assert_eq!(
        names(&leads.permissions().await?),
        ["administration.roles", "administration.users"]
    );
    assert!(admin.has_permission(&MANAGE_USERS).await?);
    assert!(admin.has_permission(&MANAGE_ROLES).await?);

    Ok(())
}

// Deleted in another tab or by someone else, the role's page leads back to the list instead of a dead end...
#[laravel::test]
async fn a_role_that_is_gone_leads_back_to_the_list(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    let gone = create!(Role { name: "Vertrieb" }).await?;
    Role::query().filter(Role::id.eq(gone.id)).delete().await?;
    let toast = json!({ "type": "error", "message": "app.roles.gone" });
    // A client running other assets would get 409 and a full reload, as Inertia does after a deploy...
    let list = app.get(route!(roles::index)?).acting_as(&admin).await.assert_inertia();
    let version = list.page().version.clone();

    for request in [
        app.get(route!(roles::edit, &gone)?),
        app.put(route!(roles::update, &gone)?).form([("name", "Vertrieb")]),
        app.delete(route!(roles::destroy, &gone)?)
            .form([("current_password", "password")]),
    ] {
        let response = request
            .acting_as(&admin)
            .header("X-Inertia", "true")
            .header("X-Inertia-Version", &version)
            .await;
        response.assert_redirect_to(route!(roles::index)?);
        assert_eq!(flashed(&response, "toast"), Some(toast.clone()));
    }

    // ...and a link opened anew still finds nothing there...
    app.get(route!(roles::edit, &gone)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    Ok(())
}
