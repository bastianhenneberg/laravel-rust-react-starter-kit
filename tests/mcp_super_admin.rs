#![cfg(feature = "mcp")]

use app::features::{Devtools, MailStatus, Theme};
use app::mail::TestMail;
use app::mcp::{Actor, Area};
use app::models::{StoredLocale, User};
use app::modules::{self, fixture};
use app::permissions::{MANAGE_USERS, USE_MCP};
use laravel_rust_authentication::{LinkLifetime, Methods};
use std::sync::atomic::Ordering;

use app::testing::{Agents, count_queries, fresh, mcp, mcp_by_agent, mcp_call, mcp_token, mcp_tools};
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Agent, McpAction, McpHolder, Outcome, Reach, entrance_routes};
use laravel_rust_permissions::HasPermissions;

const TOOLS: [&str; 10] = [
    "modules_list",
    "modules_switch",
    "devtools_get",
    "devtools_switch",
    "theme_get",
    "theme_set",
    "authentication_get",
    "authentication_update",
    "test_mail_send",
    "mcp_settings_get",
];

async fn super_admin(locale: &str) -> laravel::Result<User> {
    create!(
        User::factory()
            .super_admin()
            .with_permissions([USE_MCP])
            .with_second_factor() { name: "Sam", locale: StoredLocale::stored(locale) }
    )
    .await
}

/// A token of `user` that reaches the super admin's area.
async fn whole(user: &User) -> laravel::Result<String> {
    mcp_token(user, &[Area::Profile, Area::SuperAdmin], false).await
}

fn outcomes(log: &[McpAction]) -> Vec<(&str, Outcome)> {
    log.iter()
        .map(|action| (action.tool.as_str(), action.outcome))
        .collect()
}

async fn log() -> laravel::Result<Vec<McpAction>> {
    McpAction::query().order_by(McpAction::id).get().await
}

#[laravel::test]
async fn only_a_super_admins_ticked_token_sees_the_tools(app: Application) -> laravel::Result<()> {
    #[cfg(feature = "monitor")]
    laravel_rust_monitor::activate().await?;
    let sam = super_admin("de").await?;
    let everyday = mcp_token(&sam, &[Area::Profile], false).await?;
    let reading = mcp_token(&sam, &[Area::SuperAdmin], true).await?;
    let admin = create!(User::factory() { name: "Ada" }).await?;
    admin.give_permission(&USE_MCP).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let admins = mcp_token(&admin, &[Area::Profile, Area::Users], false).await?;

    let theirs = mcp_tools(&app, &whole(&sam).await?).await;
    assert!(
        TOOLS.iter().all(|tool| theirs.iter().any(|seen| seen == tool)),
        "{theirs:?}"
    );
    assert_eq!(
        mcp_tools(&app, &reading).await,
        [
            "modules_list",
            "theme_get",
            "authentication_get",
            "mcp_settings_get",
            #[cfg(feature = "monitor")]
            "monitoring_get",
            #[cfg(feature = "monitor")]
            "monitor_overview",
            #[cfg(feature = "monitor")]
            "monitor_issues_list",
            #[cfg(feature = "monitor")]
            "monitor_issue_show",
            #[cfg(feature = "monitor")]
            "monitor_slow_routes",
            #[cfg(feature = "monitor")]
            "monitor_slow_queries",
            #[cfg(feature = "monitor")]
            "monitor_jobs",
            #[cfg(feature = "monitor")]
            "monitor_heartbeats",
            "devtools_get"
        ]
    );
    for token in [&everyday, &admins] {
        let seen = mcp_tools(&app, token).await;
        assert!(TOOLS.iter().all(|tool| !seen.iter().any(|it| it == tool)), "{seen:?}");
    }

    Ok(())
}

fn with_agents() -> Application {
    app::testing::with_web_routes(|route| entrance_routes::<Agents>(route, Agents::PATH))
}

