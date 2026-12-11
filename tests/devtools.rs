use app::features::Devtools;
use app::http::handlers::super_admin::{devtools, modules};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_MCP, USE_MCP};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use app::testing::flashed;
#[cfg(feature = "mcp")]
use app::testing::{mcp_token, mcp_tools};
use laravel::http::Request;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_devtools::DevtoolsGate;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::oversight::actions;
use laravel_rust_permissions::HasPermissions;

/// Where a test asks the developer tools' gate, in the `web` group as the package does, once the session has started.
/// The developer tools themselves run only with `APP_ENV=local`, which the tests' database refuses.
const GATE: &str = "/gate";

fn asking_the_gate() -> Application {
    app::testing::configure()
        .with_envs([("FEATURE_STORE", "database")])
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get(GATE, async |request: Request| -> laravel::Result<Json<bool>> {
                    Ok(Json(Devtools.allows(&request).await?))
                });
            });
        })
        .create()
}

async fn customer_administrator() -> laravel::Result<User> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    Ok(admin)
}

/// The gate lets in only super admins; whether the developer tools are there at all is the package's switch, which
/// it reads before it asks the gate.
#[laravel::test(app = asking_the_gate)]
async fn only_a_super_admin_passes_the_gate(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let admin = customer_administrator().await?;
    let sam = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&sam).await?;

    app.get(GATE).await.assert_json(json!(false));
    for someone in [&user, &admin] {
        app.get(GATE).acting_as(someone).await.assert_json(json!(false));
    }
    app.get(GATE).acting_as(&sam).await.assert_json(json!(true));

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn guests_and_customer_administrators_switch_nothing(app: Application) -> laravel::Result<()> {
    app.put(route!(devtools::update)?)
        .json(json!({ "shown": true }))
        .await
        .assert_not_found();

    app.put(route!(devtools::update)?)
        .acting_as(&customer_administrator().await?)
        .json(json!({ "shown": true }))
        .await
        .assert_not_found();

    assert!(Devtools::shown().await?, "on until switched off");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_switch_needs_a_clear_answer(app: Application) -> laravel::Result<()> {
    let sam = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&sam).await?;

    for input in [json!({}), json!({ "shown": "maybe" })] {
        app.put(route!(devtools::update)?)
            .acting_as(&sam)
            .json(input)
            .await
            .assert_invalid(&["shown"]);
    }

    assert!(Devtools::shown().await?, "on until switched off");

    Ok(())
}

#[laravel::test(app = app::testing::working_in_german)]
async fn a_super_admin_shows_and_hides_them_beside_the_modules(app: Application) -> laravel::Result<()> {
    let sam = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&sam).await?;

    app.get(route!(modules::index)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("devtools", json!({ "shown": true, "href": route!(devtools::update)? }))
        .equals("translations.app.super_admin.devtools.section", "Entwickler-Werkzeuge");

    for (shown, toast) in [
        (false, "app.super_admin.devtools.hidden"),
        (true, "app.super_admin.devtools.shown"),
    ] {
        let response = app
            .put(route!(devtools::update)?)
            .acting_as(&sam)
            .header("x-inertia", "true")
            .json(json!({ "shown": shown }))
            .await;
        response
            .assert_status(409)
            .assert_header("x-inertia-location", &route!(modules::index)?);
        assert_eq!(
            flashed(&response, "toast"),
            Some(json!({ "type": "success", "message": toast }))
        );
        app.get(route!(modules::index)?)
            .acting_as(&sam)
            .await
            .assert_inertia()
            .equals("devtools.shown", shown);
        app.assert_database_has("features", json!({ "name": "devtools", "value": shown.to_string() }))
            .await;
    }

    Ok(())
}

fn without_the_developer_tools() -> Application {
    app::testing::working_with([("DEVTOOLS_ENABLED", "false")])
}

/// Where the developer tools don't run, nothing of the switch is offered: no section on the page and no route, even
/// for a super admin.
#[laravel::test(app = without_the_developer_tools)]
async fn where_they_don_t_run_there_is_no_switch(app: Application) -> laravel::Result<()> {
    let sam = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&sam).await?;

    app.get(route!(modules::index)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("devtools", json!(null));
    app.put(route!(devtools::update)?)
        .acting_as(&sam)
        .json(json!({ "shown": false }))
        .await
        .assert_not_found();
    app.assert_database_missing("features", json!({ "name": "devtools", "value": "false" }))
        .await;

    Ok(())
}

/// Nor is there an MCP tool for the switch where they don't run, nor a filter for it in the MCP log.
#[cfg(feature = "mcp")]
#[laravel::test(app = without_the_developer_tools)]
async fn where_they_don_t_run_no_tool_switches_them(app: Application) -> laravel::Result<()> {
    let sam = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&sam).await?;
    sam.give_permission(&USE_MCP).await?;

    let token = mcp_token(&sam, &[Area::Profile, Area::SuperAdmin], false).await?;
    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"modules_switch".to_owned()), "{tools:?}");
    assert!(!tools.iter().any(|tool| tool.starts_with("devtools_")), "{tools:?}");
    sam.give_permission(&MANAGE_MCP).await?;
    app.get(route!(actions::index)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .satisfies("tools", |tools: Vec<String>| {
            tools.contains(&"modules_switch".to_owned()) && !tools.contains(&"devtools_switch".to_owned())
        });

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_switch_speaks_english(app: Application) -> laravel::Result<()> {
    let sam = create!(User::factory().super_admin() { locale: StoredLocale::stored("en") }).await?;
    app::testing::with_second_factor(&sam).await?;

    app.get(route!(modules::index)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("translations.app.super_admin.devtools.section", "Developer tools")
        .equals("translations.app.super_admin.devtools.label", "Tools available")
        .equals(
            "translations.app.super_admin.devtools.shown",
            "Developer tools switched on.",
        );

    Ok(())
}
