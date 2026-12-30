//! How many queries each page and MCP call runs of its own, with the switches in the database as in production. The
//! budgets are exact, so a change that needs more says why here, and one that needs fewer lowers them.
//!
//! Signed in, every page reads the switches with one query and the visitor's permissions with another, a super admin's
//! none, and for whoever manages others, who needs a second factor, whether it is on; each MCP call reads its own
//! switch, its token and holder, the other switches, the holder's permissions and, for a manager, the second factor. A
//! form that asks for a confirmed password first reads whether that takes a code as well, and each list of people reads
//! whose second factor is on with one query. A guest's sign-in page reads its settings one by one. Sessions and the
//! cache stay in memory: their queries are the framework's, the same on every request, and the lottery that prunes them
//! would make the counts vary.

mod common;

use std::sync::atomic::Ordering;

#[cfg(feature = "oauth")]
use app::http::handlers::service_accounts;
use app::http::handlers::users;
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "notes")]
use app::models::Note;
#[cfg(feature = "oauth")]
use app::models::SERVICE_ACCOUNT;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::User;
use app::modules::fixture;
#[cfg(feature = "notes")]
use app::permissions::MANAGE_NOTES;
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS, USE_MCP};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, VIEW_AUDIT};
use app::testing::{SESSION_READ, SESSION_WRITE, assert_budgets, assert_json_budgets, count_queries};
#[cfg(feature = "mcp")]
use app::testing::{assert_mcp_budgets, mcp_token};
use laravel::db;
#[cfg(feature = "monitor")]
use laravel::db::values;
use laravel::model::create;
use laravel::testing::prelude::*;
#[cfg(feature = "oauth")]
use laravel_rust_api_tokens::HasApiTokens;
#[cfg(feature = "oauth")]
use laravel_rust_oauth::Client;
use laravel_rust_permissions::{HasPermissions, Role};

// With MCP, the profile also reads one's own tokens and whether MCP is on, and an account's form its tokens and their
// clients; a build without it asks neither.
const PROFILE: usize = if cfg!(feature = "mcp") { 5 } else { 3 };
// One who has to have a second factor: whether they have one comes with the confirmation's query.
const PROFILE_OF_SUPER_ADMIN: usize = if cfg!(feature = "mcp") { 4 } else { 2 };
const PROFILE_OF_ADMINISTRATOR: usize = if cfg!(feature = "mcp") { 5 } else { 3 };
const USERS_EDIT: usize = if cfg!(feature = "mcp") { 12 } else { 10 };

async fn administrator() -> laravel::Result<User> {
    User::factory()
        .with_permissions([
            MANAGE_USERS,
            MANAGE_ROLES,
            #[cfg(feature = "mcp")]
            MANAGE_SERVICE_ACCOUNTS,
            #[cfg(feature = "mcp")]
            MANAGE_MCP,
            #[cfg(feature = "mcp")]
            USE_MCP,
        ])
        .with_second_factor()
        .create()
        .await
}