// An agent brings no token anyone ticked an area for, whoever it acts as.
#[laravel::test(app = with_agents)]
async fn an_agent_of_a_super_admin_reaches_only_everyday_areas(app: Application) -> laravel::Result<()> {
    let sam = super_admin("en").await?;
    let actor = Actor::User(Box::new(sam.clone()));
    let agent = Agent::new("person");
    for area in [Area::Profile, Area::Users, Area::Roles, Area::ServiceAccounts] {
        assert!(actor.may_reach(area, Reach::Agent(&agent)).await?, "{area:?}");
    }
    for area in [
        Area::SuperAdmin,
        Area::Mcp,
        Area::Audit,
        #[cfg(feature = "tenancy")]
        Area::Tenants,
    ] {
        assert!(actor.may_reach(area, Reach::Granting).await?, "{area:?}");
        assert!(!actor.may_reach(area, Reach::Agent(&agent)).await?, "{area:?}");
    }

    let before = Theme::current().await?;
    let set = json!({ "name": "theme_set", "arguments": { "theme": "blue" } });
    let refused = mcp_by_agent(&app, &sam, "tools/call", set).await.json();
    assert_eq!(refused["error"]["message"], "Unknown tool: theme_set", "{refused}");
    assert_eq!(Theme::current().await?, before);

    Ok(())
}

// Within the areas it reaches, the agent of a super admin works as an administrator's would.
#[laravel::test(app = with_agents)]
async fn an_agent_never_acts_as_a_super_admin(app: Application) -> laravel::Result<()> {
    let sam = super_admin("en").await?;
    let root = create!(User::factory().super_admin() { name: "Root" }).await?;

    let get = json!({ "name": "users_get", "arguments": { "user": root.id } });
    let hidden = mcp_by_agent(&app, &sam, "tools/call", get.clone()).await.json();
    assert_eq!(hidden["result"]["isError"], json!(true), "{hidden}");
    assert_eq!(hidden["result"]["content"][0]["text"], "Not found.");

    // The same super admin's token with the area does see them.
    let token = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;
    let seen = mcp(&app, &token, "tools/call", get).await.json();
    assert_eq!(seen["result"]["structuredContent"]["name"], "Root", "{seen}");

    Ok(())
}

