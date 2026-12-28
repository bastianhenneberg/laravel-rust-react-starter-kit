//! The audit log here: who reads it, what it records of users, service accounts and modules, and its MCP tools.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use app::audit::{ACTIONS, MODULE_SWITCHED};
use app::features::MailStatus;
use app::http::handlers::{profile, super_admin::modules, users};
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "notes")]
use app::models::Note;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::{StoredLocale, User};
use app::modules::fixture;
#[cfg(feature = "notes")]
use app::modules::notes::handlers::notes;
#[cfg(feature = "notes")]
use app::permissions::MANAGE_NOTES;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::permissions::{MANAGE_USERS, VIEW_AUDIT};
use app::testing::{SESSION_READ, audit_trail, count_queries, refuse_audit_entries};
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token, mcp_tools};
use laravel::db;
use laravel::lang;
use laravel::mail;
use laravel::model::{Model, create};
use laravel::testing::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_audit::mcp::{AuditHolder, CalledBy, Kind};
use laravel_rust_audit::{Action, Actor, AuditEntry, AuditTerm, AuditViewer, Auditable, http};
#[cfg(feature = "mcp")]
use laravel_rust_audit::{Subject, audit};
use laravel_rust_authentication::{ConfirmSignUp, MagicLink, Methods, SocialLogin, TwoFactor};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{Agent, McpArea};
#[cfg(feature = "monitor")]
use laravel_rust_monitor::heartbeat::HeartbeatKind;
#[cfg(all(feature = "mcp", feature = "tenancy"))]
use laravel_rust_multi_tenant::Tenant;
#[cfg(feature = "tenancy")]
use laravel_rust_multi_tenant::{TenantAction, TenantStatus};
use laravel_rust_permissions::{HasPermissions, Permission};

/// The log's tools, which come with MCP.
#[cfg(feature = "mcp")]
const TOOLS: [&str; 2] = ["audit_entries_list", "audit_entry_show"];

/// What the reader holds: the log, and MCP in a build with it.
const AUDITOR: &[Permission] = &[
    VIEW_AUDIT,
    #[cfg(feature = "mcp")]
    USE_MCP,
];

async fn auditor() -> laravel::Result<User> {
    let olga = create!(User::factory() { name: "Olga", locale: StoredLocale::stored("de") }).await?;
    for permission in AUDITOR {
        olga.give_permission(permission).await?;
    }

    Ok(olga)
}

async fn administrator() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([
                MANAGE_USERS,
                #[cfg(feature = "mcp")]
                USE_MCP,
            ])
            .with_second_factor() { name: "Ada" }
    )
    .await
}

async fn super_admin() -> laravel::Result<User> {
    User::factory().super_admin().with_second_factor().create().await
}

#[laravel::test]
async fn only_who_holds_the_right_reads_the_log(app: Application) -> laravel::Result<()> {
    let index = route!(http::index::<User>)?;
    let root = super_admin().await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let entry = audit_trail(&root, "user", bob.id).await?[0].id;
    let shown = route!(http::show::<User>, entry)?;

    app.get(&index).await.assert_redirect_to("/login");
    app.get(&shown).await.assert_redirect_to("/login");

    // Managing users is no right to read what was done to them.
    let ada = administrator().await?;
    app.get(&index).acting_as(&ada).await.assert_not_found();
    app.get(&shown).acting_as(&ada).await.assert_not_found();
    app.get(format!("{index}?from=gestern"))
        .acting_as(&ada)
        .await
        .assert_not_found();

    let olga = auditor().await?;
    app.get(&index)
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_inertia()
        .component("vendor/audit/Index");
    app.get(&shown)
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_inertia()
        .component("vendor/audit/Show");

    app.get(&index).acting_as(&root).await.assert_ok();

    Ok(())
}

// The super admins stay out of sight in the log as in the user list: an entry about one of them, or one they made,
// isn't there for a reader who doesn't see them.
#[laravel::test]
async fn the_log_names_no_super_admin_to_whom_the_user_list_hides_them(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    app.put(route!(users::update, bob.id)?)
        .acting_as(&root)
        .json(
            json!({ "name": "Robert", "email": "bob@example.com", "is_active": true, "roles": [], "permissions": [] }),
        )
        .await
        .assert_redirect();
    let olga = auditor().await?;

    let actions = |entries: Vec<AuditEntry>| -> Vec<String> { entries.into_iter().map(|entry| entry.action).collect() };
    assert_eq!(
        actions(audit_trail(&olga, "user", root.id).await?),
        Vec::<String>::new()
    );
    assert_eq!(
        actions(audit_trail(&olga, "user", bob.id).await?),
        [Action::CREATED.name()]
    );
    let about_root = audit_trail(&root, "user", root.id).await?[0].id;
    app.get(route!(http::show::<User>, about_root)?)
        .acting_as(&olga)
        .await
        .assert_not_found();

    // ...while another super admin sees them all.
    let sam = super_admin().await?;
    assert_ne!(actions(audit_trail(&sam, "user", root.id).await?), Vec::<String>::new());
    assert_eq!(
        actions(audit_trail(&sam, "user", bob.id).await?),
        [Action::UPDATED.name(), Action::CREATED.name()]
    );

    Ok(())
}

