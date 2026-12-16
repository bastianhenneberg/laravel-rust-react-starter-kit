//! The monitor in the super admin's area: its pages, its switch, its tools for MCP clients.

#![cfg(feature = "monitor")]

use app::http::handlers::super_admin::{modules, monitoring};
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::testing::{audit_trail, flashed};
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token, mcp_tools};
use laravel::db::{self, col, values};
use laravel::model::create;
#[cfg(feature = "mcp")]
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_audit::Actor;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{McpAction, Outcome};
use laravel_rust_monitor::http;
use laravel_rust_monitor::issue::IssueState;
use laravel_rust_permissions::HasPermissions;

/// The monitor's tools, which come with MCP.
#[cfg(feature = "mcp")]
const READING: [&str; 8] = [
    "monitoring_get",
    "monitor_overview",
    "monitor_issues_list",
    "monitor_issue_show",
    "monitor_slow_routes",
    "monitor_slow_queries",
    "monitor_jobs",
    "monitor_heartbeats",
];
#[cfg(feature = "mcp")]
const WRITING: [&str; 4] = [
    "monitoring_switch",
    "monitor_issue_resolve",
    "monitor_issue_reopen",
    "monitor_heartbeat_forget",
];

async fn super_admin() -> laravel::Result<User> {
    let sam = create!(User::factory().super_admin() { name: "Sam", locale: StoredLocale::stored("de") }).await?;
    #[cfg(feature = "mcp")]
    sam.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&sam).await?;

    Ok(sam)
}

async fn administrator() -> laravel::Result<User> {
    let ada = create!(User::factory() { name: "Ada" }).await?;
    ada.give_permission(&MANAGE_USERS).await?;
    #[cfg(feature = "mcp")]
    ada.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&ada).await?;

    Ok(ada)
}

/// Switches the monitor on, off until then: its pages and tools are there only while it records.
async fn recording() -> laravel::Result<()> {
    laravel_rust_monitor::activate().await
}

/// An open error group, as the monitor writes it when a request fails.
async fn failing(origin: &str) -> laravel::Result<i64> {
    let now = laravel::now().timestamp();
    let fingerprint = laravel_rust_support::random_token(64)?;
    db::table("monitor_issues")
        .insert_get_id(
            values! {
                kind: "request", fingerprint: fingerprint, exception_type: "std::io::Error",
                code_location: "src/http/handlers/users.rs:84", message: "order ? not found", method: "GET",
                origin: origin, occurrences: 3, first_seen_at: now, last_seen_at: now,
            },
            "id",
        )
        .await
}

/// A scheduled task's sign of life, as the scheduler reports it, such as of a task the schedule no longer has.
async fn task_sign_of_life(name: &str) -> laravel::Result<i64> {
    let now = laravel::now().timestamp();
    let fingerprint = laravel_rust_support::random_token(64)?;
    db::table("monitor_heartbeats")
        .insert_get_id(
            values! {
                kind: "task", fingerprint: fingerprint, name: name, expression: "0 3 * * *",
                last_seen_at: now, due_at: now,
            },
            "id",
        )
        .await
}

/// Whether the monitor still watches the sign of life `id`.
async fn is_watched(id: i64) -> laravel::Result<bool> {
    Ok(db::table("monitor_heartbeats").filter(col("id").eq(id)).count().await? == 1)
}

/// The group's state as stored; the package keeps its table to itself, so the test reads the two columns.
async fn state(group: i64) -> laravel::Result<IssueState> {
    let rows: Vec<(Option<Timestamp>, Option<i64>)> = db::table("monitor_issues")
        .select(["resolved_at", "resolved_by"])
        .filter(col("id").eq(group))
        .get()
        .await?;
    Ok(match rows.first() {
        Some((Some(at), by)) => IssueState::Resolved { at: *at, by: *by },
        _ => IssueState::Open,
    })
}