/// Data of every kind the pages list, made once before a budget is counted and once more before it is counted again:
/// people, one with two roles, one with one, a super admin and one with none, each with an entry of their own in the
/// security log and the audit log, a note and, with MCP, a token, and a service account with a role and a token. A
/// query per row, per role or per holder would show as a change of the budget the second time.
async fn more_of_everything(round: &str) -> laravel::Result<()> {
    let auditors = create!(Role {
        name: format!("Prüfung {round}")
    })
    .await?;
    auditors.sync_permissions(&[VIEW_AUDIT]).await?;
    let managers = create!(Role {
        name: format!("Verwaltung {round}")
    })
    .await?;
    managers.sync_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?;
    let people = [
        User::factory().create().await?,
        User::factory().create().await?,
        User::factory().super_admin().create().await?,
        User::factory().create().await?,
    ];
    people[0].assign_role(&auditors).await?;
    people[0].assign_role(&managers).await?;
    people[1].assign_role(&managers).await?;
    for person in &people {
        db::query!(
            "INSERT INTO authentication_events (user_id, kind, ip, created_at)
                VALUES ({person.id}, 'signed_in', '203.0.113.9', now())"
        )
        .update()
        .await?;
        db::query!(
            "INSERT INTO audit_entries (occurred_at, action, subject_type, subject_id, subject_label, actor_type,
                actor_id, actor_label, changes)
                VALUES (now(), 'updated', 'user', {person.id}, {person.name}, 'user', {person.id}, {person.name}, '[]')"
        )
        .update()
        .await?;
        #[cfg(feature = "notes")]
        create!(Note {
            title: "Notiz",
            created_by: Some(person.id),
        })
        .await?;
        #[cfg(feature = "mcp")]
        {
            person.give_permission(&USE_MCP).await?;
            mcp_token(person, &[Area::Profile], false).await?;
        }
    }
    #[cfg(feature = "mcp")]
    {
        let robot = create!(ServiceAccount::factory() { name: format!("Abgleich {round}") }).await?;
        robot.assign_role(&managers).await?;
        robot.give_permission(&USE_MCP).await?;
        mcp_token(&robot, &[Area::Users], false).await?
    };

    Ok(())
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

    Box::pin(more_of_everything("a")).await?;
    let budgets = [
        // The third counts the notes, the fourth reads a page of them, the fifth all their authors at once.
        ("/notes", 5),
        ("/notes/create", 2),
        (&format!("/notes/{}/edit", note.id), 3),
    ];

    assert_budgets(&app, Some(&user), &budgets).await;
    Box::pin(more_of_everything("b")).await?;
    assert_budgets(&app, Some(&user), &budgets).await;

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
    // So the token list has a holder to name, and several tokens, which cost no more than one.
    #[cfg(feature = "mcp")]
    for _ in 0..3 {
        mcp_token(&bob, &[Area::Profile], false).await?;
    }

    Box::pin(more_of_everything("a")).await?;
    let budgets = [
        // The notes counted, a page of them and all their authors at once, as for whoever keeps notes.
        #[cfg(feature = "notes")]
        ("/notes", 6),
        ("/profile", PROFILE_OF_ADMINISTRATOR),
        ("/administration/users", 8),
        ("/administration/users/create", 5),
        // With MCP, one query reads the clients of all of Bob's tokens at once.
        (&format!("/administration/users/{}/edit", bob.id), USERS_EDIT),
        ("/administration/roles", 5),
        ("/administration/roles/create", 3),
        // The sixth asks whether people hold the role, so the page asks for the password only then.
        (&format!("/administration/roles/{}/edit", sales.id), 6),
    ];

    assert_budgets(&app, Some(&admin), &budgets).await;
    Box::pin(more_of_everything("b")).await?;
    assert_budgets(&app, Some(&admin), &budgets).await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn administrators_of_mcp(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let bob = User::factory().create().await?;
    let robot = ServiceAccount::factory().create().await?;
    // So the token list has a holder to name, and several tokens, which cost no more than one.
    for _ in 0..3 {
        mcp_token(&bob, &[Area::Profile], false).await?;
    }
    // So the log names who made a change in the browser, which asks whom to hide.
    laravel_rust_mcp_access::record_from_browser(&admin, &robot, "service_account_tokens_create", json!({})).await?;

    Box::pin(more_of_everything("a")).await?;
    let budgets = [
        ("/administration/service-accounts", 8),
        // Whether the visitor's own second factor is on, as issuing tokens needs it, comes with the confirmation's
        // query; with OAuth, the twelfth reads the account's clients.
        (
            &format!("/administration/service-accounts/{}/edit", robot.id),
            if cfg!(feature = "oauth") { 12 } else { 11 },
        ),
        // The ninth reads the clients of the whole page.
        // The ninth reads the clients of the whole page; the tokens' holders and what their roles grant come once for
        // the people and once for the service accounts.
        ("/administration/mcp/tokens", 11),
        ("/administration/mcp/actions", 8),
        (
            &format!("/administration/mcp/actions?holder=service_account:{}", robot.id),
            9,
        ),
    ];

    assert_budgets(&app, Some(&admin), &budgets).await;
    Box::pin(more_of_everything("b")).await?;
    assert_budgets(&app, Some(&admin), &budgets).await;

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
            // Both list the devices, which a session in the database reads from its table.
            (
                "/profile/security",
                if cfg!(feature = "passkeys") { 8 } else { 6 } + SESSION_READ,
            ),
            ("/profile/security-log", 3),
            ("/profile/devices", 3 + SESSION_READ),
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

// A script that asks for JSON gets no frame, so it saves the read of the visitor's permissions for the navigation; the
// devices and the security log read them for themselves, what roles grant with a query of its own, at one cost however
// many roles grant them.
#[laravel::test(app = app::testing::working)]
async fn json_requests(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app::testing::with_second_factor(&user).await?;
    Box::pin(more_of_everything("a")).await?;
    holding_roles(&user, "a").await?;
    let budgets = [
        ("/profile/security-log", 4),
        ("/profile/devices", 4 + SESSION_READ),
        ("/profile/two-factor", 3),
        #[cfg(feature = "passkeys")]
        ("/profile/passkeys", 2),
    ];

    assert_json_budgets(&app, Some(&user), &budgets).await;
    Box::pin(more_of_everything("b")).await?;
    holding_roles(&user, "b").await?;
    assert_json_budgets(&app, Some(&user), &budgets).await;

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

    // The log asks for the super admins it hides from this administrator, as the user list does.
    Box::pin(more_of_everything("a")).await?;
    let budgets = [
        ("/administration/audit", 5),
        (&format!("/administration/audit/{}", entry.id), 5),
        // The entries are read only once the count found any.
        ("/administration/security-log", 6),
    ];

    assert_budgets(&app, Some(&admin), &budgets).await;
    Box::pin(more_of_everything("b")).await?;
    assert_budgets(&app, Some(&admin), &budgets).await;

    Ok(())
}

/// Gives `user` the roles [`more_of_everything`] made in `round`.
async fn holding_roles(user: &User, round: &str) -> laravel::Result<()> {
    for name in ["Prüfung", "Verwaltung"] {
        let role = Role::query()
            .filter(Role::name.eq(format!("{name} {round}")))
            .first_or_fail()
            .await?;
        user.assign_role(&role).await?;
    }

    Ok(())
}

/// The monitor's second state: errors of requests and of jobs, open and resolved by two different people, whose names
/// the pages show.
#[cfg(feature = "monitor")]
async fn more_issues() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let resolvers = [User::factory().create().await?, User::factory().create().await?];
    for (kind, resolver) in [
        ("request", None),
        ("request", Some(&resolvers[0])),
        ("job", None),
        ("job", Some(&resolvers[1])),
    ] {
        let fingerprint = laravel_rust_support::random_token(64)?;
        db::table("monitor_issues")
            .insert(values! {
                kind: kind, fingerprint: fingerprint, exception_type: "std::io::Error",
                code_location: "src/http/handlers/users.rs:84", message: "order ? not found", method: "GET",
                origin: "/orders", occurrences: 3, first_seen_at: now, last_seen_at: now,
                resolved_at: resolver.map(|_| now), resolved_by: resolver.map(|resolver| resolver.id),
            })
            .await?;
    }

    Ok(())
}

