//! The tenants' console in the super admin's area: only a super admin finds it, in the browser and through MCP, an
//! active tenant isn't deleted either way, and every change is in the central audit log.

#![cfg(feature = "tenancy")]

#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::tenancy::DeleteTenantFiles;
use app::testing::audit_trail;
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token, mcp_tools};
use laravel::db;
use laravel::model::create;
use laravel::queue;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_audit::Actor;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{McpHolder, Reach};
use laravel_rust_multi_tenant::{DeleteTenant, DomainKind, ProvisionTenant, Tenant, TenantDomain, TenantStatus};
use laravel_rust_permissions::HasPermissions;

async fn super_admin() -> laravel::Result<User> {
    create!(
        User::factory()
            .super_admin()
            .with_permissions([
                #[cfg(feature = "mcp")]
                USE_MCP,
            ])
            .with_second_factor() { name: "Sam", locale: StoredLocale::stored("de") }
    )
    .await
}

/// A tenant's row as the console finds it, without a database behind it: the console only reads and queues.
async fn tenant(slug: &str, status: TenantStatus) -> laravel::Result<Tenant> {
    let tenant = create!(Tenant {
        slug: slug,
        name: format!("Tenant {slug}"),
        status: status,
        database: format!("no_database_{slug}"),
        db_username: format!("no_role_{slug}"),
        db_password: "unused",
    })
    .await?;
    create!(TenantDomain {
        tenant_id: tenant.id,
        host: format!("{slug}.localhost"),
        kind: DomainKind::Subdomain,
        is_primary: true,
        verified_at: Some(Timestamp::now()),
    })
    .await?;

    Ok(tenant)
}

async fn status_of(id: i64) -> laravel::Result<TenantStatus> {
    Ok(Tenant::query().filter(Tenant::id.eq(id)).first_or_fail().await?.status)
}