#[laravel::test]
async fn the_right_and_the_record_are_checked_before_the_input(app: Application) -> laravel::Result<()> {
    let mut sam = super_admin("de").await?;
    let token = whole(&sam).await?;
    let invalid = json!({ "module": 7, "enabled": "ja", "theme": "lila", "registration": "ja" });

    // The modules are no records but a fixed list the schema names, so an unknown one is wrong input.
    let refused = mcp_call(
        &app,
        &token,
        "modules_switch",
        json!({ "module": "lager", "enabled": false }),
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({ "module": ["Der Wert passt nicht zum Schema des Werkzeugs."] })
    );

    // Without the super admin's right, no tool even reads the input.
    update!(sam { is_super_admin: false }).await?;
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
    assert_eq!(outcomes(&log().await?), [("modules_switch", Outcome::Invalid)]);
    assert_eq!(Theme::current().await?, Theme::Standard);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn modules_and_the_theme_are_switched_and_logged(app: Application) -> laravel::Result<()> {
    let sam = super_admin("de").await?;
    let token = whole(&sam).await?;
    app::testing::with_fixture().await?;

    let listed = mcp_call(&app, &token, "modules_list", json!({})).await;
    let listed = listed["structuredContent"]["modules"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(listed.len(), modules::ALL.len());
    assert!(listed.contains(&json!({ "name": "fixture", "title": "Testmodul", "enabled": true })));

    let switched = mcp_call(
        &app,
        &token,
        "modules_switch",
        json!({ "module": "fixture", "enabled": false }),
    )
    .await;
    assert_eq!(
        switched["structuredContent"],
        json!({ "message": "Modul ausgeschaltet.", "module": "fixture", "enabled": false })
    );
    assert!(!fixture::MODULE.is_enabled().await?);
    let missing = mcp_call(&app, &token, "modules_switch", json!({ "module": "fixture" })).await;
    assert_eq!(
        missing["structuredContent"]["errors"],
        json!({ "arguments": ["Der Wert passt nicht zum Schema des Werkzeugs."] })
    );
    assert!(!fixture::MODULE.is_enabled().await?);

    assert_eq!(
        mcp_call(&app, &token, "theme_get", json!({})).await["structuredContent"],
        json!({ "theme": "standard", "choices": ["standard", "blue", "warm"] })
    );
    let wrong = mcp_call(&app, &token, "theme_set", json!({ "theme": "lila" })).await;
    assert_eq!(wrong["isError"], json!(true));
    assert_eq!(Theme::current().await?, Theme::Standard);
    let chosen = mcp_call(&app, &token, "theme_set", json!({ "theme": "warm" })).await;
    assert_eq!(
        chosen["structuredContent"],
        json!({ "message": "Theme gespeichert.", "theme": "warm" })
    );
    app.assert_database_has("features", json!({ "name": "theme", "value": "\"warm\"" }))
        .await;

    assert_eq!(
        outcomes(&log().await?),
        [
            ("modules_switch", Outcome::Done),
            ("modules_switch", Outcome::Invalid),
            ("theme_set", Outcome::Invalid),
            ("theme_set", Outcome::Done),
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_developer_tools_are_switched_and_logged(app: Application) -> laravel::Result<()> {
    let sam = super_admin("en").await?;
    let token = whole(&sam).await?;

    let read = mcp_call(&app, &token, "devtools_get", json!({})).await;
    assert_eq!(read["structuredContent"], json!({ "shown": true }));

    for invalid in [json!({}), json!({ "shown": "yes" })] {
        let refused = mcp_call(&app, &token, "devtools_switch", invalid).await;
        assert_eq!(refused["isError"], json!(true));
    }
    assert!(Devtools::shown().await?, "on until switched off");

    let off = mcp_call(&app, &token, "devtools_switch", json!({ "shown": false })).await;
    assert_eq!(
        off["structuredContent"],
        json!({ "message": "Developer tools switched off.", "shown": false })
    );
    app.assert_database_has("features", json!({ "name": "devtools", "value": "false" }))
        .await;
    assert_eq!(
        mcp_call(&app, &token, "devtools_get", json!({})).await["structuredContent"],
        json!({ "shown": false })
    );

    let on = mcp_call(&app, &token, "devtools_switch", json!({ "shown": true })).await;
    assert_eq!(
        on["structuredContent"],
        json!({ "message": "Developer tools switched on.", "shown": true })
    );
    app.assert_database_has("features", json!({ "name": "devtools", "value": "true" }))
        .await;

    assert_eq!(
        outcomes(&log().await?),
        [
            ("devtools_switch", Outcome::Invalid),
            ("devtools_switch", Outcome::Invalid),
            ("devtools_switch", Outcome::Done),
            ("devtools_switch", Outcome::Done),
        ]
    );

    Ok(())
}

/// The sign-in settings as stored, read in a scope of their own: the test's scope keeps what it read first for the
/// rest of the test, as a request does.
async fn stored_methods(app: &Application) -> laravel::Result<Methods> {
    app.scope(async || Methods::current().await).await
}

#[laravel::test(app = app::testing::working)]
async fn sign_in_settings_tighten_by_mcp_and_open_only_in_the_browser(app: Application) -> laravel::Result<()> {
    let sam = super_admin("de").await?;
    let token = whole(&sam).await?;
    let ben = create!(User::factory() { name: "Ben" }).await?;
    ben.give_permission(&USE_MCP).await?;
    let bens = mcp_token(&ben, &[Area::Profile], true).await?;

    // The settings read as the installation had them before the package; nothing goes out without a tested mailer.
    let read = mcp_call(&app, &token, "authentication_get", json!({})).await;
    let settings = &read["structuredContent"]["settings"];
    assert_eq!(settings["password_reset"], json!(true));
    assert_eq!(settings["two_factor"], json!("optional"));
    assert_eq!(settings["managers_need_second_factor"], json!(true));
    assert_eq!(read["structuredContent"]["in_effect"]["password_reset"], json!(false));
    assert_eq!(
        read["structuredContent"]["mail"]["state"],
        json!({ "status": "untested" })
    );

    let saved = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "email_verification": true, "magic_link_minutes": 5 }),
    )
    .await;
    assert_eq!(saved["structuredContent"]["message"], json!("Anmeldung gespeichert."));
    let methods = stored_methods(&app).await?;
    assert!(methods.email_verification());
    assert_eq!(
        methods.magic_link_minutes(),
        LinkLifetime::minutes(5).expect("5 minutes")
    );

    // What opens something needs the confirmed password of a person in the browser, which a token doesn't have.
    for opening in [
        json!({ "registration": true }),
        json!({ "magic_link": "everyone" }),
        json!({ "magic_link_minutes": 15 }),
        json!({ "new_device_mail": false }),
        json!({ "managers_need_second_factor": false }),
        json!({ "two_factor": "off" }),
    ] {
        let refused = mcp_call(&app, &token, "authentication_update", opening.clone()).await;
        assert_eq!(refused["isError"], json!(true), "{opening}");
    }
    assert_eq!(stored_methods(&app).await?, methods);

    // Switching resetting by mail off closes a way in, so a token may; switching it back on opens one, as the mailbox
    // alone then opens an account without a second factor.
    let closed = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "password_reset": false }),
    )
    .await;
    assert_eq!(
        closed["structuredContent"]["settings"]["password_reset"],
        json!(false),
        "{closed}"
    );
    let reopened = mcp_call(&app, &token, "authentication_update", json!({ "password_reset": true })).await;
    assert_eq!(reopened["isError"], json!(true), "{reopened}");
    let read = mcp_call(&app, &token, "authentication_get", json!({})).await;
    assert_eq!(read["structuredContent"]["settings"]["password_reset"], json!(false));

    // A second factor required of everyone holds for a token's holder too: without one, Ben's token stops, while Sam
    // has his.
    let required = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "two_factor": "required" }),
    )
    .await;
    assert_eq!(
        required["structuredContent"]["settings"]["two_factor"],
        json!("required")
    );
    mcp(&app, &bens, "tools/list", json!({})).await.assert_unauthorized();
    mcp(&app, &token, "tools/list", json!({})).await.assert_ok();

    // ...and taking that back opens something, so the token can't.
    let back = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "two_factor": "optional" }),
    )
    .await;
    assert_eq!(back["isError"], json!(true), "{back}");
    let read = mcp_call(&app, &token, "authentication_get", json!({})).await;
    assert_eq!(read["structuredContent"]["settings"]["two_factor"], json!("required"));

    Ok(())
}