#[cfg(feature = "monitor")]
#[laravel::test(app = app::testing::working)]
async fn monitor(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    laravel_rust_monitor::activate().await?;
    more_issues().await?;

    let budgets = [
        ("/super-admin/monitor", 4),
        // The fourth reads the names of whoever resolved an error, all at once.
        ("/super-admin/monitor/issues", 4),
        ("/super-admin/monitor/jobs", 4),
        ("/super-admin/monitor/routes", 3),
        ("/super-admin/monitor/queries", 3),
    ];

    assert_budgets(&app, Some(&root), &budgets).await;
    more_issues().await?;
    assert_budgets(&app, Some(&root), &budgets).await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn super_admins(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    #[cfg(feature = "notes")]
    app::testing::with_notes().await?;

    Box::pin(more_of_everything("a")).await?;
    let budgets = [
        // The notes counted, a page of them and all their authors at once.
        #[cfg(feature = "notes")]
        ("/notes", 5),
        ("/profile", PROFILE_OF_SUPER_ADMIN),
        ("/administration/users", 7),
        #[cfg(feature = "mcp")]
        // As for an administrator, though a super admin's own permissions aren't read.
        ("/administration/mcp/tokens", 10),
        ("/super-admin/modules", 2),
        ("/super-admin/theme", 2),
        ("/super-admin/authentication", 2),
        ("/super-admin/mail", 2),
        #[cfg(feature = "mcp")]
        ("/super-admin/mcp/settings", 2),
    ];

    assert_budgets(&app, Some(&root), &budgets).await;
    Box::pin(more_of_everything("b")).await?;
    assert_budgets(&app, Some(&root), &budgets).await;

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
    Box::pin(more_of_everything("a")).await?;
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
            10,
        ),
        // The tenth reads the clients of the whole page, as the page does.
        ("tools/call", json!({ "name": "mcp_tokens_list", "arguments": {} }), 11),
        ("tools/call", json!({ "name": "mcp_actions_list", "arguments": {} }), 7),
    ];

    assert_mcp_budgets(&app, &token, budgets.clone()).await;
    Box::pin(more_of_everything("b")).await?;
    // Past the minute, so the token's calls of the first round don't count against its limit.
    app.travel(61.seconds());
    assert_mcp_budgets(&app, &token, budgets).await;

    Ok(())
}