// A super admin's everyday token works as an administrator would, in the log too.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_super_admins_everyday_token_reads_of_no_other_super_admin(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    let sam = super_admin().await?;
    sam.give_permission(&USE_MCP).await?;
    let about_root = audit_trail(&sam, "user", root.id).await?[0].id;
    let subject = json!({ "subject": format!("user:{}", root.id) });

    let everyday = mcp_token(&sam, &[Area::Audit], false).await?;
    let listed = mcp_call(&app, &everyday, "audit_entries_list", subject.clone()).await;
    assert_eq!(listed["structuredContent"]["entries"], json!([]), "{listed}");
    let shown = mcp_call(&app, &everyday, "audit_entry_show", json!({ "id": about_root })).await;
    assert_eq!(shown["isError"], json!(true), "{shown}");

    let as_super_admin = mcp_token(&sam, &[Area::Audit, Area::SuperAdmin], false).await?;
    let listed = mcp_call(&app, &as_super_admin, "audit_entries_list", subject).await;
    assert_eq!(
        listed["structuredContent"]["entries"].as_array().map(Vec::len),
        Some(1),
        "{listed}"
    );

    Ok(())
}

// An agent has no abilities, so should the app ever let agents read the log, they'd see what a token without any area
// does.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn an_agent_reads_of_no_area_and_no_other_super_admin(_app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    let sam = app::mcp::Actor::User(Box::new(super_admin().await?));
    let agent = Agent::new("person");
    let by_agent = CalledBy::Agent(&agent);

    let hidden = sam.hidden_through(by_agent).await?;
    assert!(hidden.contains(&Subject::of(&root)), "{hidden:?}");
    let kinds = sam.hidden_kinds_through(by_agent);
    for (kind, _) in KINDS_OF_AREAS {
        assert!(kinds.contains(&Kind::named(kind)), "{kind}");
    }

    Ok(())
}

/// The kinds of the log's subjects with an area of their own, and that area.
#[cfg(feature = "mcp")]
const KINDS_OF_AREAS: &[(&str, Area)] = &[
    ("role", Area::Roles),
    ("service_account", Area::ServiceAccounts),
    #[cfg(feature = "notes")]
    ("note", Area::Notes),
    #[cfg(feature = "tenancy")]
    ("tenant", Area::Tenants),
    ("module", Area::SuperAdmin),
    ("feature", Area::SuperAdmin),
    ("monitor_heartbeat", Area::SuperAdmin),
];

// A token reads nothing through the log of an area it doesn't reach, of each kind that has one, and all of it once it
// does.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_token_reads_nothing_of_an_area_it_does_not_reach_through_the_log(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    sam.give_permission(&USE_MCP).await?;
    for (kind, _) in KINDS_OF_AREAS {
        audit(Action::UPDATED).on(Subject::named(kind, "7")).await?;
    }
    let audit_only = mcp_token(&sam, &[Area::Audit], false).await?;

    for (kind, area) in KINDS_OF_AREAS {
        let subject = json!({ "subject": format!("{kind}:7") });
        let hidden = mcp_call(&app, &audit_only, "audit_entries_list", subject.clone()).await;
        assert_eq!(hidden["structuredContent"]["entries"], json!([]), "{kind}: {hidden}");
        let reaching = mcp_token(&sam, &[Area::Audit, *area], false).await?;
        let listed = mcp_call(&app, &reaching, "audit_entries_list", subject).await;
        let entries = listed["structuredContent"]["entries"].clone();
        assert_eq!(entries.as_array().map(Vec::len), Some(1), "{kind}: {listed}");
        let shown = mcp_call(&app, &audit_only, "audit_entry_show", json!({ "id": entries[0]["id"] })).await;
        assert_eq!(shown["isError"], json!(true), "{kind}: {shown}");
    }

    Ok(())
}

// A token without the tenants' area, a super admin's as anyone's, reads nothing of the tenants through the log.
#[cfg(all(feature = "mcp", feature = "tenancy"))]
#[laravel::test]
async fn a_token_without_the_tenants_area_reads_nothing_of_them_through_the_log(
    app: Application,
) -> laravel::Result<()> {
    let sam = super_admin().await?;
    sam.give_permission(&USE_MCP).await?;
    let ben = super_admin().await?;
    ben.give_permission(&USE_MCP).await?;
    let _queue = laravel::queue::fake();
    app.post("/super-admin/tenants")
        .acting_as(&sam)
        .form([
            ("slug", "globex"),
            ("name", "Globex Secret Customer"),
            ("admin", "hank@globex.test"),
        ])
        .await
        .assert_redirect();
    let globex = Tenant::query()
        .filter(Tenant::slug.eq("globex"))
        .first_or_fail()
        .await?;
    let subject = json!({ "subject": format!("tenant:{}", globex.id) });

    for token in [
        mcp_token(&sam, &[Area::Audit], false).await?,
        mcp_token(&ben, &[Area::Audit, Area::SuperAdmin], false).await?,
    ] {
        let tools = mcp_tools(&app, &token).await;
        assert!(!tools.iter().any(|tool| tool.starts_with("tenant")), "{tools:?}");
        let listed = mcp_call(&app, &token, "audit_entries_list", subject.clone()).await;
        assert_eq!(listed["structuredContent"]["entries"], json!([]), "{listed}");
    }
    let caretaker = mcp_token(&ben, &[Area::Audit, Area::SuperAdmin, Area::Tenants], false).await?;
    let listed = mcp_call(&app, &caretaker, "audit_entries_list", subject).await;
    assert_eq!(
        listed["structuredContent"]["entries"].as_array().map(Vec::len),
        Some(1),
        "{listed}"
    );

    Ok(())
}