// A build without them offers none, tests/without_passkeys.rs.
#[cfg(feature = "passkeys")]
#[laravel::test(app = app::testing::working)]
async fn passkeys_switch_by_mcp_in_a_build_with_them(app: Application) -> laravel::Result<()> {
    let sam = super_admin("en").await?;
    let token = whole(&sam).await?;

    let listed = mcp(&app, &token, "tools/list", json!({})).await.json();
    let update = listed["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|tool| tool["name"] == "authentication_update")
        .expect("authentication_update is listed");
    assert_eq!(
        update["inputSchema"]["properties"]["passkeys"],
        json!({ "type": "boolean" })
    );
    let read = mcp_call(&app, &token, "authentication_get", json!({})).await;
    assert_eq!(read["structuredContent"]["settings"]["passkeys"], json!(true), "{read}");

    let off = mcp_call(&app, &token, "authentication_update", json!({ "passkeys": false })).await;
    assert_eq!(off["structuredContent"]["settings"]["passkeys"], json!(false), "{off}");
    assert!(!Methods::current().await?.passkeys());

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_test_mail_goes_to_the_super_admin_three_times_a_minute(app: Application) -> laravel::Result<()> {
    let sam = super_admin("de").await?;
    let token = whole(&sam).await?;
    let mail = mail::fake();

    for _ in 0..3 {
        let sent = mcp_call(&app, &token, "test_mail_send", json!({})).await;
        assert_eq!(
            sent["structuredContent"]["message"],
            json!("Testmail gesendet. Sieh in deinem Postfach nach.")
        );
    }
    let fourth = mcp_call(&app, &token, "test_mail_send", json!({})).await;
    assert_eq!(fourth["isError"], json!(true));
    assert!(
        fourth["structuredContent"]["errors"]["mail"][0]
            .as_str()
            .is_some_and(|text| text.starts_with("Zu viele Testmails.")),
        "{fourth}"
    );

    mail.assert_sent_times::<TestMail>(3);
    assert!(MailStatus::current().await?.is_working());

    Ok(())
}

#[laravel::test]
async fn no_tool_makes_anyone_a_super_admin(app: Application) -> laravel::Result<()> {
    let sam = super_admin("de").await?;
    sam.give_permission(&MANAGE_USERS).await?;
    let token = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;

    let saved = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Bob", "is_active": true, "is_super_admin": true }),
    )
    .await;

    assert_eq!(
        saved["structuredContent"]["errors"],
        json!({ "is_super_admin": ["Dieses Feld kennt das Werkzeug nicht."] }),
        "{saved}"
    );
    assert!(!fresh(&bob).await?.is_super_admin);
    assert!(
        !mcp_tools(&app, &token)
            .await
            .iter()
            .any(|tool| tool.contains("super_admin_grant") || tool.contains("super_admin_revoke"))
    );

    Ok(())
}

/// A mailer whose server refuses every connection.
fn refusing_mailer() -> Application {
    app::testing::working_with([("MAIL_HOST", "127.0.0.1"), ("MAIL_PORT", "9"), ("MAIL_TIMEOUT", "1")])
}

#[laravel::test(app = refusing_mailer)]
async fn a_refused_test_mail_says_why_and_marks_the_mail_untested(app: Application) -> laravel::Result<()> {
    let sam = super_admin("en").await?;
    let token = whole(&sam).await?;
    MailStatus::passed_test().await?;

    let failed = mcp_call(&app, &token, "test_mail_send", json!({})).await;

    let answer = &failed["structuredContent"];
    assert_eq!(
        (answer["sent"].clone(), answer["message"].clone()),
        (json!(false), json!("The test email didn't go out."))
    );
    assert!(
        answer["error"].as_str().is_some_and(|error| !error.is_empty()),
        "{failed}"
    );
    let read = mcp_call(&app, &token, "authentication_get", json!({})).await;
    assert_eq!(
        read["structuredContent"]["mail"]["state"],
        json!({ "status": "untested" })
    );
    assert_eq!(outcomes(&log().await?), [("test_mail_send", Outcome::Done)]);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn each_tool_reads_and_writes_little(app: Application) -> laravel::Result<()> {
    let sam = super_admin("de").await?;
    let token = whole(&sam).await?;
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    app::testing::with_fixture().await?;
    // The first call stores each switch's default once, as many as the app and its packages define, and notes the
    // token's client; the budgets count what every later call does.
    mcp_call(&app, &token, "mcp_settings_get", json!({})).await;
    let queries = count_queries();
    let mut used = Vec::new();

    for (tool, arguments) in [
        ("modules_list", json!({})),
        ("modules_switch", json!({ "module": "fixture", "enabled": false })),
        ("theme_get", json!({})),
        ("theme_set", json!({ "theme": "warm" })),
        ("authentication_get", json!({})),
        ("authentication_update", json!({ "email_verification": true })),
        ("test_mail_send", json!({})),
        ("mcp_settings_get", json!({})),
        ("devtools_get", json!({})),
        ("devtools_switch", json!({ "shown": false })),
        #[cfg(feature = "monitor")]
        ("monitoring_get", json!({})),
        #[cfg(feature = "monitor")]
        ("monitoring_switch", json!({ "recording": true })),
        #[cfg(feature = "monitor")]
        ("monitor_overview", json!({})),
        #[cfg(feature = "monitor")]
        ("monitor_issues_list", json!({})),
        #[cfg(feature = "monitor")]
        ("monitor_slow_routes", json!({})),
        #[cfg(feature = "monitor")]
        ("monitor_slow_queries", json!({})),
        #[cfg(feature = "monitor")]
        ("monitor_jobs", json!({})),
        #[cfg(feature = "monitor")]
        ("monitor_heartbeats", json!({})),
    ] {
        queries.store(0, Ordering::SeqCst);
        mcp_call(&app, &token, tool, arguments).await;
        used.push((tool, queries.load(Ordering::SeqCst)));
    }

    // MCP's switch, token and holder, the other switches at once, whether the holder's second factor is on, then the
    // tool's own reads and writes; switching a module, the theme, the developer tools, the monitor or the sign-in
    // settings also reads it first and writes the audit log's entry with it in one transaction. Saving the sign-in
    // settings locks them first, so that two saves at once can't both decide on what the other is about to change.
    assert_eq!(
        used,
        [
            ("modules_list", 5),
            ("modules_switch", 12),
            ("theme_get", 5),
            ("theme_set", 12),
            ("authentication_get", 5),
            ("authentication_update", 13),
            ("test_mail_send", 9),
            ("mcp_settings_get", 5),
            ("devtools_get", 5),
            ("devtools_switch", 12),
            #[cfg(feature = "monitor")]
            ("monitoring_get", 5),
            #[cfg(feature = "monitor")]
            ("monitoring_switch", 13),
            #[cfg(feature = "monitor")]
            ("monitor_overview", 7),
            #[cfg(feature = "monitor")]
            ("monitor_issues_list", 6),
            #[cfg(feature = "monitor")]
            ("monitor_slow_routes", 6),
            #[cfg(feature = "monitor")]
            ("monitor_slow_queries", 6),
            #[cfg(feature = "monitor")]
            ("monitor_jobs", 7),
            #[cfg(feature = "monitor")]
            ("monitor_heartbeats", 6),
        ]
    );

    Ok(())
}