// A change that leaves roles and permissions out doesn't hold the account for granting, neither before the
// transaction nor in it. A service account's change holds its row first, one query of its own, and checks what it
// grants once, under that lock.
#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn mcp_changes(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let token = mcp_token(&admin, &[Area::Users, Area::ServiceAccounts], false).await?;
    let bob = User::factory().create().await?;
    let robot = ServiceAccount::factory().create().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let budgets = [
        (
            "tools/call",
            json!({ "name": "users_update", "arguments": { "user": bob.id, "name": "Bob" } }),
            // One of them holds the account and one reads its permissions again, to decide on it as it is by then. The
            // address it leaves out isn't looked up.
            18,
        ),
        (
            "tools/call",
            json!({ "name": "service_accounts_update", "arguments": { "service_account": robot.id, "name": "Import" } }),
            // The answer lists the account's OAuth clients in a build with them.
            // The name it already has isn't looked up.
            if cfg!(feature = "oauth") { 18 } else { 17 },
        ),
        (
            "tools/call",
            json!({ "name": "service_accounts_update", "arguments": {
                "service_account": robot.id, "name": "Import", "roles": [sales.id], "permissions": [USE_MCP.name()],
            } }),
            // Counted once the account holds both, so nothing is given and only the check is left.
            if cfg!(feature = "oauth") { 25 } else { 24 },
        ),
    ];

    assert_mcp_budgets(&app, &token, budgets).await;

    // Both lists given together, as in the browser.
    let other = ServiceAccount::factory().create().await?;
    let queries = count_queries();
    queries.swap(0, Ordering::SeqCst);
    let given = json!({
        "service_account": other.id, "name": "Export", "roles": [sales.id], "permissions": [USE_MCP.name()],
    });
    app::testing::mcp_call(&app, &token, "service_accounts_update", given).await;
    let used = queries.swap(0, Ordering::SeqCst);
    assert_eq!(used, if cfg!(feature = "oauth") { 44 } else { 43 });

    Ok(())
}

