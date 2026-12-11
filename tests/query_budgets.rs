//! How many queries each page and MCP call runs of its own, with the switches in the database as in production. The
//! budgets are exact, so a change that needs more says why here, and one that needs fewer lowers them.
//!
//! Signed in, every page reads the switches with one query and the visitor's permissions with another, a super admin's
//! none, and for whoever manages others, who needs a second factor, whether it is on; each MCP call reads its own
//! switch, its token and holder, the other switches, the holder's permissions and, for a manager, the second factor. A
//! form that asks for a confirmed password first reads whether that takes a code as well, and each list of people reads
//! whose second factor is on with one query. A guest's sign-in page reads its settings one by one. Sessions and the cache
//! stay in memory: their queries are the framework's, the same on every request, and the lottery that prunes them would
//! make the counts vary.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "notes")]
use app::models::Note;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::User;
use app::modules::fixture;
#[cfg(feature = "notes")]
use app::permissions::MANAGE_NOTES;
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS, USE_MCP};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, VIEW_AUDIT};
use app::testing::count_queries;
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role};

// With MCP, the profile also reads one's own tokens and whether MCP is on, and an account's form its tokens and their
// clients; a build without it asks neither.
const PROFILE: usize = if cfg!(feature = "mcp") { 5 } else { 3 };
const PROFILE_OF_ADMINISTRATOR: usize = if cfg!(feature = "mcp") { 6 } else { 4 };
const USERS_EDIT: usize = if cfg!(feature = "mcp") { 13 } else { 11 };

async fn administrator() -> laravel::Result<User> {
    let admin = User::factory().create().await?;
    for permission in [
        MANAGE_USERS,
        MANAGE_ROLES,
        #[cfg(feature = "mcp")]
        MANAGE_SERVICE_ACCOUNTS,
        #[cfg(feature = "mcp")]
        MANAGE_MCP,
        #[cfg(feature = "mcp")]
        USE_MCP,
    ] {
        admin.give_permission(&permission).await?;
    }
    app::testing::with_second_factor(&admin).await?;

    Ok(admin)
}

/// The queries of a second visit: the first stores what a first visit stores, such as a switch's default.
async fn queries_of(app: &Application, queries: &Arc<AtomicUsize>, me: Option<&User>, path: &str) -> usize {
    for _ in 0..2 {
        queries.swap(0, Ordering::SeqCst);
        let request = app.get(path);
        let response = match me {
            Some(me) => request.acting_as(me).await,
            None => request.await,
        };
        assert!(response.status().is_success(), "{path}: {}", response.status());
    }

    queries.swap(0, Ordering::SeqCst)
}

async fn assert_budgets(app: &Application, me: Option<&User>, budgets: &[(&str, usize)]) {
    let queries = count_queries();
    let mut off = Vec::new();
    for &(path, budget) in budgets {
        let used = queries_of(app, &queries, me, path).await;
        if used != budget {
            off.push(format!("{path}: {used} queries, budget {budget}"));
        }
    }

    assert!(off.is_empty(), "\n{}", off.join("\n"));
}

