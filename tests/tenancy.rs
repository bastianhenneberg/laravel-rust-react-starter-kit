//! A build with tenants: a tenant is made with its first super admin, runs at its own host on its own database, and
//! shares neither sessions nor files with the operator's instance at the application's own host.
#![cfg(feature = "tenancy")]

use std::sync::atomic::{AtomicUsize, Ordering};

use app::testing::count_queries;

use app::models::User;
#[cfg(feature = "notes")]
use app::modules::Module;
use app::permissions::MANAGE_USERS;
use app::tenancy::DeleteTenantFiles;
use laravel::config::database::{ConnectionConfig, Source};
use laravel::db::{self, AssertSqlSafe, Connection};
use laravel::foundation::ApplicationBuilder;
use laravel::queue;
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use laravel_rust_multi_tenant::{NewTenant, Tenant, run};
use laravel_rust_permissions::HasPermissions;

/// One key for the test and its tenants' processes: a tenant's password one encrypts, another decrypts.
const KEY: &str = "base64:c3RhcnRlciB0ZW5hbmN5IHRlc3RzIHNoYXJlIGl0ISE=";

const PROVISIONER_PASSWORD: &str = "provisioner secret";

/// The operator's instance, on a central database of the test's own, whose tenants run in this test program.
fn with_tenants() -> Application {
    with_tenants_through(|app| app)
}

/// [`with_tenants`], built further by `more`.
fn with_tenants_through(more: impl FnOnce(ApplicationBuilder) -> ApplicationBuilder) -> Application {
    let central = std::env::var("STARTER_TENANCY_CENTRAL").unwrap_or_else(|_| central_name());
    let program = std::env::current_exe().expect("the test program has a path");
    app::testing::run_tenants_with(vec![
        "sh".into(),
        "-c".into(),
        format!(
            r#"STARTER_TENANCY_COMMAND="$*" STARTER_TENANCY_CENTRAL={central} exec "$0" --exact child --nocapture --test-threads=1"#
        )
        .into(),
        program.into_os_string(),
    ]);
    more(app::testing::settings().with_envs([
        ("APP_KEY", KEY),
        ("APP_URL", "http://central.test"),
        ("DATABASE_URL", &url_of(&central, None)),
        (
            "TENANCY_PROVISION_DATABASE_URL",
            &url_of(&central, Some((&provisioner(&central), PROVISIONER_PASSWORD))),
        ),
    ]))
    .create()
}

/// Where [`with_tenants_asking_the_gate`] answers what the developer tools' gate says of the request.
const GATE: &str = "/gate";

/// [`with_tenants`] with a page that asks the developer tools' gate.
fn with_tenants_asking_the_gate() -> Application {
    use app::features::Devtools;
    use laravel_rust_devtools::DevtoolsGate;

    with_tenants_through(|app| {
        app.with_routing(|routing, _| {
            routing.web(|route| {
                route.get(GATE, async |request: Request| -> laravel::Result<Json<bool>> {
                    Ok(Json(Devtools.allows(&request).await?))
                });
            });
        })
    })
}

/// What a tenant's process runs: the command the package started this test program with. Does nothing in a test run.
#[laravel::test(app = tenant_process)]
async fn child(app: Application) {
    if let Ok(command) = std::env::var("STARTER_TENANCY_COMMAND") {
        app.command(&command).await.assert_successful();
    }
}

/// The application in a tenant's process: the database and host the package gave it win over the tests' own.
fn tenant_process() -> Application {
    let mut app = app::testing::settings().with_envs([("APP_KEY", KEY), ("QUEUE_CONNECTION", "database")]);
    for name in ["APP_URL", "DATABASE_URL"] {
        if let Ok(value) = std::env::var(name) {
            app = app.with_env(name, value);
        }
    }
    app.create()
}