// After real changes of every kind, a token with only `audit` reads the entries about accounts alone.
#[cfg(all(feature = "mcp", feature = "notes", feature = "monitor", feature = "tenancy"))]
#[laravel::test]
async fn a_token_with_only_audit_reads_the_entries_about_accounts_alone(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    sam.give_permission(&USE_MCP).await?;
    let _queue = laravel::queue::fake();
    let everything = mcp_token(&sam, Area::ALL, false).await?;
    for (tool, arguments) in [
        ("roles_create", json!({ "name": "Sales", "permissions": [] })),
        ("service_accounts_create", json!({ "name": "Robot" })),
        ("notes_create", json!({ "title": "Secret note", "body": "x" })),
        ("modules_switch", json!({ "module": "notes", "enabled": false })),
        ("modules_switch", json!({ "module": "notes", "enabled": true })),
        ("theme_set", json!({ "theme": "blue" })),
        ("devtools_switch", json!({ "shown": false })),
        ("monitoring_switch", json!({ "recording": false })),
        (
            "tenant_create",
            json!({ "slug": "globex", "name": "Globex Secret Customer" }),
        ),
    ] {
        let answer = mcp_call(&app, &everything, tool, arguments).await;
        assert_ne!(answer["isError"], json!(true), "{tool}: {answer}");
    }

    let all = kinds_listed(&app, &everything).await;
    let audit_only = kinds_listed(&app, &mcp_token(&sam, &[Area::Audit], false).await?).await;

    assert_eq!(
        all,
        ["feature", "module", "note", "role", "service_account", "tenant", "user"]
            .map(String::from)
            .into(),
    );
    assert_eq!(audit_only, ["user".to_owned()].into());

    Ok(())
}

// However many notes the log holds, a token without their area reads it at the same cost.
#[cfg(all(feature = "mcp", feature = "notes"))]
#[laravel::test]
async fn a_token_without_the_notes_area_reads_the_log_at_one_cost_however_many_notes(
    app: Application,
) -> laravel::Result<()> {
    let sam = super_admin().await?;
    sam.give_permission(&USE_MCP).await?;
    let everything = mcp_token(&sam, Area::ALL, false).await?;
    let created = mcp_call(&app, &everything, "notes_create", json!({ "title": "n", "body": "x" })).await;
    assert_ne!(created["isError"], json!(true), "{created}");
    let audit_only = mcp_token(&sam, &[Area::Audit], false).await?;
    // A token's first call also writes down when it was used, and so does one a minute later: the many entries below
    // may take that long on a busy machine.
    app.freeze_time();
    listing_costs(&app, &audit_only).await;
    let with_one = listing_costs(&app, &audit_only).await;

    // Made by three people through tokens of their own, so a query per actor or per token would show too.
    let people: Vec<i64> = User::factory()
        .count(3)
        .create()
        .await?
        .iter()
        .map(|person| person.id)
        .collect();
    let (first, second, third) = (people[0], people[1], people[2]);
    db::query!(
        "INSERT INTO audit_entries SELECT (jsonb_populate_record(NULL::audit_entries, to_jsonb(entry)
            || jsonb_build_object('id', nextval(pg_get_serial_sequence('audit_entries', 'id')), 'subject_id', copy::text,
                'actor_id', (ARRAY[{first}, {second}, {third}])[1 + copy % 3], 'actor_label', 'Person ' || copy % 3,
                'token_id', 1000 + copy % 7, 'token_name', 'Token ' || copy % 7))).*
         FROM audit_entries entry, generate_series(2, 20000) copy WHERE entry.subject_type = 'note'"
    )
    .update()
    .await?;
    let with_many = listing_costs(&app, &audit_only).await;

    assert_eq!((with_one, with_many), (LISTING_QUERIES, LISTING_QUERIES));

    Ok(())
}

/// What listing the log through MCP costs a token, in queries, after checking it answered without notes.
#[cfg(all(feature = "mcp", feature = "notes"))]
async fn listing_costs(app: &Application, token: &str) -> usize {
    let queries = count_queries();
    let listed = mcp_call(app, token, "audit_entries_list", json!({})).await;
    let cost = queries.load(Ordering::SeqCst);
    let kinds = listed["structuredContent"]["entries"].as_array().map(|entries| {
        entries
            .iter()
            .map(|entry| entry["subject"]["kind"].clone())
            .collect::<Vec<_>>()
    });
    assert!(kinds.is_some_and(|kinds| !kinds.contains(&json!("note"))), "{listed}");
    cost
}

#[cfg(all(feature = "mcp", feature = "notes"))]
const LISTING_QUERIES: usize = 7;