// An account's roles and direct permissions saved together hold the roles, then the account, once, and tell one
// change, where the two set one after the other cost five queries more. The account's row is held once and its
// permissions are read once more, to decide on the account as it is by then. What it holds is read before and again
// under the lock, so a role someone gave or took since the form opened stays; the address the form leaves out isn't
// looked up.
#[laravel::test(app = app::testing::working)]
async fn access_changes(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = User::factory().create().await?;
    let confirmed = common::with_sudo(&app, &admin, "password").await;
    let queries = count_queries();

    let mut used = Vec::new();
    let given = (json!([sales.id]), json!([MANAGE_ROLES.name()]));
    let nothing = (json!([]), json!([]));
    for ((roles, permissions), (roles_seen, permissions_seen)) in [(&given, &nothing), (&nothing, &given)] {
        queries.swap(0, Ordering::SeqCst);
        app.put(route!(users::update, &bob)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .json(json!({
                "name": "Bob",
                "roles": roles, "roles_seen": roles_seen,
                "permissions": permissions, "permissions_seen": permissions_seen,
            }))
            .await
            .assert_redirect_to(route!(users::index)?);
        used.push(queries.swap(0, Ordering::SeqCst));
    }

    // The toast it redirects with is written into the session.
    let session = SESSION_READ + SESSION_WRITE;
    assert_eq!(used, [41 + session, 27 + session]);

    Ok(())
}

// A service account's new OAuth client, its new token, the revocation of a token and its deletion each hold the account
// first, one query of its own; issuing the token holds it once more, and the revocation reads the token once more under
// it. The account holds a role, and when it is deleted, the token and the client made here; the last one two more of
// each. A further client adds its event, noted in the audit log, a further role or token nothing. The first change
// stores a switch it reads, once, so the counting starts with the second account.
#[cfg(feature = "oauth")]
#[laravel::test(app = app::testing::working)]
async fn service_account_changes(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let confirmed = common::with_sudo(&app, &admin, "password").await;
    let queries = count_queries();

    let mut used = Vec::new();
    for (round, more) in [("0", 0), ("1", 0), ("2", 2)] {
        Box::pin(more_of_everything(round)).await?;
        let robot = create!(ServiceAccount::factory() { name: format!("Import {round}") }).await?;
        for one in 0..=more {
            let role = create!(Role {
                name: format!("Import {round}.{one}")
            })
            .await?;
            role.sync_permissions(&[MANAGE_USERS, USE_MCP]).await?;
            robot.assign_role(&role).await?;
        }
        for _ in 0..more {
            mcp_token(&robot, &[Area::Users], false).await?;
            Client::acting_for(&robot, "Weekly")?.await?;
        }
        queries.swap(0, Ordering::SeqCst);
        app.post(route!(service_accounts::oauth_clients::store, &robot)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .form([("name", "Nightly")])
            .await
            .assert_redirect();
        let client = queries.swap(0, Ordering::SeqCst);
        app.post(route!(service_accounts::mcp_tokens::store, &robot)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .form([
                ("name", "Laptop"),
                ("expires_in_days", "90"),
                ("access", "read"),
                ("areas[]", "users"),
                ("current_password", "password"),
            ])
            .await
            .assert_redirect();
        let token = queries.swap(0, Ordering::SeqCst);
        app.assert_database_has(
            "api_tokens",
            json!({ "holder_type": SERVICE_ACCOUNT, "holder_id": robot.id, "name": "Laptop" }),
        )
        .await;
        mcp_token(&robot, &[Area::Users], false).await?;
        let spare = robot
            .tokens()
            .await?
            .into_iter()
            .map(|token| token.id)
            .max()
            .unwrap_or_default();
        queries.swap(0, Ordering::SeqCst);
        app.delete(route!(service_accounts::mcp_tokens::destroy, &robot, spare)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .await
            .assert_redirect();
        let revoked = queries.swap(0, Ordering::SeqCst);
        app.delete(route!(service_accounts::destroy, &robot)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .await
            .assert_redirect_to(route!(service_accounts::index)?);
        used.push((client, token, revoked, queries.swap(0, Ordering::SeqCst)));
    }

    let session = SESSION_READ + SESSION_WRITE;
    assert_eq!(used[1], (15 + session, 19 + session, 18 + session, 33 + session));
    assert_eq!(used[2], (15 + session, 19 + session, 18 + session, 33 + 2 + session));

    Ok(())
}