#[laravel::test(app = with_tenants)]
async fn a_tenant_runs_at_its_host_with_its_first_super_admin(app: Application) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    let operator = User::factory().create().await?;

    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme").admin("boss@acme.example")).await?;
    let database = Central::server(&central.tenant("acme"));
    let admins: Vec<String> = database.query("SELECT email FROM users").select_as::<String>().await?;
    let queued: Vec<String> = database
        .query("SELECT payload::text FROM jobs")
        .select_as::<String>()
        .await?;
    database.disconnect();
    let at_its_host = app.get("/login").header("host", "acme.central.test").await;
    let unknown = app.get("/login").header("host", "nobody.central.test").await;
    let at_the_operators = app.get("/login").await;
    let console_at_its_host = app
        .get("/super-admin/tenants")
        .header("host", "acme.central.test")
        .await;
    let signed_in = app
        .post("/login")
        .json(json!({ "email": operator.email, "password": "password" }))
        .await;
    let operator_at_tenant = app
        .get("/")
        .header("host", "acme.central.test")
        .with_cookies_from(&signed_in)
        .await;
    let pictures = run(&tenant, async { app::avatar::path("picture.webp") }).await?;

    assert_eq!(admins, ["boss@acme.example"]);
    assert!(
        User::query()
            .filter(User::email.eq("boss@acme.example"))
            .first()
            .await?
            .is_none(),
        "the tenant's admin isn't the operator's"
    );
    let mails: Vec<String> = queued.iter().map(|job| queued_mail(job)).collect();
    assert!(
        mails.iter().any(|mail| mail.contains("http://acme.central.test/")),
        "the link to the first password points to the tenant's host: {mails:?}"
    );
    at_its_host.assert_ok().assert_inertia().equals("name", json!("Acme"));
    at_the_operators
        .assert_inertia()
        .equals("name", json!(laravel::config().app.name));
    console_at_its_host.assert_not_found();
    unknown.assert_not_found();
    signed_in.assert_no_content();
    operator_at_tenant.assert_redirect_to("/login");
    assert_eq!(pictures, format!("tenants/{}/avatars/picture.webp", tenant.id));
    assert_eq!(app::avatar::path("picture.webp"), "avatars/picture.webp");
    central.drop().await;

    Ok(())
}

/// Deleting a tenant queues the deletion of its files, which the package leaves to the application.
#[laravel::test(app = with_tenants)]
async fn deleting_a_tenant_queues_the_deletion_of_its_files(app: Application) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    let acme = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    app.command("tenants:suspend acme").await.assert_successful();
    // Gone as an earlier try that failed after dropping it leaves it, so deleting it needs no `pg_dump`.
    let admin = Central::server("postgres");
    sql(&admin, format!("DROP DATABASE {} WITH (FORCE)", central.tenant("acme"))).await;
    admin.disconnect();
    let jobs = queue::fake().only::<DeleteTenantFiles>();

    laravel_rust_multi_tenant::delete("acme", "acme").await?;

    jobs.assert_pushed_times::<DeleteTenantFiles>(1);
    jobs.assert_pushed_where::<DeleteTenantFiles>(|job| job.tenant_id == acme.id);
    central.drop().await;

    Ok(())
}

/// The console switches a module in the tenant's own flags: the operator's instance keeps its own, and the change is
/// in the central log, not in the tenant's, whose accounts aren't the operator's.
#[cfg(feature = "notes")]
#[laravel::test(app = with_tenants)]
async fn a_super_admin_switches_a_module_for_one_tenant_alone(app: Application) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    let sam = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&sam).await?;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let notes = Module::named("notes").expect("the notes module");
    let page = format!("/super-admin/tenants/{}", tenant.id);

    let operators_before = notes.is_enabled().await?;
    let shown = app.get(&page).acting_as(&sam).await;
    let switched = app
        .put(format!("{page}/settings/notes"))
        .acting_as(&sam)
        .from(&page)
        .form([("value", "off")])
        .follow_redirects()
        .await;
    let at_the_tenant = run(&tenant, async { notes.is_enabled().await }).await??;
    let tenants_log = run(&tenant, async {
        db::query!("SELECT count(*) FROM audit_entries")
            .select_as::<i64>()
            .await
    })
    .await??;
    let central_log = app::testing::audit_trail(&sam, "tenant", tenant.id).await?;

    shown
        .assert_inertia()
        .component("vendor/multi-tenant/Show")
        .equals("shown.settings.0.name", "notes")
        .equals("shown.settings.0.value", "on");
    switched.assert_inertia().component("vendor/multi-tenant/Show").flash(
        "toast",
        json!({ "type": "success", "message": "tenants.toasts.setting_changed" }),
    );
    assert!(!at_the_tenant);
    assert_eq!(
        notes.is_enabled().await?,
        operators_before,
        "the operator's instance keeps its own switch"
    );
    assert_eq!(tenants_log, [0]);
    let actions: Vec<_> = central_log.iter().map(|entry| entry.action.as_str()).collect();
    assert_eq!(actions, ["tenants.setting_changed"]);
    central.drop().await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = with_tenants)]
