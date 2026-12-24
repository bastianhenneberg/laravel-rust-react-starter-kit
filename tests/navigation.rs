use app::http::handlers::{profile, super_admin, users};
use app::models::User;
use app::modules::fixture;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use app::testing::PageTexts;
use laravel::testing::prelude::*;
use laravel_rust_permissions::HasPermissions;

async fn administrator() -> laravel::Result<User> {
    let user = app::testing::fixture_user().await?;
    user.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&user).await?;
    user.give_permission(&MANAGE_ROLES).await?;

    Ok(user)
}

#[laravel::test]
async fn the_sidebar_is_open_by_default(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("sidebar_open", true)
        .equals("auth.user.email", user.email.as_str())
        .missing("auth.user.password")
        .missing("auth.user.remember_token")
        .missing("auth.user.last_module")
        .missing("auth.user.id")
        .missing("auth.user.created_at");

    Ok(())
}

#[laravel::test]
async fn the_sidebar_stays_collapsed_when_the_user_collapsed_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .cookie("sidebar_state", "false")
        .await
        .assert_inertia()
        .equals("sidebar_open", false);

    Ok(())
}

#[laravel::test]
async fn users_only_see_the_menu_of_their_module(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;

    app.get(route!(fixture::index)?)
        .acting_as(&user)
        .await
        .assert_dont_see("super_admin_menu")
        .assert_inertia()
        .has_count("navigation", 1)
        .equals("navigation.0.href", "/fixture")
        .equals("administration", json!(null));

    // Pages outside of any module keep the menu of the module the user comes from.
    let user = User::find_or_fail(user.id).await?;
    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("navigation.0.href", "/fixture");

    for page in [route!(super_admin::modules::index)?, route!(super_admin::theme::edit)?] {
        app.get(&page).acting_as(&user).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn administrators_reach_their_own_area_from_the_sidebar(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;

    app.get(route!(fixture::index)?)
        .acting_as(&admin)
        .await
        .assert_dont_see("super_admin_menu")
        .assert_inertia()
        .has_count("navigation", 1)
        .equals("administration.title", "Administration")
        .equals("administration.href", "/administration/users")
        .equals("administration.icon", "settings")
        .equals("administration.active", false);

    app.get(route!(users::create)?)
        .acting_as(&admin)
        .await
        .assert_dont_see("super_admin_menu")
        .assert_inertia()
        .equals("administration.active", true)
        .has_count("navigation", 2)
        .equals("navigation.0.title", "Benutzer")
        .equals("navigation.1.title", "Rollen")
        .equals("navigation.1.href", "/administration/roles");

    app.get(route!(users::index)?)
        .acting_as(&admin)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("administration.title", "Administration")
        .equals("navigation.0.title", "Users")
        .equals("navigation.1.title", "Roles");

    for page in [route!(super_admin::modules::index)?, route!(super_admin::theme::edit)?] {
        app.get(&page).acting_as(&admin).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn super_admins_find_their_menu_in_the_top_bar_and_nowhere_else(app: Application) -> laravel::Result<()> {
    let super_admin = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&super_admin).await?;
    app::testing::with_fixture().await?;
    #[cfg(feature = "monitor")]
    laravel_rust_monitor::activate().await?;
    // MCP's settings in a build with MCP, the tenants' console in a build with tenants, and the monitor's pages last,
    // in a build with the monitor, while it records.
    let entries = [
        ("/super-admin/modules", "toggle-right"),
        ("/super-admin/theme", "palette"),
        ("/super-admin/authentication", "key-round"),
        ("/super-admin/mail", "mail"),
        #[cfg(feature = "mcp")]
        ("/super-admin/mcp/settings", "plug"),
        #[cfg(feature = "tenancy")]
        ("/super-admin/tenants", "building"),
        #[cfg(feature = "monitor")]
        ("/super-admin/monitor", "activity"),
    ];

    for page in [
        route!(fixture::index)?,
        route!(profile::edit)?,
        route!(users::index)?,
        route!(super_admin::modules::index)?,
    ] {
        let response = app.get(&page).acting_as(&super_admin).await;
        let menu = response.assert_inertia();
        menu.has_count("super_admin_menu", entries.len());
        for (index, (href, icon)) in entries.iter().enumerate() {
            menu.equals(&format!("super_admin_menu.{index}.href"), *href)
                .equals(&format!("super_admin_menu.{index}.icon"), *icon);
        }
        if cfg!(feature = "monitor") {
            menu.equals(&format!("super_admin_menu.{}.title", entries.len() - 1), "Monitor");
        }
    }

    // Switched off, the monitor is gone from the menu, as its pages are.
    #[cfg(feature = "monitor")]
    {
        laravel_rust_monitor::deactivate().await?;
        app.get(route!(super_admin::modules::index)?)
            .acting_as(&super_admin)
            .await
            .assert_inertia()
            .has_count("super_admin_menu", entries.len() - 1)
            .equals("monitoring.monitor", json!(null))
    };

    app.get(route!(fixture::index)?)
        .acting_as(&super_admin)
        .await
        .assert_inertia()
        .has_count("navigation", 1);

    app.get(route!(super_admin::theme::edit)?)
        .acting_as(&super_admin)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("super_admin_menu.0.title", "Modules")
        .equals("super_admin_menu.1.title", "Theme")
        .says("app.nav.super_admin", "Super admin");

    Ok(())
}