#[laravel::test(app = app::testing::working)]
async fn guests(app: Application) -> laravel::Result<()> {
    assert_budgets(&app, None, &[("/login", 5)]).await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn users(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    #[cfg(feature = "mcp")]
    user.give_permission(&USE_MCP).await?;

    assert_budgets(&app, Some(&user), &[("/profile", PROFILE)]).await;

    Ok(())
}

#[cfg(feature = "notes")]
#[laravel::test(app = app::testing::working)]
async fn note_keepers(app: Application) -> laravel::Result<()> {
    let user = app::testing::note_keeper().await?;
    #[cfg(feature = "mcp")]
    user.give_permission(&USE_MCP).await?;
    let others = User::factory().count(3).create().await?;
    for author in &others {
        for title in ["Einkauf", "Urlaub"] {
            create!(Note {
                title,
                created_by: Some(author.id),
            })
            .await?;
        }
    }
    let note = Note::factory().create().await?;

    assert_budgets(
        &app,
        Some(&user),
        &[
            // The fourth counts the notes, the fifth reads a page of them, the sixth all their authors at once.
            ("/notes", 6),
            ("/notes/create", 3),
            (&format!("/notes/{}/edit", note.id), 4),
        ],
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn administrators(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    #[cfg(feature = "notes")]
    admin.give_permission(&MANAGE_NOTES).await?;
    #[cfg(feature = "notes")]
    app::testing::with_notes().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = User::factory().create().await?;
    bob.assign_role(&sales).await?;
    // So the token list has a holder to name, and several tokens, which cost no more than one...
    #[cfg(feature = "mcp")]
    for _ in 0..3 {
        mcp_token(&bob, &[Area::Profile], false).await?;
    }

    assert_budgets(
        &app,
        Some(&admin),
        &[
            // An empty list of notes has no authors to read.
            #[cfg(feature = "notes")]
            ("/notes", 5),
            ("/profile", PROFILE_OF_ADMINISTRATOR),
            ("/administration/users", 9),
            ("/administration/users/create", 6),
            // With MCP, the eleventh reads the clients of all of Bob's tokens at once.
            (&format!("/administration/users/{}/edit", bob.id), USERS_EDIT),
            ("/administration/roles", 5),
            ("/administration/roles/create", 3),
            // The sixth asks whether people hold the role, so the page asks for the password only then.
            (&format!("/administration/roles/{}/edit", sales.id), 6),
        ],
    )
    .await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn administrators_of_mcp(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let bob = User::factory().create().await?;
    let robot = ServiceAccount::factory().create().await?;
    // So the token list has a holder to name, and several tokens, which cost no more than one...
    for _ in 0..3 {
        mcp_token(&bob, &[Area::Profile], false).await?;
    }
    // So the log names who made a change in the browser, which asks whom to hide...
    laravel_rust_mcp_access::record_from_browser(&admin, &robot, "service_account_tokens_create", json!({})).await?;

    assert_budgets(
        &app,
        Some(&admin),
        &[
            ("/administration/service-accounts", 8),
            // The twelfth asks whether the visitor's own second factor is on, as issuing tokens needs it; with OAuth,
            // the thirteenth reads the account's clients.
            (
                &format!("/administration/service-accounts/{}/edit", robot.id),
                if cfg!(feature = "oauth") { 13 } else { 12 },
            ),
            // The ninth reads the clients of the whole page.
            ("/administration/mcp/tokens", 9),
            ("/administration/mcp/actions", 8),
            (
                &format!("/administration/mcp/actions?holder=service_account:{}", robot.id),
                9,
            ),
        ],
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn own_account_security(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    #[cfg(feature = "mcp")]
    user.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&user).await?;

    assert_budgets(
        &app,
        Some(&user),
        &[
            ("/profile/security", if cfg!(feature = "passkeys") { 8 } else { 6 }),
            ("/profile/security-log", 3),
            ("/profile/devices", 3),
            ("/profile/two-factor", 4),
            #[cfg(feature = "passkeys")]
            ("/profile/passkeys", 3),
            #[cfg(feature = "oauth")]
            ("/oauth/connections", 4),
        ],
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn audit_and_security_log_readers(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    admin.give_permission(&VIEW_AUDIT).await?;
    app::testing::with_fixture().await?;
    fixture::MODULE.switch(false).await?;
    let entry = laravel_rust_audit::list(&admin, &laravel_rust_audit::AuditFilter::default())
        .await?
        .into_items()
        .remove(0);

    assert_budgets(
        &app,
        Some(&admin),
        &[
            ("/administration/audit", 4),
            (&format!("/administration/audit/{}", entry.id), 4),
            ("/administration/security-log", 5),
        ],
    )
    .await;

    Ok(())
}

#[cfg(feature = "monitor")]
#[laravel::test(app = app::testing::working)]
async fn monitor(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    laravel_rust_monitor::activate().await?;

    assert_budgets(
        &app,
        Some(&root),
        &[
            ("/super-admin/monitor", 4),
            ("/super-admin/monitor/issues", 3),
            ("/super-admin/monitor/jobs", 4),
            ("/super-admin/monitor/routes", 3),
            ("/super-admin/monitor/queries", 3),
        ],
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn super_admins(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    #[cfg(feature = "notes")]
    app::testing::with_notes().await?;

    assert_budgets(
        &app,
        Some(&root),
        &[
            #[cfg(feature = "notes")]
            ("/notes", 4),
            ("/profile", PROFILE),
            ("/administration/users", 8),
            #[cfg(feature = "mcp")]
            ("/administration/mcp/tokens", 4),
            ("/super-admin/modules", 2),
            ("/super-admin/theme", 2),
            ("/super-admin/authentication", 3),
            ("/super-admin/mail", 2),
            #[cfg(feature = "mcp")]
            ("/super-admin/mcp/settings", 2),
        ],
    )
    .await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn mcp_calls(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let token = mcp_token(
        &admin,
        &[
            Area::Profile,
            Area::Users,
            Area::Roles,
            Area::ServiceAccounts,
            Area::Mcp,
        ],
        false,
    )
    .await?;
    let budgets = [
        ("tools/list", json!({}), 6),
        ("tools/call", json!({ "name": "profile_get", "arguments": {} }), 6),
        ("tools/call", json!({ "name": "users_list", "arguments": {} }), 11),
        (
            "tools/call",
            json!({ "name": "users_get", "arguments": { "user": admin.id } }),
            10,
        ),
        ("tools/call", json!({ "name": "roles_list", "arguments": {} }), 7),
        ("tools/call", json!({ "name": "permissions_list", "arguments": {} }), 6),
        (
            "tools/call",
            json!({ "name": "service_accounts_list", "arguments": {} }),
            9,
        ),
        // The tenth reads the clients of the whole page, as the page does.
        ("tools/call", json!({ "name": "mcp_tokens_list", "arguments": {} }), 10),
        ("tools/call", json!({ "name": "mcp_actions_list", "arguments": {} }), 7),
    ];

    let queries = count_queries();
    let mut off = Vec::new();
    for (method, params, budget) in budgets {
        let mut used = 0;
        for _ in 0..2 {
            queries.swap(0, Ordering::SeqCst);
            let answer = mcp(&app, &token, method, params.clone()).await.json();
            assert!(
                answer.get("error").is_none() && answer["result"]["isError"] != true,
                "{params}: {answer}"
            );
            used = queries.swap(0, Ordering::SeqCst);
        }
        if used != budget {
            off.push(format!("{method} {params}: {used} queries, budget {budget}"));
        }
    }

    assert!(off.is_empty(), "\n{}", off.join("\n"));

    Ok(())
}