/// The kinds of the entries a token lists.
#[cfg(all(feature = "mcp", feature = "notes", feature = "monitor", feature = "tenancy"))]
async fn kinds_listed(app: &Application, token: &str) -> std::collections::BTreeSet<String> {
    let listed = mcp_call(app, token, "audit_entries_list", json!({})).await;
    listed["structuredContent"]["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["subject"]["kind"].as_str().map(str::to_owned))
        .collect()
}

#[laravel::test]
async fn input_the_log_cannot_read_is_left_out_or_not_found(app: Application) -> laravel::Result<()> {
    let olga = auditor().await?;
    let index = route!(http::index::<User>)?;

    app.get(format!("{index}?from=gestern&action=erfunden&subject=x"))
        .acting_as(&olga)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("query.from", json!(null))
        .equals("query.subject", json!(null));
    app.get(format!("{index}/abc"))
        .acting_as(&olga)
        .await
        .assert_not_found();
    app.get(format!("{index}/999999"))
        .acting_as(&olga)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn changing_a_user_is_written_down_with_who_did_it(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let olga = auditor().await?;

    app.put(route!(users::update, bob.id)?)
        .acting_as(&ada)
        .header("x-request-id", "req-users-1")
        .json(
            json!({ "name": "Robert", "email": "bob@example.com", "is_active": true, "roles": [], "permissions": [] }),
        )
        .await
        .assert_redirect();

    let entries = audit_trail(&olga, "user", bob.id).await?;
    let changed = &entries[0];
    assert_eq!(changed.action, Action::UPDATED.name());
    assert_eq!(changed.subject.label, "Robert");
    assert_eq!(changed.actor, Actor::account(User::META.morph, ada.id, "Ada"));
    assert_eq!(changed.request_id.as_deref(), Some("req-users-1"));
    assert_eq!(changed.ip.as_deref(), Some("127.0.0.1"));
    let fields: Vec<&str> = changed.changes.iter().map(|change| change.field.as_str()).collect();
    assert_eq!(fields, ["name"]);
    assert_eq!(changed.changes[0].old, Some(json!("Bob")));
    assert_eq!(changed.changes[0].new, Some(json!("Robert")));
    assert_eq!(entries.last().map(|entry| entry.action.as_str()), Some("created"));

    Ok(())
}

#[laravel::test]
async fn switching_a_module_is_written_down_once(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;
    app::testing::with_fixture().await?;

    for _ in 0..2 {
        app.put(route!(modules::update, "fixture")?)
            .acting_as(&root)
            .json(json!({ "enabled": false }))
            .await
            .assert_redirect();
    }
    assert!(!fixture::MODULE.is_enabled().await?);

    let entries = audit_trail(&root, "module", "fixture").await?;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].action, MODULE_SWITCHED.name());
    assert_eq!(entries[0].subject.label, "Test module");
    assert_eq!(entries[0].changes[0].field, "enabled");
    assert_eq!(entries[0].changes[0].old, Some(json!(true)));
    assert_eq!(entries[0].changes[0].new, Some(json!(false)));

    Ok(())
}

#[laravel::test]
async fn a_change_at_the_console_is_the_consoles(app: Application) -> laravel::Result<()> {
    let ada = create!(User::factory() { name: "Ada", email: "ada@example.com" }).await?;

    app.command("super-admin ada@example.com").await.assert_successful();

    let root = super_admin().await?;
    let entries = audit_trail(&root, "user", ada.id).await?;
    assert_eq!(entries[0].changes[0].field, "is_super_admin");
    assert!(
        matches!(&entries[0].actor, Actor::Console { command: Some(command), .. } if command == "super-admin"),
        "{:?}",
        entries[0].actor
    );

    Ok(())
}