#[laravel::test]
async fn only_super_admins_find_the_monitor(app: Application) -> laravel::Result<()> {
    let group = failing("/orders").await?;
    let overview = route!(http::overview::<User>)?;
    let resolution = route!(http::resolve::<User>, group)?;

    // The super admin's area answers a guest as if it weren't there, as everyone else.
    app.get(&overview).await.assert_not_found();
    let ada = administrator().await?;
    app.get(&overview).acting_as(&ada).await.assert_not_found();
    app.post(&resolution).acting_as(&ada).await.assert_not_found();
    assert_eq!(state(group).await?, IssueState::Open);

    // Switched off, the monitor is gone for the super admin too, and its errors stay.
    let sam = super_admin().await?;
    app.get(&overview).acting_as(&sam).await.assert_not_found();
    app.post(&resolution).acting_as(&sam).await.assert_not_found();
    assert_eq!(state(group).await?, IssueState::Open);

    recording().await?;
    app.get(&overview)
        .acting_as(&sam)
        .await
        .assert_ok()
        .assert_inertia()
        .component("vendor/monitor/Overview")
        .equals("overview.open_issues", 1);

    Ok(())
}

#[laravel::test]
async fn a_super_admin_resolves_a_group_with_a_toast(app: Application) -> laravel::Result<()> {
    recording().await?;
    let sam = super_admin().await?;
    let group = failing("/orders").await?;
    let page = route!(http::issue::<User>, group)?;
    let resolution = route!(http::resolve::<User>, group)?;

    app.post(&resolution)
        .acting_as(&sam)
        .from(&page)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/monitor/Issue")
        .equals("state.status", "resolved")
        .flash(
            "toast",
            json!({ "type": "success", "message": "monitor.issue.resolved" }),
        );
    assert!(matches!(state(group).await?, IssueState::Resolved { by: Some(by), .. } if by == sam.id));

    app.delete(&resolution)
        .acting_as(&sam)
        .from(&page)
        .await
        .assert_redirect_to(&page);
    assert_eq!(state(group).await?, IssueState::Open);

    app.post(route!(http::resolve::<User>, group + 1)?)
        .acting_as(&sam)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_super_admin_switches_the_recording(app: Application) -> laravel::Result<()> {
    let switch = route!(monitoring::update)?;

    app.put(&switch)
        .json(json!({ "recording": true }))
        .await
        .assert_not_found();
    app.put(&switch)
        .acting_as(&administrator().await?)
        .json(json!({ "recording": true }))
        .await
        .assert_not_found();
    assert!(!laravel_rust_monitor::is_active().await?);

    let sam = super_admin().await?;
    for input in [json!({}), json!({ "recording": "ja" })] {
        app.put(&switch)
            .acting_as(&sam)
            .json(input)
            .await
            .assert_invalid(&["recording"]);
    }
    assert!(!laravel_rust_monitor::is_active().await?);

    let on = app.put(&switch).acting_as(&sam).form([("recording", "1")]).await;
    on.assert_redirect_to(&route!(modules::index)?);
    assert_eq!(
        flashed(&on, "toast"),
        Some(json!({ "type": "success", "message": "app.super_admin.monitoring.on" }))
    );

    app.get(route!(modules::index)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("monitoring.recording", true)
        .equals("monitoring.monitor", route!(http::overview::<User>)?);

    let off = app.put(&switch).acting_as(&sam).form([("recording", "0")]).await;
    assert_eq!(
        flashed(&off, "toast"),
        Some(json!({ "type": "success", "message": "app.super_admin.monitoring.off" }))
    );
    // The test remembers the switch as it read it first; a request reads it as stored.
    app.get(route!(modules::index)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("monitoring.recording", false);

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn only_a_super_admins_ticked_token_sees_the_monitor(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let ticked = mcp_token(&sam, &[Area::Profile, Area::SuperAdmin], false).await?;
    let reading = mcp_token(&sam, &[Area::SuperAdmin], true).await?;
    let everyday = mcp_token(&sam, &[Area::Profile], false).await?;
    let ada = administrator().await?;
    let admins = mcp_token(&ada, &[Area::Profile, Area::Users], false).await?;

    // Switched off, only the switch is there.
    let seen = mcp_tools(&app, &ticked).await;
    assert!(seen.iter().all(|tool| !tool.starts_with("monitor_")), "{seen:?}");
    assert!(seen.iter().any(|tool| tool == "monitoring_switch"), "{seen:?}");

    recording().await?;
    let seen = mcp_tools(&app, &ticked).await;
    for tool in READING.iter().chain(&WRITING) {
        assert!(seen.iter().any(|it| it == tool), "{tool}: {seen:?}");
    }
    let read_only = mcp_tools(&app, &reading).await;
    assert!(READING.iter().all(|tool| read_only.iter().any(|it| it == tool)));
    assert!(WRITING.iter().all(|tool| !read_only.iter().any(|it| it == tool)));
    for token in [&everyday, &admins] {
        let seen = mcp_tools(&app, token).await;
        assert!(seen.iter().all(|tool| !tool.starts_with("monitor")), "{seen:?}");
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::in_german)]
async fn the_right_is_checked_before_the_input(app: Application) -> laravel::Result<()> {
    recording().await?;
    let group = failing("/orders").await?;
    let mut sam = super_admin().await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
    let robot = create!(ServiceAccount::factory() { name: "Wartung", may_act_as_super_admin: true }).await?;
    let robots = mcp_token(&robot, &[Area::SuperAdmin], false).await?;
    let invalid = json!({ "id": "x", "period": "jahr", "recording": "ja", "page": 0 });

    // A service account reaches the area, but the monitor names a person who resolved a group, so it finds nothing.
    for tool in READING
        .iter()
        .chain(&WRITING)
        .filter(|tool| tool.starts_with("monitor_"))
    {
        let refused = mcp_call(&app, &robots, tool, invalid.clone()).await;
        assert_eq!(refused["isError"], json!(true), "{tool}");
        assert_eq!(
            refused["content"][0]["text"],
            json!("Nicht gefunden."),
            "{tool}: {refused}"
        );
    }

    // Without the super admin's right, no tool even reads the input.
    update!(sam { is_super_admin: false }).await?;
    for tool in READING.iter().chain(&WRITING) {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": invalid }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }

    assert_eq!(state(group).await?, IssueState::Open);
    assert!(laravel_rust_monitor::is_active().await?);
    let logged = McpAction::query().get().await?;
    assert!(
        logged.iter().all(|action| action.outcome == Outcome::Denied),
        "{logged:?}"
    );

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn a_super_admin_works_with_the_monitor_through_mcp(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
    let group = failing("/orders").await?;

    let invalid = mcp_call(&app, &token, "monitoring_switch", json!({})).await;
    assert_eq!(invalid["isError"], json!(true));
    assert!(invalid["structuredContent"]["errors"]["recording"][0].is_string());

    let switched = mcp_call(&app, &token, "monitoring_switch", json!({ "recording": true })).await;
    assert_eq!(
        switched["structuredContent"]["message"],
        json!("Monitor eingeschaltet.")
    );
    assert!(laravel_rust_monitor::is_active().await?);
    let asked = mcp_call(&app, &token, "monitoring_get", json!({})).await;
    assert_eq!(asked["structuredContent"], json!({ "recording": true }));

    let overview = mcp_call(&app, &token, "monitor_overview", json!({ "period": "week" })).await;
    assert_eq!(overview["structuredContent"]["open_issues"], json!(1));

    let resolved = mcp_call(&app, &token, "monitor_issue_resolve", json!({ "id": group })).await;
    assert_eq!(resolved["isError"], json!(false));
    assert!(matches!(state(group).await?, IssueState::Resolved { by: Some(by), .. } if by == sam.id));

    let listed = mcp(&app, &token, "tools/list", json!({})).await.json();
    let described = listed["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|tool| tool["name"] == "monitor_issue_resolve")
        .map(|tool| tool["description"].clone());
    assert_eq!(
        described,
        Some(json!(
            "Markiert eine Fehlergruppe als erledigt. Schlägt sie wieder fehl, ist sie wieder offen und kommt wieder per Mail."
        ))
    );

    let logged = McpAction::query().order_by(McpAction::id).get().await?;
    let outcomes: Vec<(&str, Outcome)> = logged
        .iter()
        .map(|action| (action.tool.as_str(), action.outcome))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("monitoring_switch", Outcome::Invalid),
            ("monitoring_switch", Outcome::Done),
            ("monitor_issue_resolve", Outcome::Done),
        ]
    );

    Ok(())
}

// A task the schedule no longer has stops being watched, on its page with a toast and through MCP, and the audit log
// names who did it and which sign of life each time; nobody else finds it, and one that isn't there is not found.
#[laravel::test(app = app::testing::working)]
async fn a_super_admin_stops_watching_a_sign_of_life(app: Application) -> laravel::Result<()> {
    recording().await?;
    let sam = super_admin().await?;
    let ada = administrator().await?;
    let gone = task_sign_of_life("export-alte-rechnungen").await?;
    let page = route!(http::heartbeats::<User>)?;
    let forget = route!(http::forget_heartbeat::<User>, gone)?;

    app.delete(&forget).await.assert_not_found();
    app.delete(&forget).acting_as(&ada).await.assert_not_found();
    app.delete(route!(http::forget_heartbeat::<User>, i64::MAX)?)
        .acting_as(&sam)
        .await
        .assert_not_found();
    assert!(is_watched(gone).await?);

    app.delete(&forget)
        .acting_as(&sam)
        .from(&page)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/monitor/Heartbeats")
        .flash(
            "toast",
            json!({ "type": "success", "message": "monitor.heartbeat.forgotten" }),
        );
    assert!(!is_watched(gone).await?);

    let on_the_page = audit_trail(&sam, "monitor_heartbeat", gone).await?;
    let [entry] = on_the_page.as_slice() else {
        panic!("{on_the_page:?}");
    };
    assert_eq!(entry.action, "monitoring.heartbeat_forgotten");
    assert!(
        matches!(entry.actor, Actor::Account { id, .. } if id == sam.id),
        "{:?}",
        entry.actor
    );
    assert_eq!(entry.subject.label, "export-alte-rechnungen");
    let removed: Vec<_> = entry
        .changes
        .iter()
        .map(|change| (change.field.as_str(), change.old.clone(), change.new.clone()))
        .collect();
    assert_eq!(
        removed,
        [
            ("kind", Some(json!("task")), None),
            ("name", Some(json!("export-alte-rechnungen")), None),
        ]
    );

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn a_super_admins_token_stops_watching_a_sign_of_life(app: Application) -> laravel::Result<()> {
    recording().await?;
    let sam = super_admin().await?;
    let renamed = task_sign_of_life("nachtbericht").await?;

    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
    let forgotten = mcp_call(&app, &token, "monitor_heartbeat_forget", json!({ "id": renamed })).await;
    assert_eq!(forgotten["isError"], json!(false), "{forgotten}");
    assert!(!is_watched(renamed).await?);

    let through_mcp = audit_trail(&sam, "monitor_heartbeat", renamed).await?;
    let [entry] = through_mcp.as_slice() else {
        panic!("{through_mcp:?}");
    };
    assert!(
        matches!(entry.actor, Actor::Token { id, .. } if id == sam.id),
        "{:?}",
        entry.actor
    );
    assert_eq!(entry.subject.label, "nachtbericht");

    Ok(())
}

// The bar of the developer tools asks for its traces with every page: the monitor leaves those requests out of its
// routes, as the package leaves out `/up`.
#[test]
fn the_developer_tools_requests_are_no_route_of_the_monitor() {
    let provider = format!("{:?}", app::monitor::provider());

    assert!(provider.contains(r#""/up", "/_devtools-routes/*""#), "{provider}");
}
