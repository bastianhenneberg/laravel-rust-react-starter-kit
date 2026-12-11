//! The installation's settings in the audit log: whoever changes the theme, the developer tools or the monitor's
//! recording, in the browser or through MCP, leaves one entry per real change; whoever may not leaves none.

#[cfg(feature = "monitor")]
use app::audit::MONITORING_SWITCHED;
use app::audit::{DEVTOOLS_SWITCHED, THEME_CHOSEN};
#[cfg(feature = "monitor")]
use app::http::handlers::super_admin::monitoring;
use app::http::handlers::super_admin::{devtools, theme};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use app::testing::{audit_trail, with_second_factor};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_audit::{Actor, AuditEntry, AuditTerm, AuditViewer};
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

/// One setting: where the browser changes it, the MCP tool that does too, and how its entry reads.
struct Setting {
    route: String,
    field: &'static str,
    /// What the browser sends, then MCP: each a real change from the value before.
    browser: Value,
    #[cfg(feature = "mcp")]
    mcp: (&'static str, Value),
    feature: &'static str,
    action: &'static str,
    label: &'static str,
    /// The value before the browser's change, after it and after the MCP tool's.
    values: [Value; 3],
}

fn settings() -> laravel::Result<Vec<Setting>> {
    Ok(vec![
        Setting {
            route: route!(theme::update)?,
            field: "theme",
            browser: json!({ "theme": "warm" }),
            #[cfg(feature = "mcp")]
            mcp: ("theme_set", json!({ "theme": "blue" })),
            feature: "theme",
            action: THEME_CHOSEN.name(),
            label: "Theme",
            values: [json!("standard"), json!("warm"), json!("blue")],
        },
        Setting {
            route: route!(devtools::update)?,
            field: "active",
            browser: json!({ "shown": false }),
            #[cfg(feature = "mcp")]
            mcp: ("devtools_switch", json!({ "shown": true })),
            feature: "devtools",
            action: DEVTOOLS_SWITCHED.name(),
            label: "Entwickler-Werkzeuge",
            values: [json!(true), json!(false), json!(true)],
        },
        #[cfg(feature = "monitor")]
        Setting {
            route: route!(monitoring::update)?,
            field: "active",
            browser: json!({ "recording": true }),
            #[cfg(feature = "mcp")]
            mcp: ("monitoring_switch", json!({ "recording": false })),
            feature: "monitor",
            action: MONITORING_SWITCHED.name(),
            label: "Monitor",
            values: [json!(false), json!(true), json!(false)],
        },
    ])
}

/// A super admin who speaks English, in an installation that speaks German: the entries name the settings in German.
async fn super_admin() -> laravel::Result<User> {
    let sam = create!(User::factory().super_admin() { name: "Sam", locale: StoredLocale::stored("en") }).await?;
    with_second_factor(&sam).await?;
    #[cfg(feature = "mcp")]
    sam.give_permission(&USE_MCP).await?;

    Ok(sam)
}

#[laravel::test(app = app::testing::working)]
async fn whoever_may_not_change_a_setting_leaves_no_entry(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    with_second_factor(&admin).await?;
    let sam = super_admin().await?;

    for setting in settings()? {
        app.put(&setting.route)
            .json(setting.browser.clone())
            .await
            .assert_not_found();
        app.put(&setting.route)
            .acting_as(&admin)
            .json(setting.browser.clone())
            .await
            .assert_not_found();
        app.put(&setting.route)
            .acting_as(&sam)
            .json(json!({}))
            .await
            .assert_status(422);

        assert_eq!(
            audit_trail(&sam, "feature", setting.feature).await?,
            [],
            "{}",
            setting.feature
        );
    }

    Ok(())
}

#[laravel::test(app = app::testing::working_in_german)]
async fn each_real_change_of_a_setting_is_written_down_once(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;

    for setting in settings()? {
        change_twice_in_the_browser(&app, &sam, &setting).await;

        let entries = audit_trail(&sam, "feature", setting.feature).await?;
        assert_eq!(entries.len(), 1, "{}: {entries:?}", setting.feature);
        assert_written_in_the_browser(&entries[0], &sam, &setting);
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working_in_german)]
async fn each_real_change_through_a_token_is_written_down_once(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;

    for setting in settings()? {
        change_twice_in_the_browser(&app, &sam, &setting).await;
        for _ in 0..2 {
            let answer = mcp_call(&app, &token, setting.mcp.0, setting.mcp.1.clone()).await;
            assert_ne!(answer["isError"], json!(true), "{answer}");
        }

        let entries = audit_trail(&sam, "feature", setting.feature).await?;
        assert_eq!(entries.len(), 2, "{}: {entries:?}", setting.feature);
        let [by_token, in_browser] = [&entries[0], &entries[1]];
        let [_, browser, mcp] = &setting.values;

        assert_written_in_the_browser(in_browser, &sam, &setting);
        assert_eq!(by_token.action, setting.action);
        assert!(
            matches!(&by_token.actor, Actor::Token { id, .. } if *id == sam.id),
            "{:?}",
            by_token.actor
        );
        assert_eq!(by_token.changes[0].old.as_ref(), Some(browser));
        assert_eq!(by_token.changes[0].new.as_ref(), Some(mcp));
    }

    Ok(())
}

/// Changes `setting` in the browser, then sends the same again, which changes nothing.
async fn change_twice_in_the_browser(app: &Application, sam: &User, setting: &Setting) {
    for _ in 0..2 {
        app.put(&setting.route)
            .acting_as(sam)
            .header("x-request-id", "req-setting-1")
            .json(setting.browser.clone())
            .await
            .assert_redirect();
    }
}

fn assert_written_in_the_browser(entry: &AuditEntry, sam: &User, setting: &Setting) {
    let [before, browser, _] = &setting.values;

    assert_eq!(entry.action, setting.action);
    assert_eq!(entry.subject.label, setting.label);
    assert_eq!(entry.request_id.as_deref(), Some("req-setting-1"));
    assert!(
        matches!(&entry.actor, Actor::Account { id, .. } if *id == sam.id),
        "{:?}",
        entry.actor
    );
    assert_eq!(entry.changes.len(), 1);
    assert_eq!(entry.changes[0].field, setting.field);
    assert_eq!(entry.changes[0].old.as_ref(), Some(before));
    assert_eq!(entry.changes[0].new.as_ref(), Some(browser));
}

// The blue theme was stored as "blau" before it got its English name, and the log keeps what it wrote then: such an
// entry still reads as the blue theme, not as the raw word.
#[laravel::test]
async fn an_entry_from_before_the_rename_reads_as_the_blue_theme(_app: Application) -> laravel::Result<()> {
    let reader = User::factory().create().await?;
    let read = |value| {
        reader.translate(AuditTerm::Value {
            kind: "feature",
            field: "theme",
            value,
        })
    };

    assert_eq!(read("blau"), read("blue"));
    assert_ne!(read("blue"), "blue");

    Ok(())
}