async fn a_tenants_agents_use_its_mcp_endpoint_with_its_tokens(app: Application) -> laravel::Result<()> {
    use app::mcp::Area;
    use app::permissions::USE_MCP;
    use app::testing::{mcp_at, mcp_token};
    use laravel_rust_permissions::HasPermissions;

    let central = Central::make(&app).await;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let token = run(
        &tenant,
        Box::pin(async {
            let anna = User::factory().create().await?;
            anna.give_permission(&USE_MCP).await?;
            mcp_token(&anna, &[Area::Profile], true).await
        }),
    )
    .await??;

    let at_its_host = mcp_at(&app, "acme.central.test", &token, "tools/list", json!({})).await;
    let at_the_operators = mcp_at(&app, "central.test", &token, "tools/list", json!({})).await;
    let unknown = mcp_at(&app, "nobody.central.test", &token, "tools/list", json!({})).await;

    at_its_host.assert_ok();
    at_the_operators.assert_unauthorized();
    unknown.assert_not_found();
    central.drop().await;

    Ok(())
}

/// The permissions a user holds are remembered by their tables and id, which a central account and a tenant's account
/// share: the work in a tenant's scope remembers its own.
#[laravel::test(app = with_tenants)]
async fn a_tenants_account_holds_its_own_permissions_where_a_central_one_has_its_id(
    app: Application,
) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    let operator = User::factory().create().await?;
    operator.give_permission(&MANAGE_USERS).await?;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;

    let operator_may = operator.has_permission(&MANAGE_USERS).await?;
    let (same_id, member_may) = run(&tenant, async {
        let member = User::factory().create().await?;
        Ok::<_, laravel::Error>((member.id == operator.id, member.has_permission(&MANAGE_USERS).await?))
    })
    .await??;
    let operator_still_may = operator.has_permission(&MANAGE_USERS).await?;

    assert!(same_id, "both accounts are the first of their database");
    assert!(operator_may);
    assert!(!member_may, "the tenant's account holds nothing");
    assert!(operator_still_may);
    central.drop().await;

    Ok(())
}

#[laravel::test(app = with_tenants)]
async fn a_page_at_a_tenants_host_costs_one_query_more_than_at_the_operators(app: Application) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let anna = run(&tenant, Box::pin(async { User::factory().create().await })).await??;
    let operator = User::factory().create().await?;
    let at_tenant = app
        .post("/login")
        .header("host", "acme.central.test")
        .json(json!({ "email": anna.email, "password": "password" }))
        .await;
    let at_operator = app
        .post("/login")
        .json(json!({ "email": operator.email, "password": "password" }))
        .await;

    let mut used = Vec::new();
    for (host, signed_in) in [("acme.central.test", &at_tenant), ("central.test", &at_operator)] {
        let queries = count_queries();
        for _ in 0..2 {
            queries.store(0, Ordering::SeqCst);
            app.get("/")
                .header("host", host)
                .with_cookies_from(signed_in)
                .await
                .assert_ok();
        }
        used.push(queries.load(Ordering::SeqCst));
    }

    // One query more: the tenant's row, read centrally on each request, so a suspended tenant stops at once.
    assert_eq!(
        used[0],
        used[1] + 1,
        "at the tenant's host, then at the operator's: {used:?}"
    );
    at_tenant.assert_no_content();
    central.drop().await;

    Ok(())
}