#[laravel::test]
async fn the_page_costs_the_same_however_many_entries(app: Application) -> laravel::Result<()> {
    let olga = auditor().await?;
    let index = route!(http::index::<User>)?;
    // The first request also stores each switch's default once.
    app.get(&index).acting_as(&olga).await.assert_ok();
    let mut counted = Vec::new();
    // Olga's account and her permissions, then four more accounts; then a full page, with entries of three people who
    // acted in the browser and through tokens of their own, so a query per actor or per token would show too.
    for (more, shown) in [(4, 1 + AUDITOR.len() + 4), (51, 50)] {
        for _ in 0..more {
            User::factory().create().await?;
        }
        if more == 51 {
            for (index, actor) in User::factory().count(3).create().await?.iter().enumerate() {
                let token = i64::try_from(index)? + 1000;
                db::query!(
                    "INSERT INTO audit_entries (occurred_at, action, subject_type, subject_id, subject_label,
                        actor_type, actor_id, actor_label, token_id, token_name, changes)
                    VALUES (now(), 'updated', 'user', {actor.id}, {actor.name}, 'user', {actor.id}, {actor.name},
                        {token}, 'Laptop', '[]'),
                        (now(), 'updated', 'user', {actor.id}, {actor.name}, 'user', {actor.id}, {actor.name},
                        NULL, NULL, '[]')"
                )
                .update()
                .await?;
            }
        }
        let queries = count_queries();
        app.get(&index)
            .acting_as(&olga)
            .await
            .assert_inertia()
            .has_count("entries", shown);
        counted.push(queries.load(Ordering::SeqCst));
    }

    assert_eq!(counted[0], counted[1], "{counted:?}");
    assert!(counted[1] <= 4 + SESSION_READ, "{counted:?} queries");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn only_a_ticked_token_of_a_reader_sees_the_tools(app: Application) -> laravel::Result<()> {
    let olga = auditor().await?;
    let ticked = mcp_token(&olga, &[Area::Profile, Area::Audit], true).await?;
    let everyday = mcp_token(&olga, &[Area::Profile], false).await?;
    let ada = administrator().await?;
    let robot = create!(ServiceAccount::factory() { name: "Wartung", may_act_as_super_admin: true }).await?;
    // Neither someone without the right nor a service account gets a token for the area.
    let _refused: laravel::Error = mcp_token(&ada, &[Area::Users, Area::Audit], false)
        .await
        .expect_err("Ada may not read the log");
    let _refused: laravel::Error = mcp_token(&robot, &[Area::SuperAdmin, Area::Audit], false)
        .await
        .expect_err("a service account reads no log");
    let admins = mcp_token(&ada, &[Area::Profile, Area::Users], false).await?;
    let robots = mcp_token(&robot, &[Area::SuperAdmin], false).await?;

    let seen = mcp_tools(&app, &ticked).await;
    assert!(TOOLS.iter().all(|tool| seen.iter().any(|it| it == tool)), "{seen:?}");
    for token in [&everyday, &admins, &robots] {
        let seen = mcp_tools(&app, token).await;
        assert!(seen.iter().all(|tool| !tool.starts_with("audit")), "{seen:?}");
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn the_right_is_checked_before_the_input(app: Application) -> laravel::Result<()> {
    let olga = auditor().await?;
    let token = mcp_token(&olga, &[Area::Audit], true).await?;
    let invalid = json!({ "id": "x", "from": 3 });

    let refused = mcp_call(&app, &token, "audit_entry_show", invalid.clone()).await;
    assert_eq!(refused["isError"], json!(true), "{refused}");

    olga.revoke_permission(&VIEW_AUDIT).await?;
    for tool in TOOLS {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": invalid }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_reader_works_with_the_log_through_mcp(app: Application) -> laravel::Result<()> {
    let olga = auditor().await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let token = mcp_token(&olga, &[Area::Audit], true).await?;

    let listed = mcp_call(
        &app,
        &token,
        "audit_entries_list",
        json!({ "subject": format!("user:{}", bob.id) }),
    )
    .await;
    let entries = &listed["structuredContent"]["entries"];
    assert_eq!(entries.as_array().map(Vec::len), Some(1), "{listed}");
    assert_eq!(entries[0]["action_label"], json!("Angelegt"));
    assert_eq!(entries[0]["subject"]["kind_label"], json!("Benutzer"));

    let id = entries[0]["id"].clone();
    let shown = mcp_call(&app, &token, "audit_entry_show", json!({ "id": id })).await;
    assert_eq!(shown["structuredContent"]["subject"]["label"], json!("Bob"), "{shown}");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn a_change_through_mcp_names_the_token(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;

    let saved = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Robert" }),
    )
    .await;
    assert_ne!(saved["isError"], json!(true), "{saved}");

    let root = super_admin().await?;
    let entries = audit_trail(&root, "user", bob.id).await?;
    assert!(
        matches!(
            &entries[0].actor,
            Actor::Token { kind, id, name, token_name, .. }
                if kind == "user" && *id == ada.id && name == "Ada" && token_name == "Laptop"
        ),
        "{:?}",
        entries[0].actor
    );

    Ok(())
}

// The package brings the German of its own actions and tools, and builds the rest from the names: `Is super admin` for
// `is_super_admin`.
#[test]
fn the_log_has_its_words_in_german_and_no_others() {
    let mut wanted: BTreeSet<String> = ACTIONS
        .iter()
        .map(|action| AuditTerm::Action(action.name()).english())
        .collect();
    let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
    // MCP's areas, each with its switch.
    #[cfg(feature = "mcp")]
    let areas: Vec<String> = Area::ALL.iter().map(|area| format!("area_{}", area.name())).collect();
    #[cfg(not(feature = "mcp"))]
    let areas: Vec<String> = Vec::new();
    for (kind, fields) in [
        (
            User::META.morph,
            owned(
                &[
                    User::audited().names(),
                    HOLDER_FIELDS.to_vec(),
                    SECOND_FACTOR_FIELDS.to_vec(),
                ]
                .concat(),
            ),
        ),
        #[cfg(feature = "mcp")]
        (
            ServiceAccount::META.morph,
            owned(&[ServiceAccount::audited().names(), HOLDER_FIELDS.to_vec()].concat()),
        ),
        ("module", owned(&["enabled"])),
        // The log's own switch, `audit:enable` and `audit:disable`, the installation's settings, MCP's switches and the
        // sign-in settings.
        (
            "feature",
            owned(&[&["active", "theme"], SIGN_IN_SETTINGS].concat())
                .into_iter()
                .chain(areas)
                .collect(),
        ),
        ("role", owned(&["name", "permissions"])),
        #[cfg(feature = "notes")]
        (Note::META.morph, owned(&Note::audited().names())),
        // A sign of life the monitor stops watching.
        #[cfg(feature = "monitor")]
        ("monitor_heartbeat", owned(&["kind", "name"])),
    ] {
        wanted.insert(AuditTerm::Kind(kind).english());
        wanted.extend(fields.iter().map(|field| AuditTerm::Field { kind, field }.english()));
    }
    // ...what the tenants' console does to a tenant: its status, its domains and the modules it has.
    #[cfg(feature = "tenancy")]
    wanted.extend(tenant_words());
    // ...the address an administrator tried.
    wanted.insert(AuditTerm::Kind("address").english());
    // ...and what the packages' entries note besides their changes.
    wanted.extend(
        [
            #[cfg(feature = "mcp")]
            "mcp_access_id",
            #[cfg(feature = "mcp")]
            "mcp_access_ids",
            #[cfg(feature = "oauth")]
            "mcp_agent_id",
            #[cfg(feature = "oauth")]
            "oauth_client_id",
            "ended_sessions",
        ]
        .map(|name| AuditTerm::Context(name).english()),
    );

    let known: BTreeSet<String> = ["lang", "lang-server/app", "lang-server/audit"]
        .into_iter()
        .flat_map(german_texts)
        .collect();
    let missing: Vec<&String> = wanted.difference(&known).collect();
    assert!(missing.is_empty(), "lang-server/audit/de.json lacks {missing:?}");
    no_word_nothing_writes(&wanted);
}

/// Every build has the words of every part, for the entries a build with more of them wrote: only a build with all of
/// them, as `cargo test --features tenancy` and CI's job Rust (tenants), can tell a word nothing writes.
#[cfg(all(
    feature = "mcp",
    feature = "monitor",
    feature = "notes",
    feature = "oauth",
    feature = "tenancy"
))]
fn no_word_nothing_writes(wanted: &BTreeSet<String>) {
    let unused: Vec<String> = german_texts("lang-server/audit")
        .into_iter()
        .filter(|word| !wanted.contains(word))
        .collect();
    assert!(unused.is_empty(), "lang-server/audit/de.json has {unused:?}");
}