#[laravel::test]
async fn only_a_super_admin_finds_the_console(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let ada = create!(User::factory() { name: "Ada" }).await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    let acme = tenant("acme", TenantStatus::Active).await?;
    let queue = queue::fake();

    app.get("/super-admin/tenants").await.assert_not_found();
    app.get("/super-admin/tenants").acting_as(&ada).await.assert_not_found();
    app.post("/super-admin/tenants")
        .acting_as(&ada)
        .json(json!({ "slug": "", "name": "" }))
        .await
        .assert_not_found();
    app.post(format!("/super-admin/tenants/{}/suspension", acme.id))
        .acting_as(&ada)
        .await
        .assert_not_found();
    // After MCP's settings, in a build with MCP.
    let entry = if cfg!(feature = "mcp") { 5 } else { 4 };
    app.get("/super-admin/tenants")
        .acting_as(&sam)
        .await
        .assert_inertia()
        .component("vendor/multi-tenant/Index")
        .equals("tenants.0.slug", "acme")
        .equals(&format!("super_admin_menu.{entry}.title"), "Mandanten")
        .equals(&format!("super_admin_menu.{entry}.href"), "/super-admin/tenants");
    assert_eq!(status_of(acme.id).await?, TenantStatus::Active);
    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn a_new_tenant_is_made_on_the_tenancy_queue_and_logged(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let queue = queue::fake();

    app.post("/super-admin/tenants")
        .acting_as(&sam)
        .from("/super-admin/tenants/create")
        .form([("slug", ""), ("name", "")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/multi-tenant/Create")
        .has("errors.slug")
        .has("errors.name");
    queue.assert_nothing_pushed();

    app.post("/super-admin/tenants")
        .acting_as(&sam)
        .form([("slug", "globex"), ("name", "Globex"), ("admin", "hank@globex.test")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/multi-tenant/Show")
        .flash(
            "toast",
            json!({ "type": "success", "message": "tenants.toasts.created" }),
        );

    let globex = Tenant::query()
        .filter(Tenant::slug.eq("globex"))
        .first_or_fail()
        .await?;
    assert_eq!(globex.status, TenantStatus::Provisioning);
    let id = globex.id;
    queue.assert_pushed_where::<ProvisionTenant>(|job| job.tenant_id == id && job.queue() == "tenancy");
    let trail = audit_trail(&sam, "tenant", id).await?;
    let [entry] = trail.as_slice() else {
        panic!("{trail:?}");
    };
    assert_eq!(entry.action, "tenants.created");
    assert!(
        matches!(entry.actor, Actor::Account { id, .. } if id == sam.id),
        "{:?}",
        entry.actor
    );
    assert_eq!(entry.subject.label, "Globex");
    Ok(())
}

#[laravel::test]
async fn an_active_tenant_is_not_deleted_on_the_page(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let acme = tenant("acme", TenantStatus::Active).await?;
    let queue = queue::fake();
    let page = format!("/super-admin/tenants/{}", acme.id);

    app.delete(&page)
        .acting_as(&sam)
        .from(&page)
        .form([("confirmation", "acme")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/multi-tenant/Show")
        .flash(
            "toast",
            json!({ "type": "error", "message": "tenants.toasts.not_possible" }),
        );
    assert_eq!(status_of(acme.id).await?, TenantStatus::Active);
    queue.assert_nothing_pushed();

    app.post(format!("{page}/suspension")).acting_as(&sam).from(&page).await;
    assert_eq!(status_of(acme.id).await?, TenantStatus::Suspended);
    app.delete(&page)
        .acting_as(&sam)
        .from(&page)
        .form([("confirmation", "acme")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/multi-tenant/Index")
        .flash(
            "toast",
            json!({ "type": "success", "message": "tenants.toasts.deleting" }),
        );
    assert_eq!(status_of(acme.id).await?, TenantStatus::Deleting);
    let id = acme.id;
    queue.assert_pushed_where::<DeleteTenant>(|job| job.tenant_id == id && job.queue() == "tenancy");

    let actions: Vec<_> = audit_trail(&sam, "tenant", id)
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(actions, ["tenants.deleted", "tenants.suspended"]);
    Ok(())
}

/// The note goes into the audit log inside the change's own transaction, so a change the log can't take isn't made.
#[laravel::test]
async fn a_change_the_audit_log_cannot_take_is_not_made(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let acme = tenant("acme", TenantStatus::Active).await?;
    let queue = queue::fake();
    db::query!("ALTER TABLE audit_entries ADD CONSTRAINT takes_nothing CHECK (false) NOT VALID")
        .update()
        .await?;

    app.post(format!("/super-admin/tenants/{}/suspension", acme.id))
        .acting_as(&sam)
        .await
        .assert_server_error();
    app.post("/super-admin/tenants")
        .acting_as(&sam)
        .form([("slug", "globex"), ("name", "Globex")])
        .await
        .assert_server_error();

    assert_eq!(status_of(acme.id).await?, TenantStatus::Active);
    assert!(!Tenant::query().filter(Tenant::slug.eq("globex")).exists().await?);
    queue.assert_nothing_pushed();
    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn through_mcp_only_a_super_admin_finds_the_tools_and_an_active_tenant_stays(
    app: Application,
) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let ada = create!(User::factory() { name: "Ada" }).await?;
    ada.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&ada).await?;
    let acme = tenant("acme", TenantStatus::Active).await?;
    let queue = queue::fake();

    let everyday = mcp_token(&sam, &[Area::Profile], false).await?;
    let whole = mcp_token(&sam, &[Area::Profile, Area::Tenants], false).await?;
    let ada_token = mcp_token(&ada, &[Area::Profile], false).await?;
    // A reading token of the tenants' area, from someone who is no super admin any more, shows no tenant.
    let mut ben = create!(User::factory().super_admin() { name: "Ben" }).await?;
    ben.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&ben).await?;
    let bens_reading = mcp_token(&ben, &[Area::Profile, Area::Tenants], true).await?;
    laravel::model::update!(ben { is_super_admin: false }).await?;
    // A service account that acts as a super admin doesn't reach the tenants' area: the tools answer only a person.
    let robot = create!(ServiceAccount::factory() { name: "Wartung", may_act_as_super_admin: true }).await?;
    assert!(!robot.may_reach(Area::Tenants, Reach::Granting).await?);
    let robots = mcp_token(&robot, &[Area::SuperAdmin], false).await?;
    let supers = mcp_token(&sam, &[Area::Profile, Area::SuperAdmin], false).await?;
    for token in [&everyday, &ada_token, &bens_reading, &robots, &supers] {
        let seen = mcp_tools(&app, token).await;
        assert!(!seen.iter().any(|tool| tool.starts_with("tenant")), "{seen:?}");
    }
    for token in [&bens_reading, &robots] {
        for (tool, arguments) in [
            ("tenants_list", json!({})),
            ("tenant_show", json!({ "tenant": acme.id })),
        ] {
            let refused = mcp(
                &app,
                token,
                "tools/call",
                json!({ "name": tool, "arguments": arguments }),
            )
            .await
            .json();
            assert_eq!(
                refused["error"]["message"],
                json!(format!("Unknown tool: {tool}")),
                "{refused}"
            );
        }
    }
    let tools = mcp_tools(&app, &whole).await;
    assert!(tools.contains(&"tenant_delete".to_owned()), "{tools:?}");

    let refused = mcp_call(
        &app,
        &whole,
        "tenant_delete",
        json!({ "tenant": acme.id, "confirmation": "acme" }),
    )
    .await;
    assert_eq!(refused["isError"], json!(true), "{refused}");
    assert!(refused["structuredContent"]["errors"]["tenant"].is_array(), "{refused}");
    assert_eq!(status_of(acme.id).await?, TenantStatus::Active);
    queue.assert_nothing_pushed();
    assert_eq!(audit_trail(&sam, "tenant", acme.id).await?.len(), 0);

    let shown = mcp_call(&app, &whole, "tenant_show", json!({ "tenant": acme.id })).await;
    assert_eq!(shown["structuredContent"]["tenant"]["slug"], json!("acme"), "{shown}");
    Ok(())
}

/// Each tool's description is in both languages, and no description is left for a tool that is gone: the translations
/// test can't see the keys, which `TenantHolder::describe` builds from the tools' names.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn every_tool_of_the_console_is_described_in_both_languages(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let token = mcp_token(&sam, &[Area::Profile, Area::Tenants], false).await?;
    let mut tools: Vec<String> = mcp_tools(&app, &token)
        .await
        .into_iter()
        .filter(|tool| tool.starts_with("tenant"))
        .collect();
    tools.sort();

    for locale in ["de", "en"] {
        let path = format!("{}/lang/{locale}/tenancy/tenants.json", env!("CARGO_MANIFEST_DIR"));
        let described: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        let mut keys: Vec<String> = described["mcp"]
            .as_object()
            .into_iter()
            .flat_map(|tools| tools.keys().cloned())
            .collect();
        keys.sort();
        assert_eq!(keys, tools, "{path}");
    }
    Ok(())
}

/// A deleted tenant's files go with it, and only its own: another tenant's folder stays, and a second run, as when the
/// tenant is deleted once more, does no harm.
#[laravel::test]
async fn a_deleted_tenants_files_go_and_no_others(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    storage::put("tenants/7/avatars/anna.webp", b"webp".to_vec()).await?;
    storage::put("tenants/8/avatars/bob.webp", b"webp".to_vec()).await?;

    for _ in 0..2 {
        app.job(DeleteTenantFiles { tenant_id: 7 }).await.assert_succeeded();
        assert!(!storage::exists("tenants/7/avatars/anna.webp").await?);
        assert!(storage::exists("tenants/8/avatars/bob.webp").await?);
    }

    Ok(())
}