/// The monitor records every tenant's requests in the operator's database, and the developer tools' traces are the
/// process's: at a tenant's host neither is there for the tenant's super admin, in the browser or through MCP, while the
/// operator's super admin keeps both.
#[cfg(all(feature = "monitor", feature = "mcp"))]
#[laravel::test(app = with_tenants)]
async fn the_monitor_and_the_developer_tools_are_the_operators_alone(app: Application) -> laravel::Result<()> {
    use app::mcp::Area;
    use app::testing::{mcp_at, mcp_token, mcp_tools_at};

    let central = Central::make(&app).await;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let (boss, boss_token) = run(
        &tenant,
        Box::pin(async {
            let boss = super_admin().await?;
            laravel_rust_monitor::activate().await?;
            laravel_rust_devtools::activate().await?;
            let token = mcp_token(&boss, &[Area::SuperAdmin], false).await?;
            Ok::<_, laravel::Error>((boss, token))
        }),
    )
    .await??;
    let sam = super_admin().await?;
    laravel_rust_monitor::activate().await?;
    laravel_rust_devtools::activate().await?;
    let sams_token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;

    let tenant_modules = at_acme(app.get("/super-admin/modules")).acting_as(&boss).await;
    let tenant_monitor = at_acme(app.get("/super-admin/monitor")).acting_as(&boss).await;
    let tenant_switch = at_acme(app.put("/super-admin/monitoring"))
        .acting_as(&boss)
        .json(json!({ "recording": false }))
        .await;
    let tenant_devtools = at_acme(app.put("/super-admin/devtools"))
        .acting_as(&boss)
        .json(json!({ "shown": false }))
        .await;
    let tenant_tools = mcp_tools_at(&app, "acme.central.test", &boss_token).await;
    let tenant_call = mcp_at(
        &app,
        "acme.central.test",
        &boss_token,
        "tools/call",
        json!({ "name": "monitoring_switch", "arguments": { "recording": false } }),
    )
    .await;
    let operator_modules = app.get("/super-admin/modules").acting_as(&sam).await;
    let operator_monitor = app.get("/super-admin/monitor").acting_as(&sam).await;
    let operator_tools = mcp_tools_at(&app, "central.test", &sams_token).await;

    tenant_modules
        .assert_ok()
        .assert_inertia()
        .component("super-admin/Modules")
        .equals("devtools", json!(null))
        .missing("monitoring")
        .has_count("super_admin_menu", 5)
        .equals("super_admin_menu.4.href", "/super-admin/mcp/settings");
    tenant_monitor.assert_not_found();
    tenant_switch.assert_not_found();
    tenant_devtools.assert_not_found();
    for tool in ["monitoring_get", "monitoring_switch", "devtools_get", "devtools_switch"] {
        assert!(!tenant_tools.iter().any(|it| it == tool), "{tool}: {tenant_tools:?}");
        assert!(operator_tools.iter().any(|it| it == tool), "{tool}: {operator_tools:?}");
    }
    assert!(
        tenant_tools.iter().all(|tool| !tool.starts_with("monitor_")),
        "{tenant_tools:?}"
    );
    assert!(
        tenant_tools.iter().any(|tool| tool == "modules_list"),
        "{tenant_tools:?}"
    );
    assert!(
        operator_tools.iter().any(|tool| tool == "monitor_overview"),
        "{operator_tools:?}"
    );
    assert!(
        tenant_call.json()["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("Unknown tool")),
        "{}",
        tenant_call.json()
    );
    assert!(
        laravel_rust_monitor::is_active().await?,
        "the operator's recording goes on"
    );
    operator_modules
        .assert_ok()
        .assert_inertia()
        .equals("devtools.shown", true)
        .equals("monitoring.recording", true)
        .has_count("super_admin_menu", 7)
        .equals("super_admin_menu.6.href", "/super-admin/monitor");
    operator_monitor.assert_ok();
    central.drop().await;

    Ok(())
}

/// The developer tools' traces are the process's, every tenant's requests among them: their gate lets in the
/// operator's super admins alone, at the application's own hosts.
#[laravel::test(app = with_tenants_asking_the_gate)]
async fn only_the_operators_super_admins_pass_the_developer_tools_gate(app: Application) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let boss = run(&tenant, Box::pin(super_admin())).await??;
    let sam = super_admin().await?;

    let tenants = at_acme(app.get(GATE)).acting_as(&boss).await;
    let operators = app.get(GATE).acting_as(&sam).await;

    tenants.assert_json(json!(false));
    operators.assert_json(json!(true));
    central.drop().await;

    Ok(())
}