#[cfg(not(all(
    feature = "mcp",
    feature = "monitor",
    feature = "notes",
    feature = "oauth",
    feature = "tenancy"
)))]
fn no_word_nothing_writes(_: &BTreeSet<String>) {}

/// The English of every text in `<folder>/de.json`.
fn german_texts(folder: &str) -> Vec<String> {
    let path = format!("{}/{folder}/de.json", env!("CARGO_MANIFEST_DIR"));
    let texts: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    texts.into_keys().collect()
}

// Some columns are named like something else the app says, and a value of a few choices is kept by its name.
#[laravel::test]
async fn the_log_says_columns_and_choices_in_the_readers_words(app: Application) -> laravel::Result<()> {
    let olga = auditor().await?;
    let said = async |language: &str, term: AuditTerm<'_>| {
        app.scope(async || {
            lang::set_locale(language);
            AuditViewer::translate(&olga, term)
        })
        .await
    };

    for (kind, field, english, german) in [
        ("feature", "active", "Status", "Status"),
        ("feature", "social_github", "Sign-in with GitHub", "Anmelden mit GitHub"),
        ("feature", "social_acme", "Sign-in with acme", "Anmelden mit acme"),
        ("note", "created_by", "Written by", "Geschrieben von"),
        ("tenant", "notes", "Notes module", "Modul Notizen"),
        ("user", "email", "Email address", "E-Mail-Adresse"),
        ("user", "is_super_admin", "Super admin", "Super-Admin"),
    ] {
        let term = AuditTerm::Field { kind, field };
        assert_eq!(said("en", term).await, english);
        assert_eq!(said("de", term).await, german);
    }

    let known: BTreeSet<String> = ["lang", "lang-server/app"].into_iter().flat_map(german_texts).collect();
    for (kind, field, value) in choices() {
        let term = AuditTerm::Value {
            kind,
            field,
            value: &value,
        };
        let english = said("en", term).await;

        assert_ne!(english, value, "{kind}.{field} has no words for {value}");
        assert!(known.contains(&english), "{english} has no German");
    }

    Ok(())
}

/// Every value the log keeps by its name, with the kind and the column it stands in.
fn choices() -> Vec<(&'static str, &'static str, String)> {
    let named = |choice: serde_json::Value| choice.as_str().unwrap_or_default().to_owned();
    let mut choices = Vec::new();
    choices.extend(
        [TwoFactor::Off, TwoFactor::Optional, TwoFactor::Required]
            .map(|choice| ("feature", "two_factor", named(json!(choice)))),
    );
    choices.extend(
        [MagicLink::Off, MagicLink::WithSecondFactor, MagicLink::Everyone]
            .map(|choice| ("feature", "magic_link", named(json!(choice)))),
    );
    choices.extend(
        [SocialLogin::Off, SocialLogin::WithSecondFactor, SocialLogin::Trusted]
            .map(|choice| ("feature", "social_google", named(json!(choice)))),
    );
    #[cfg(feature = "mcp")]
    choices.extend(token_choices());
    #[cfg(feature = "monitor")]
    choices.extend(
        [HeartbeatKind::Scheduler, HeartbeatKind::Queue, HeartbeatKind::Task]
            .map(|kind| ("monitor_heartbeat", "kind", named(json!(kind)))),
    );
    #[cfg(feature = "tenancy")]
    choices.extend(tenant_choices());

    choices
}

/// What a reset of an account's second factor took away.
const SECOND_FACTOR_FIELDS: &[&str] = &["authenticator_app", "passkeys"];

/// The sign-in settings as the log names them.
const SIGN_IN_SETTINGS: &[&str] = &[
    "registration",
    "email_verification",
    "reset_by_mail",
    "two_factor",
    "managers_need_second_factor",
    "magic_link",
    "magic_link_minutes",
    "new_device_mail",
    "passkeys",
];

/// What the packages' events write on an account: its roles and permissions, and with MCP its tokens and with OAuth its
/// agents.
const HOLDER_FIELDS: &[&str] = &[
    "roles",
    "direct_permissions",
    #[cfg(feature = "mcp")]
    "mcp_access",
    #[cfg(feature = "mcp")]
    "mcp_access_areas",
    #[cfg(feature = "mcp")]
    "mcp_access_may_write",
    #[cfg(feature = "mcp")]
    "mcp_access_expires_at",
    #[cfg(feature = "oauth")]
    "mcp_agent",
    #[cfg(feature = "oauth")]
    "mcp_agent_areas",
    #[cfg(feature = "oauth")]
    "mcp_agent_may_write",
    #[cfg(feature = "oauth")]
    "mcp_agent_ends_at",
    #[cfg(feature = "oauth")]
    "mcp_agent_ended_because",
    #[cfg(feature = "oauth")]
    "oauth_client",
];

