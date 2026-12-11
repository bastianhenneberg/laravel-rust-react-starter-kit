//! A build without the `monitor` feature: no page, route, menu entry, switch, MCP tool or text of the monitor, and an
//! installation that had it, with its tables, its switch and its entries in the audit log, keeps working.

#![cfg(not(feature = "monitor"))]

use app::http::handlers::{home, super_admin::modules};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::User;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::testing::with_second_factor;
#[cfg(feature = "mcp")]
use app::testing::{mcp_token, mcp_tools};
use laravel::db;
use laravel::testing::prelude::*;
use laravel_rust_audit::http;
use laravel_rust_localization::{Locale, Translator};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::McpArea;
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

const MIGRATIONS: [&str; 2] = [
    "2026_12_05_220000_create_monitor_tables",
    "2026_12_10_230000_create_monitor_heartbeats_table",
];

async fn super_admin() -> laravel::Result<User> {
    let root = User::factory().super_admin().create().await?;
    with_second_factor(&root).await?;
    #[cfg(feature = "mcp")]
    root.give_permission(&USE_MCP).await?;

    Ok(root)
}

/// What a build with the monitor left behind: a table of it with a recorded error, its migrations, its switch on, and
/// the entry its switching wrote to the audit log.
async fn left_by_a_build_with_the_monitor(root: &User) -> laravel::Result<()> {
    db::query!("CREATE TABLE monitor_issues (id bigserial PRIMARY KEY, message varchar(250) NOT NULL)")
        .update()
        .await?;
    db::query!("INSERT INTO monitor_issues (message) VALUES ('division by zero')")
        .update()
        .await?;
    for migration in MIGRATIONS {
        db::query!("INSERT INTO migrations (migration, batch) VALUES ({migration}, 1)")
            .update()
            .await?;
    }
    db::query!("INSERT INTO features (name, scope, value) VALUES ('monitor', '__laravel_global', 'true')")
        .update()
        .await?;
    let changes = json!([{ "field": "active", "old": false, "new": true }]).to_string();
    db::query!(
        "INSERT INTO audit_entries (occurred_at, action, subject_type, subject_id, subject_label, actor_type, \
         actor_id, actor_label, changes) VALUES (now(), 'monitoring.switched', 'feature', 'monitor', 'Monitor', \
         'user', {root.id}, {root.name}, CAST({changes} AS jsonb))"
    )
    .update()
    .await?;

    Ok(())
}

#[laravel::test]
async fn no_page_route_or_menu_names_the_monitor(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;

    for page in [
        "/super-admin/monitor",
        "/super-admin/monitor/issues",
        "/super-admin/monitor/jobs",
        "/super-admin/monitor/routes",
        "/super-admin/monitor/queries",
    ] {
        app.get(page).acting_as(&root).await.assert_not_found();
    }
    app.put("/super-admin/monitoring")
        .acting_as(&root)
        .json(json!({ "recording": true }))
        .await
        .assert_not_found();

    app.get(route!(modules::index)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .component("super-admin/Modules")
        .missing("monitoring")
        .has_count("super_admin_menu", if cfg!(feature = "mcp") { 5 } else { 4 })
        .satisfies("super_admin_menu", |menu: Vec<Value>| {
            menu.iter().all(|entry| entry["href"] != "/super-admin/monitor")
        })
        .missing("translations.app.nav.monitor")
        .missing("translations.app.super_admin.monitoring");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn no_mcp_tool_names_the_monitor(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    let token = mcp_token(&root, Area::ALL, false).await?;

    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"modules_list".to_owned()), "{tools:?}");
    assert!(tools.iter().all(|tool| !tool.starts_with("monitor")), "{tools:?}");

    Ok(())
}

#[laravel::test]
async fn the_texts_of_the_monitor_are_not_loaded(app: Application) -> laravel::Result<()> {
    let translator = app.scope(laravel::resolve::<Translator>).await?;
    for language in ["de", "en"] {
        for key in [
            "monitor.mail.new_issue",
            "app.nav.monitor",
            "app.super_admin.monitoring.section",
            "mcp.tools.monitoring_get",
        ] {
            assert_eq!(
                translator.translate(&Locale::parse(language)?, key, ()),
                key,
                "{language}"
            );
        }
    }

    Ok(())
}

#[laravel::test]
async fn the_monitor_brings_no_table(app: Application) -> laravel::Result<()> {
    for migration in MIGRATIONS {
        app.assert_database_missing("migrations", json!({ "migration": migration }))
            .await;
    }
    for table in ["monitor_issues", "monitor_heartbeats"] {
        assert!(
            !db::transaction(async |tx| tx.schema().has_table(table).await).await?,
            "{table}"
        );
    }

    Ok(())
}

// An installation that ran a build with the monitor keeps its tables, rows and switch; this build leaves them alone,
// shows no monitor though its switch is on, and reads the log with the monitor's entry in it.
#[laravel::test]
async fn what_a_build_with_the_monitor_left_changes_nothing(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    left_by_a_build_with_the_monitor(&root).await?;

    app.get(route!(home::show)?).acting_as(&root).await.assert_redirect();
    app.get(route!(modules::index)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .missing("monitoring")
        .has_count("super_admin_menu", if cfg!(feature = "mcp") { 5 } else { 4 });
    app.get("/super-admin/monitor")
        .acting_as(&root)
        .await
        .assert_not_found();

    let entry = app::testing::audit_trail(&root, "feature", "monitor").await?[0].id;
    app.get(route!(http::index::<User>)?).acting_as(&root).await.assert_ok();
    app.get(route!(http::show::<User>, entry)?)
        .acting_as(&root)
        .header("accept-language", "de")
        .await
        .assert_ok()
        .assert_inertia()
        .component("vendor/audit/Show")
        .equals("entry.action_label", "Einstellung umgeschaltet");

    app.assert_database_has("monitor_issues", json!({ "message": "division by zero" }))
        .await;
    for migration in MIGRATIONS {
        app.assert_database_has("migrations", json!({ "migration": migration }))
            .await;
    }

    Ok(())
}