/// OAuth is the operator's, at the application's own hosts: at a tenant's host there is no authorization server to
/// point an agent to, no metadata, no sign-in and no page of connected agents, and the endpoint's challenge names none.
/// A tenant's agents use personal tokens, whose dialog doesn't offer the tenants' area there either.
#[cfg(feature = "oauth")]
#[laravel::test(app = with_tenants)]
async fn a_tenants_host_offers_no_oauth_and_no_tenants_area(app: Application) -> laravel::Result<()> {
    use app::mcp::Area;
    use app::models::ServiceAccount;
    use app::testing::{mcp_at, mcp_token, mcp_tools_at};
    use laravel::http::header::WWW_AUTHENTICATE;

    let central = Central::make(&app).await;
    let tenant = laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let (boss, robot, boss_token) = run(
        &tenant,
        Box::pin(async {
            let boss = super_admin().await?;
            let robot = ServiceAccount::factory().create().await?;
            let token = mcp_token(&boss, &[Area::Profile, Area::ServiceAccounts], false).await?;
            Ok::<_, laravel::Error>((boss, robot, token))
        }),
    )
    .await??;
    let sam = super_admin().await?;
    let sams_robot = ServiceAccount::factory().create().await?;
    let sams_token = mcp_token(&sam, &[Area::Profile, Area::ServiceAccounts], false).await?;

    let resource = at_acme(app.get("/.well-known/oauth-protected-resource/mcp")).await;
    let server = at_acme(app.get("/.well-known/oauth-authorization-server")).await;
    let resource_with_slash = at_acme(app.get("/.well-known/oauth-protected-resource/mcp/")).await;
    let token = at_acme(app.post("/oauth/token"))
        .form([("grant_type", "client_credentials")])
        .await;
    let consent = at_acme(app.get("/oauth/authorize?response_type=code"))
        .acting_as(&boss)
        .await;
    let connections = at_acme(app.get("/oauth/connections")).acting_as(&boss).await;
    let clients = at_acme(app.post(format!("/administration/service-accounts/{}/oauth-clients", robot.id)))
        .acting_as(&boss)
        .json(json!({ "name": "Robot" }))
        .await;
    let missing = at_acme(app.post("/mcp"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await;
    let wrong = mcp_at(&app, "acme.central.test", "app_1_wrong", "tools/list", json!({})).await;
    let profile = at_acme(app.get("/profile")).acting_as(&boss).await;
    let account = at_acme(app.get(format!("/administration/service-accounts/{}/edit", robot.id)))
        .acting_as(&boss)
        .await;
    let tools = mcp_tools_at(&app, "acme.central.test", &boss_token).await;
    let operators_resource = app.get("/.well-known/oauth-protected-resource/mcp").await;
    let operators_missing = app
        .post("/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await;
    let operators_profile = app.get("/profile").acting_as(&sam).await;
    let operators_account = app
        .get(format!("/administration/service-accounts/{}/edit", sams_robot.id))
        .acting_as(&sam)
        .await;
    let operators_tools = mcp_tools_at(&app, "central.test", &sams_token).await;

    for refused in [
        &resource,
        &resource_with_slash,
        &server,
        &token,
        &consent,
        &connections,
        &clients,
    ] {
        refused.assert_not_found();
    }
    missing
        .assert_unauthorized()
        .assert_header(WWW_AUTHENTICATE.as_str(), "Bearer");
    wrong
        .assert_unauthorized()
        .assert_header(WWW_AUTHENTICATE.as_str(), r#"Bearer error="invalid_token""#);
    profile.assert_ok().assert_inertia().missing("agents");
    let offered = offered_areas(&profile);
    assert!(offered.iter().any(|area| area == "super_admin"), "{offered:?}");
    assert!(!offered.iter().any(|area| area == "tenants"), "{offered:?}");
    account.assert_ok().assert_inertia().missing("clients");
    for tool in ["agents_list", "agents_disconnect", "service_account_clients_delete"] {
        assert!(!tools.iter().any(|it| it == tool), "{tool}: {tools:?}");
        assert!(
            operators_tools.iter().any(|it| it == tool),
            "{tool}: {operators_tools:?}"
        );
    }
    operators_resource.assert_ok();
    assert!(
        operators_missing
            .header(WWW_AUTHENTICATE.as_str())
            .is_some_and(|challenge| challenge.contains("resource_metadata=")),
        "the operator's endpoint names its authorization server"
    );
    operators_profile.assert_ok().assert_inertia().has("agents");
    let offered = offered_areas(&operators_profile);
    assert!(offered.iter().any(|area| area == "tenants"), "{offered:?}");
    operators_account.assert_ok().assert_inertia().has("clients.clients");
    central.drop().await;

    Ok(())
}

/// However a client writes OAuth's paths, a tenant's host answers them `404`, a guest included, before the sign-in;
/// the operator's host still serves what the router takes.
#[cfg(feature = "oauth")]
#[laravel::test(app = with_tenants)]
async fn a_tenants_host_answers_every_spelling_of_oauth_not_found(app: Application) -> laravel::Result<()> {
    let central = Central::make(&app).await;
    laravel_rust_multi_tenant::create(NewTenant::new("acme", "Acme")).await?;
    let spellings = [
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-protected-resource/mcp/",
        "/.well-known/oauth-protected-resource/mcp//",
        "/.well-known/oauth-protected-resource/mcp///",
        "//.well-known//oauth-protected-resource//mcp",
        "/.well-known/oauth-protected-resource%2Fmcp",
        "/.WELL-KNOWN/OAUTH-PROTECTED-RESOURCE/MCP",
        "/.well-known/oauth-authorization-server",
        "/.well-known/oauth-authorization-server/",
        "/oauth/authorize",
        "/oauth/authorize/",
        "//oauth//connections",
        "/oauth/connections/",
        "/OAuth/Connections",
        "/oauth%2Fconnections",
    ];

    let mut answered = Vec::new();
    for path in spellings {
        let status = at_acme(app.get(path)).await.status().as_u16();
        if status != 404 {
            answered.push((path, status));
        }
    }
    let operators_metadata = app.get("/.well-known/oauth-protected-resource/mcp/").await;
    let operators_consent = app.get("/oauth/authorize").await;

    assert_eq!(answered, [], "only 404 at the tenant's host");
    operators_metadata.assert_ok();
    operators_consent.assert_redirect_to("/login");
    central.drop().await;

    Ok(())
}

/// `request` to the tenant `acme`'s host.
fn at_acme(request: TestRequest) -> TestRequest {
    request.header("host", "acme.central.test")
}

/// The areas the profile's dialog offers for a new token.
#[cfg(feature = "mcp")]
fn offered_areas(profile: &laravel::testing::TestResponse) -> Vec<String> {
    profile
        .assert_inertia()
        .prop("mcp.areas")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|area| area["name"].as_str().map(str::to_owned))
        .collect()
}

/// A super admin with a second factor and, in a build with MCP, the right to use it.
async fn super_admin() -> laravel::Result<User> {
    let user = User::factory().super_admin().create().await?;
    #[cfg(feature = "mcp")]
    user.give_permission(&app::permissions::USE_MCP).await?;
    app::testing::with_second_factor(&user).await?;

    Ok(user)
}

/// The mail a queued job sends, as its payload has it encrypted.
fn queued_mail(job: &str) -> String {
    let job: serde_json::Value = serde_json::from_str(job).expect("a job's payload is JSON");
    let mail = job["data"]["email"].as_str().expect("a mail job carries its mail");
    laravel::crypt::decrypt_string(mail).expect("the mail decrypts with the test's key")
}

/// A central database name for each test, as the tests run at once.
fn central_name() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        "starter_tenancy_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// The role that makes the tenants of `central`: no superuser, as on a real server.
fn provisioner(central: &str) -> String {
    format!("{central}_provisioner")
}

/// `DATABASE_URL` with `database` instead of its own, signed in as `role` when given.
fn url_of(database: &str, role: Option<(&str, &str)>) -> String {
    let url = std::env::var("DATABASE_URL").expect("the tests need DATABASE_URL");
    let (server, _) = url.rsplit_once('/').expect("DATABASE_URL names a database");
    let Some((role, password)) = role else {
        return format!("{server}/{database}");
    };
    let (scheme, rest) = server.split_once("://").expect("DATABASE_URL has a scheme");
    let host = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
    let password = password.replace(' ', "%20");
    format!("{scheme}://{role}:{password}@{host}/{database}")
}

/// The test's central database and its provisioning role, made before the test and dropped after it, with every
/// tenant's database and role.
struct Central(String);

impl Central {
    async fn make(app: &Application) -> Self {
        let config = laravel::config();
        let Some(Source::Url(url)) = config
            .database
            .connections
            .get(&config.database.default)
            .map(|connection| connection.source.clone())
        else {
            panic!("the central connection is a URL");
        };
        let name = url
            .rsplit_once('/')
            .expect("the central connection names a database")
            .1
            .to_owned();
        let central = Self(name);
        let admin = Central::server("postgres");
        sql(&admin, format!("CREATE DATABASE {}", central.0)).await;
        app.command("migrate --force").await.assert_successful();
        let role = provisioner(&central.0);
        // One test at a time: rights on the same databases, granted at once, collide in Postgres.
        sql(
            &admin,
            format!(
                "BEGIN; \
                 SELECT pg_advisory_xact_lock(7_000_001); \
                 CREATE ROLE {role} LOGIN CREATEDB CREATEROLE PASSWORD '{PROVISIONER_PASSWORD}'; \
                 GRANT CONNECT ON DATABASE {0} TO {role}; \
                 REVOKE CONNECT, TEMPORARY ON DATABASE {0}, postgres, template1 FROM PUBLIC; \
                 COMMIT",
                central.0
            ),
        )
        .await;
        admin.disconnect();
        central
    }

    /// The name of the tenant `slug`'s database and role.
    fn tenant(&self, slug: &str) -> String {
        format!("{}_{slug}", self.0)
    }

    /// A connection to `database` as the tests' own role, outside the test's transaction.
    fn server(database: &str) -> Connection {
        db::manager()
            .connect(ConnectionConfig::new(url_of(database, None)).max_connections(1))
            .expect("the tests' server")
    }

    async fn drop(self) {
        for tenant in Tenant::query().get().await.unwrap_or_default() {
            laravel_rust_multi_tenant::forget(tenant.id);
        }
        db::manager().disconnect(&laravel::config().database.default);
        let admin = Self::server("postgres");
        let names: Vec<String> = admin
            .query(AssertSqlSafe(format!(
                "SELECT datname FROM pg_database WHERE datname LIKE '{0}\\_%' \
                 UNION SELECT rolname FROM pg_roles WHERE rolname LIKE '{0}\\_%' AND rolname <> '{1}'",
                self.0,
                provisioner(&self.0)
            )))
            .select_as::<String>()
            .await
            .unwrap_or_default();
        for name in names {
            sql(&admin, format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")).await;
            sql(&admin, format!("DROP ROLE IF EXISTS {name}")).await;
        }
        sql(&admin, format!("DROP DATABASE {} WITH (FORCE)", self.0)).await;
        sql(&admin, format!("DROP ROLE {}", provisioner(&self.0))).await;
        admin.disconnect();
    }
}

async fn sql(connection: &Connection, statement: String) {
    connection
        .query(AssertSqlSafe(statement))
        .unprepared()
        .await
        .expect("the statement runs");
}