/// Whether a token or, with OAuth, an agent may change, kept as `yes` and `no`, and why an agent ended, on either kind
/// of account.
#[cfg(feature = "mcp")]
fn token_choices() -> Vec<(&'static str, &'static str, String)> {
    let mut choices = Vec::new();
    for kind in ["user", "service_account"] {
        for answer in ["yes", "no"] {
            choices.push((kind, "mcp_access_may_write", answer.to_owned()));
            #[cfg(feature = "oauth")]
            choices.push((kind, "mcp_agent_may_write", answer.to_owned()));
        }
        #[cfg(feature = "oauth")]
        choices.extend(
            AGENT_ENDINGS
                .iter()
                .map(|&ending| (kind, "mcp_agent_ended_because", ending.to_owned())),
        );
    }

    choices
}

/// Why an agent was disconnected, kept by its name.
#[cfg(feature = "oauth")]
const AGENT_ENDINGS: &[&str] = &[
    "revoked",
    "client_asked",
    "token_revoked",
    "reused",
    "client_removed",
    "secret_rotated",
    "holder_deleted",
    "credentials_changed",
];

const CHOSEN: &str = "a-long-chosen-password";

/// Opens sign-ups as the authentication package stores its settings: opening them needs a confirmed super admin.
async fn open_registration(app: &Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    app.scope(Methods::current).await?;
    db::table("features")
        .filter(db::col("name").eq("authentication_methods"))
        .update(db::values! { value: json!({ "registration": true }).to_string() })
        .await?;

    Ok(())
}

/// The token in the fragment of the link in the last confirmation mail.
fn sign_up_token(mail: &mail::MailFake) -> String {
    let queued = mail.queued::<ConfirmSignUp>();
    let text = queued.last().and_then(|queued| queued.text()).unwrap_or_default();

    text.split_whitespace()
        .find_map(|word| word.split_once("/register/confirmation#token="))
        .map_or_default(|(_, token)| token.to_owned())
}

#[laravel::test(app = app::testing::working)]
async fn a_confirmed_sign_up_is_written_down_as_a_guests(app: Application) -> laravel::Result<()> {
    open_registration(&app).await?;
    let mail = mail::fake();

    app.post("/register")
        .json(json!({ "name": "Grace", "email": "grace@example.com", "password": CHOSEN, "password_confirmation": CHOSEN }))
        .await
        .assert_status(202);
    app.put("/register/confirmation")
        .json(json!({ "token": "falsch", "password": CHOSEN }))
        .await
        .assert_status(422);
    let root = super_admin().await?;

    app.put("/register/confirmation")
        .json(json!({ "token": sign_up_token(&mail), "password": CHOSEN }))
        .await
        .assert_no_content();

    let grace = User::query()
        .filter(User::email.eq("grace@example.com"))
        .first()
        .await?;
    let grace = grace.ok_or_else(|| laravel::abort(500))?;
    let entries = audit_trail(&root, "user", grace.id).await?;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].action, Action::CREATED.name());
    assert_eq!(entries[0].actor, Actor::Guest);
    let field = |name| entries[0].changes.iter().find(|change| change.field == name);
    assert_eq!(
        field("name").and_then(|change| change.new.clone()),
        Some(json!("Grace"))
    );
    assert!(field("password").is_some_and(|change| change.masked && change.new.is_none()));

    Ok(())
}

/// A write by query on accounts or service accounts, raw SQL or the query builder, fires no model event, so the code
/// doing it writes its own entry: as many `audit::` calls in a file as such writes.
#[test]
fn every_write_to_accounts_by_query_is_written_down() {
    fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    fn writes_accounts(statement: &str) -> bool {
        let sql = statement.to_uppercase();
        let by_sql = [
            "UPDATE USERS",
            "DELETE FROM USERS",
            "UPDATE SERVICE_ACCOUNTS",
            "DELETE FROM SERVICE_ACCOUNTS",
        ]
        .iter()
        .any(|write| sql.contains(write));
        let by_builder = [
            "User::query()",
            "ServiceAccount::query()",
            "table(\"users\")",
            "table(\"service_accounts\")",
        ]
        .iter()
        .any(|query| statement.contains(query))
            && ["update!(", ".update(", ".delete("]
                .iter()
                .any(|write| statement.contains(write));

        by_sql || by_builder
    }

    // The browser's language for mail changes on every sign-in and stays out of the log, like the remembered device,
    // and so does the mark of changed credentials: the new password, reset second factor or ended sessions it marks
    // are in the sign-in log already.
    fn is_left_out(statement: &str) -> bool {
        statement.contains("{ mail_locale }") || statement.contains("SET credentials_changed_at")
    }

    let mut files = Vec::new();
    sources(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    // Each write by query in a file needs an entry of its own, written by an `audit::` call beside it.
    let writing: Vec<_> = files
        .iter()
        .filter_map(|path| Some((path, std::fs::read_to_string(path).ok()?)))
        .map(|(path, code)| {
            let writes = code
                .split(';')
                .filter(|statement| writes_accounts(statement) && !is_left_out(statement))
                .count();
            let entries = code
                .lines()
                .map(str::trim_start)
                .filter(|line| !line.starts_with("use ") && !line.starts_with("//"))
                .map(|line| line.matches("audit::").count())
                .sum::<usize>();
            (path, writes, entries)
        })
        .filter(|(_, writes, _)| *writes > 0)
        .collect();

    assert_eq!(writing.len(), 1, "the email change writes by query");
    for (path, writes, entries) in writing {
        assert!(
            entries >= writes,
            "{} writes accounts {writes} times by query, with {entries} entries",
            path.display()
        );
    }
}

/// The words of the tenants' console's entries: its actions, a tenant, its status, domains and modules.
#[cfg(feature = "tenancy")]
fn tenant_words() -> Vec<String> {
    let mut words = vec![AuditTerm::Kind("tenant").english()];
    words.extend(TenantAction::ALL.map(|action| AuditTerm::Action(action.name()).english()));
    words.extend(
        ["status", "domain", "primary_domain"]
            .into_iter()
            .chain(tenants_modules())
            .map(|field| AuditTerm::Field { kind: "tenant", field }.english()),
    );

    words
}

/// The modules a tenant can have: the test's own never reaches a tenant's console.
#[cfg(feature = "tenancy")]
fn tenants_modules() -> impl Iterator<Item = &'static str> {
    app::modules::ALL
        .iter()
        .map(|module| module.name)
        .filter(|&name| name != fixture::MODULE.name)
}

/// A tenant's status and whether it has a module, kept by their names.
#[cfg(feature = "tenancy")]
fn tenant_choices() -> Vec<(&'static str, &'static str, String)> {
    let named = |choice: serde_json::Value| choice.as_str().unwrap_or_default().to_owned();
    let mut choices = Vec::new();
    choices.extend(
        [
            TenantStatus::Active,
            TenantStatus::Suspended,
            TenantStatus::Provisioning,
            TenantStatus::Deleting,
        ]
        .map(|status| ("tenant", "status", named(json!(status)))),
    );
    choices
        .extend(tenants_modules().flat_map(|module| ["on", "off"].map(|value| ("tenant", module, value.to_owned()))));

    choices
}

// Each of these changes and its entry are one transaction: with the log refusing, the change is undone.
#[laravel::test]
async fn a_change_of_ones_own_profile_never_stays_without_its_entry(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let anna = create!(
        User::factory() { name: "Anna", email: "anna@example.com", locale: StoredLocale::stored("de") }
    )
    .await?;
    let sudo = common::with_sudo(&app, &anna, "password").await;
    let before = as_stored(&anna).await?;
    refuse_audit_entries().await?;

    for (path, form) in [
        (
            route!(profile::update)?,
            vec![("name", "Berta"), ("email", "anna@example.com")],
        ),
        (
            route!(profile::update)?,
            vec![("name", "Berta"), ("email", "berta@example.com")],
        ),
        (route!(profile::locale::update)?, vec![("locale", "en")]),
        (route!(profile::appearance::update)?, vec![("appearance", "dark")]),
    ] {
        app.put(&path)
            .with_cookies_from(&sudo)
            .acting_as(&anna)
            .form(form)
            .await
            .assert_status(500);

        assert_eq!(as_stored(&anna).await?, before, "{path}");
    }

    Ok(())
}

// With email verification in effect the new address waits for its link, a write of its own.
#[laravel::test(app = app::testing::working)]
async fn an_address_never_waits_without_its_entry(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    MailStatus::passed_test().await?;
    Methods::current()
        .await?
        .with_password_reset(true)
        .with_email_verification(true)
        .save_without_sudo()
        .await?;
    let anna = create!(User::factory() { name: "Anna", email: "anna@example.com" }).await?;
    let sudo = common::with_sudo(&app, &anna, "password").await;
    let before = as_stored(&anna).await?;
    refuse_audit_entries().await?;

    app.put(route!(profile::update)?)
        .with_cookies_from(&sudo)
        .acting_as(&anna)
        .form([("name", "Berta"), ("email", "berta@example.com")])
        .await
        .assert_status(500);

    assert_eq!(as_stored(&anna).await?, before);

    Ok(())
}

async fn as_stored(user: &User) -> laravel::Result<String> {
    let user = app::testing::fresh(user).await?;

    Ok(format!(
        "{} {:?} {:?} {:?}",
        user.name, user.pending_email, user.locale, user.appearance
    ))
}

#[cfg(feature = "notes")]
#[laravel::test]
async fn a_change_of_a_note_never_stays_without_its_entry(app: Application) -> laravel::Result<()> {
    app::testing::with_notes().await?;
    let ada = User::factory().create().await?;
    ada.give_permission(&MANAGE_NOTES).await?;
    let note = create!(Note::factory() { title: "Einkauf" }).await?;
    refuse_audit_entries().await?;

    let written = [("title", "Neu")];
    let created = app.post(route!(notes::store)?).acting_as(&ada).form(written).await;
    let changed = app
        .put(route!(notes::update, &note)?)
        .acting_as(&ada)
        .form(written)
        .await;
    let deleted = app.delete(route!(notes::destroy, &note)?).acting_as(&ada).await;

    for response in [created, changed, deleted] {
        response.assert_status(500);
    }
    assert_eq!(Note::query().count().await?, 1);
    app.assert_database_has("notes", json!({ "id": note.id, "title": "Einkauf" }))
        .await;

    Ok(())
}
