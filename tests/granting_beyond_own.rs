#![cfg(feature = "mcp")]

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use app::features::MailStatus;
use app::http::handlers::{service_accounts, users};
use app::mcp::Area;
use app::models::User;
use app::models::{ServiceAccount, StoredLocale};
use app::permissions::{MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP, names};
use app::testing::{app_transaction, audit_trail, mcp_call, mcp_token};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{db, mail};
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_permissions::{HasPermissions, Role};
use serde_json::Value;

const REFUSED: &str = "Du kannst nur vergeben, was du selbst hast.";
const BROWSER_ONLY: &str = "Das geht nur im Browser.";
const HELD_BY_PEOPLE: &str = "Diese Rolle haben Personen. Ändern oder löschen lässt sie sich nur im Browser.";
const HOLDS_BEYOND: &str =
    "Dieses Konto hat Rechte, die du nicht hast. Ändern kann es nur, wer mindestens dieselben Rechte hat.";

async fn holds(user: &User, name: &str) -> laravel::Result<bool> {
    let fresh = User::find_or_fail(user.id).await?;
    Ok(names(&fresh.permissions().await?).contains(&name))
}

// Rita manages roles and uses MCP, but may not manage users.
async fn rita() -> laravel::Result<User> {
    let rita = create!(User::factory() { name: "Rita", locale: StoredLocale::stored("de") }).await?;
    rita.give_permission(&USE_MCP).await?;
    rita.give_permission(&MANAGE_ROLES).await?;
    Ok(rita)
}

// Uwe manages users and uses MCP, but may not manage roles.
async fn uwe() -> laravel::Result<User> {
    let uwe = create!(User::factory() { name: "Uwe", locale: StoredLocale::stored("de") }).await?;
    uwe.give_permission(&USE_MCP).await?;
    uwe.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&uwe).await?;
    Ok(uwe)
}

#[laravel::test]
async fn mcp_role_created_empty_then_filled_is_refused(app: Application) -> laravel::Result<()> {
    let rita = rita().await?;
    let token = mcp_token(&rita, &[Area::Roles], false).await?;

    let made = mcp_call(
        &app,
        &token,
        "roles_create",
        json!({ "name": "Leer", "permissions": [] }),
    )
    .await;
    assert_eq!(made["isError"], json!(false), "{made}");
    let leer = Role::query().filter(Role::name.eq("Leer")).first_or_fail().await?;
    rita.assign_role(&leer).await?;

    // A person holds it now, so it changes only in the browser, where Rita grants only what she holds.
    let filled = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": leer.id, "name": "Leer", "permissions": [MANAGE_USERS.name()] }),
    )
    .await;
    assert_eq!(
        filled["structuredContent"]["errors"],
        json!({ "role": [HELD_BY_PEOPLE] }),
        "{filled}"
    );
    assert!(!holds(&rita, MANAGE_USERS.name()).await?);

    Ok(())
}

#[laravel::test]
async fn foreign_role_rita_holds_swap_in_one_step_is_refused(app: Application) -> laravel::Result<()> {
    let rita = rita().await?;
    let team = create!(Role { name: "Team" }).await?;
    team.sync_permissions(&[USE_MCP, MANAGE_ROLES]).await?;
    rita.assign_role(&team).await?;
    let token = mcp_token(&rita, &[Area::Roles], false).await?;

    // take mcp.use away, add administration.users, rename, all at once
    let swapped = mcp_call(
        &app,
        &token,
        "roles_update",
        json!({ "role": team.id, "name": "Team new", "permissions": [MANAGE_ROLES.name(), MANAGE_USERS.name()] }),
    )
    .await;
    assert_eq!(
        swapped["structuredContent"]["errors"],
        json!({ "role": [HELD_BY_PEOPLE] }),
        "{swapped}"
    );
    let team = Role::find_or_fail(team.id).await?;
    assert_eq!(team.name, "Team");
    assert_eq!(names(&team.permissions().await?), ["administration.roles", "mcp.use"]);

    // the same on the page
    app.put(format!("/administration/roles/{}", team.id))
        .acting_as(&rita)
        .form([
            ("name", "Team new"),
            ("permissions[]", MANAGE_ROLES.name()),
            ("permissions[]", MANAGE_USERS.name()),
            ("current_password", "password"),
        ])
        .await
        .assert_invalid_messages(&[("permissions", REFUSED)]);
    assert!(!holds(&rita, MANAGE_USERS.name()).await?);

    // page: create empty then fill
    app.post("/administration/roles")
        .acting_as(&rita)
        .json(json!({ "name": "Leer", "permissions": [] }))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect();
    let leer = Role::query().filter(Role::name.eq("Leer")).first_or_fail().await?;
    app.put(format!("/administration/roles/{}", leer.id))
        .acting_as(&rita)
        .form([("name", "Leer"), ("permissions[]", MANAGE_USERS.name())])
        .await
        .assert_invalid_messages(&[("permissions", REFUSED)]);
    assert_eq!(names(&leer.permissions().await?), Vec::<String>::new());
    Ok(())
}

#[laravel::test]
async fn uwe_swaps_his_role_for_a_bigger_one_in_one_step(app: Application) -> laravel::Result<()> {
    let uwe = uwe().await?;
    let small = create!(Role { name: "Klein" }).await?;
    small.sync_permissions(&[USE_MCP, MANAGE_USERS]).await?;
    let big = create!(Role { name: "Groß" }).await?;
    big.sync_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?;
    uwe.assign_role(&small).await?;
    let token = mcp_token(&uwe, &[Area::Users], false).await?;

    // A token gives people no access at all.
    let swapped = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": uwe.id, "name": "Uwe", "is_active": true, "roles": [big.id],
                "permissions": [USE_MCP.name(), MANAGE_USERS.name()] }),
    )
    .await;
    assert_eq!(
        swapped["structuredContent"]["errors"],
        json!({ "roles": [BROWSER_ONLY], "permissions": [BROWSER_ONLY] }),
        "{swapped}"
    );
    assert!(!holds(&uwe, MANAGE_ROLES.name()).await?);

    // ...and the page, with his password, only what he holds himself, to himself.
    app.put(format!("/administration/users/{}", uwe.id))
        .with_cookies_from(&common::with_sudo(&app, &uwe, "password").await)
        .acting_as(&uwe)
        .form([
            ("name", "Uwe"),
            ("email", uwe.email.as_str()),
            ("is_active", "1"),
            ("roles[]", &small.id.to_string()),
            ("permissions[]", MANAGE_ROLES.name()),
        ])
        .await
        .assert_invalid_messages(&[("permissions", REFUSED)]);
    assert!(!holds(&uwe, MANAGE_ROLES.name()).await?);

    // ...and to others.
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    app.put(format!("/administration/users/{}", bob.id))
        .with_cookies_from(&common::with_sudo(&app, &uwe, "password").await)
        .acting_as(&uwe)
        .form([
            ("name", "Bob"),
            ("email", "bob@example.com"),
            ("is_active", "1"),
            ("roles[]", &big.id.to_string()),
        ])
        .await
        .assert_invalid_messages(&[("roles", REFUSED)]);
    assert!(bob.roles().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_super_admin_token_without_the_area_grants_nothing_it_does_not_hold(app: Application) -> laravel::Result<()> {
    let sam =
        create!(User::factory() { name: "Sam", is_super_admin: true, locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&sam).await?;
    sam.give_permission(&USE_MCP).await?;
    sam.give_permission(&MANAGE_ROLES).await?;
    let token = mcp_token(&sam, &[Area::Roles], false).await?;

    let made = mcp_call(
        &app,
        &token,
        "roles_create",
        json!({ "name": "Alles", "permissions": [MANAGE_USERS.name()] }),
    )
    .await;
    assert_eq!(
        made["structuredContent"]["errors"],
        json!({ "permissions": [REFUSED] }),
        "{made}"
    );

    let full = mcp_token(&sam, &[Area::Roles, Area::SuperAdmin], false).await?;
    let made = mcp_call(
        &app,
        &full,
        "roles_create",
        json!({ "name": "Alles", "permissions": [MANAGE_USERS.name()] }),
    )
    .await;
    assert_eq!(made["isError"], json!(false), "{made}");
    Ok(())
}

#[laravel::test]
async fn nobody_changes_an_account_holding_more(app: Application) -> laravel::Result<()> {
    let uwe = uwe().await?;
    let big = create!(Role { name: "Groß" }).await?;
    big.sync_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    bob.assign_role(&big).await?;
    let token = mcp_token(&uwe, &[Area::Users], false).await?;

    for (tool, arguments) in [
        (
            "users_update",
            json!({ "user": bob.id, "name": "Robert", "is_active": false, "roles": [] }),
        ),
        ("users_avatar_remove", json!({ "user": bob.id })),
    ] {
        let refused = mcp_call(&app, &token, tool, arguments).await;
        assert_eq!(
            refused["structuredContent"]["errors"],
            json!({ "user": [HOLDS_BEYOND] }),
            "{tool}: {refused}"
        );
    }
    let seen = mcp_call(&app, &token, "users_get", json!({ "user": bob.id })).await;
    assert_eq!(seen["structuredContent"]["name"], json!("Bob"), "{seen}");

    // The page shows the account, locked with the reason, and refuses every change.
    app.get(route!(users::edit, &bob)?)
        .acting_as(&uwe)
        .await
        .assert_inertia()
        .equals("user.locked", true)
        .equals("user.lacking", json!(["Rollen verwalten"]))
        .equals("user.destroy", json!(null));
    app.put(route!(users::update, &bob)?)
        .acting_as(&uwe)
        .form([("name", "Robert"), ("email", "bob@example.com")])
        .await
        .assert_forbidden();
    app.delete(route!(users::avatar::destroy, &bob)?)
        .acting_as(&uwe)
        .await
        .assert_forbidden();
    // Even after confirming who they are, it stays forbidden.
    let confirmed = common::with_sudo(&app, &uwe, "password").await;
    app.delete(format!("/administration/users/{}/two-factor", bob.id))
        .with_cookies_from(&confirmed)
        .acting_as(&uwe)
        .await
        .assert_forbidden();
    app.post(route!(users::password_link::store, &bob)?)
        .with_cookies_from(&confirmed)
        .acting_as(&uwe)
        .await
        .assert_forbidden();
    mcp_token(&bob, &[Area::Users], false).await?;
    let bobs = ApiToken::query()
        .filter(ApiToken::holder_id.eq(bob.id))
        .first_or_fail()
        .await?;
    app.delete(route!(users::mcp_tokens::destroy, &bob, &bobs)?)
        .acting_as(&uwe)
        .await
        .assert_forbidden();
    assert!(ApiToken::query().find(bobs.id).await?.is_some());

    // A request built by hand hears the reason, in Uwe's language.
    for (locale, reason) in [
        ("de", HOLDS_BEYOND),
        (
            "en",
            "This account holds permissions you don't. Only someone holding at least the same may change it.",
        ),
    ] {
        update!(User::query().filter(User::id.eq(uwe.id)) { locale: StoredLocale::stored(locale) }).await?;
        app.put(route!(users::update, &bob)?)
            .acting_as(&User::find_or_fail(uwe.id).await?)
            .json(json!({ "name": "Robert", "email": "bob@example.com" }))
            .await
            .assert_forbidden()
            .assert_json(json!({ "message": reason }));
    }

    let bob = User::find_or_fail(bob.id).await?;
    assert_eq!((bob.name.as_str(), bob.is_active), ("Bob", true));
    assert_eq!(bob.roles().await?.len(), 1);

    // ...until Uwe holds as much himself.
    uwe.give_permission(&MANAGE_ROLES).await?;
    app.get(route!(users::edit, &bob)?)
        .acting_as(&uwe)
        .await
        .assert_inertia()
        .equals("user.locked", false)
        .equals("user.lacking", json!([]));
    Ok(())
}

#[laravel::test]
async fn keeping_what_someone_has_needs_nothing_of_the_editor(app: Application) -> laravel::Result<()> {
    let uwe = uwe().await?;
    // Uwe holds what the role grants, not the role itself.
    let team = create!(Role { name: "Team" }).await?;
    team.sync_permissions(&[USE_MCP]).await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    carl.assign_role(&team).await?;
    carl.give_permission(&USE_MCP).await?;
    let token = mcp_token(&uwe, &[Area::Users], false).await?;

    let renamed = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": carl.id, "name": "Carlo", "is_active": true }),
    )
    .await;
    assert_eq!(renamed["isError"], json!(false), "{renamed}");

    app.put(route!(users::update, &carl)?)
        .with_cookies_from(&common::with_sudo(&app, &uwe, "password").await)
        .acting_as(&uwe)
        .json(json!({ "name": "Carl", "email": "carl@example.com", "roles": [], "permissions": [USE_MCP.name()] }))
        .await
        .assert_redirect();
    let carl = User::find_or_fail(carl.id).await?;
    assert_eq!(carl.name, "Carl");
    assert!(carl.roles().await?.is_empty());
    assert_eq!(names(&carl.direct_permissions().await?), [USE_MCP.name()]);
    Ok(())
}

/// `me` confirms their password and saves `account` with `body`.
async fn saved_by(app: &Application, me: &User, account: &User, body: Value) -> laravel::Result<TestResponse> {
    Ok(app
        .put(route!(users::update, account)?)
        .with_cookies_from(&common::with_sudo(app, me, "password").await)
        .acting_as(me)
        .json(body)
        .await)
}

/// A role that grants more than Uwe holds, and one that grants everything.
async fn roles_beyond_uwe() -> laravel::Result<[Role; 2]> {
    let big = create!(Role { name: "Groß" }).await?;
    big.sync_permissions(&[MANAGE_ROLES]).await?;
    let system = create!(Role {
        name: "Alles",
        is_system: true
    })
    .await?;

    Ok([big, system])
}

// What the form showed is only what the request says it showed. Claimed for a role or permission the account lacks, it
// makes sending it no change: nothing is given, and nothing is written down.
#[laravel::test]
async fn claiming_to_have_seen_what_an_account_lacks_never_gives_it(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    let uwe = uwe().await?;
    let bob = User::factory().create().await?;

    for role in roles_beyond_uwe().await? {
        saved_by(
            &app,
            &uwe,
            &bob,
            json!({
                "roles": [role.id], "roles_seen": [role.id],
                "permissions": [MANAGE_ROLES.name()], "permissions_seen": [MANAGE_ROLES.name()],
            }),
        )
        .await?
        .assert_redirect_to(route!(users::index)?);
        assert!(bob.roles().await?.is_empty(), "{}", role.name);
        assert!(bob.direct_permissions().await?.is_empty(), "{}", role.name);
    }
    assert!(
        audit_trail(&root, "user", bob.id)
            .await?
            .iter()
            .flat_map(|entry| &entry.changes)
            .all(|change| change.field != "roles" && change.field != "direct_permissions")
    );

    Ok(())
}

// ...and whatever else it claims, what the account doesn't hold yet is given only by someone who holds it, to
// themselves as well.
#[laravel::test]
async fn giving_more_than_one_holds_is_refused_whatever_the_form_claims_to_have_shown(
    app: Application,
) -> laravel::Result<()> {
    let uwe = uwe().await?;
    let bob = User::factory().create().await?;

    for role in roles_beyond_uwe().await? {
        for body in [
            json!({ "roles": [role.id] }),
            json!({ "roles": [role.id], "roles_seen": [] }),
            json!({ "roles": [role.id], "roles_seen": null }),
            json!({ "roles": [role.id], "roles_seen": [999_999] }),
        ] {
            for account in [&bob, &uwe] {
                saved_by(&app, &uwe, account, body.clone())
                    .await?
                    .assert_invalid_messages(&[("roles", REFUSED)]);
            }
        }
    }
    for body in [
        json!({ "permissions": [MANAGE_ROLES.name()] }),
        json!({ "permissions": [MANAGE_ROLES.name()], "permissions_seen": ["no.such"] }),
    ] {
        saved_by(&app, &uwe, &bob, body)
            .await?
            .assert_invalid_messages(&[("permissions", REFUSED)]);
    }

    for account in [&bob, &uwe] {
        assert!(account.roles().await?.is_empty());
        assert!(!holds(account, MANAGE_ROLES.name()).await?);
    }

    Ok(())
}

#[laravel::test]
async fn nobody_strips_an_account_holding_more_by_claiming_what_the_form_showed(
    app: Application,
) -> laravel::Result<()> {
    let uwe = uwe().await?;
    let [big, system] = roles_beyond_uwe().await?;
    let [bob, carl, dora] = [
        User::factory().create().await?,
        User::factory().create().await?,
        User::factory().create().await?,
    ];
    bob.assign_role(&big).await?;
    carl.assign_role(&system).await?;
    dora.give_permission(&MANAGE_ROLES).await?;
    let root = User::factory().super_admin().create().await?;
    root.assign_role(&big).await?;
    let stripping = json!({
        "roles": [], "roles_seen": [big.id, system.id],
        "permissions": [], "permissions_seen": [MANAGE_ROLES.name()],
    });

    for account in [&bob, &carl, &dora] {
        saved_by(&app, &uwe, account, stripping.clone())
            .await?
            .assert_forbidden();
    }
    saved_by(&app, &uwe, &root, stripping).await?.assert_not_found();

    for account in [&bob, &carl, &root] {
        assert_eq!(account.roles().await?.len(), 1);
    }
    assert!(holds(&dora, MANAGE_ROLES.name()).await?);

    Ok(())
}

// Who gives a role checks what it grants under a shared lock on its row, in the transaction that gives it: a token
// changing the role meanwhile waits for that lock (its own on the same row), and one that came first is read once it
// commits. Checked only before the transaction, a role a token fills in between would be given unchecked.
#[laravel::test(app = app::testing::working)]
async fn giving_a_role_locks_it_before_checking_what_it_grants(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let uwe = uwe().await?;
    uwe.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    let team = create!(Role { name: "Team" }).await?;
    team.sync_permissions(&[USE_MCP]).await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    let statements = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&statements);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.sql.to_lowercase());
    });
    let role = team.id.to_string();

    let browser = common::with_sudo(&app, &uwe, "password").await;
    for (path, request, giving) in [
        (
            "users.store",
            app.post(route!(users::store)?).form([
                ("name", "Ada"),
                ("email", "ada@example.com"),
                ("roles[]", role.as_str()),
            ]),
            r#"insert into "user_roles""#,
        ),
        (
            "users.update",
            app.put(route!(users::update, &carl)?).form([
                ("name", "Carl"),
                ("email", "carl@example.com"),
                ("roles[]", role.as_str()),
            ]),
            r#"insert into "user_roles""#,
        ),
        (
            "service_accounts.store",
            app.post(route!(service_accounts::store)?).form([
                ("name", "Import"),
                ("is_active", "1"),
                ("roles[]", role.as_str()),
            ]),
            r#"insert into "service_account_roles""#,
        ),
        (
            "service_accounts.update",
            app.put(route!(service_accounts::update, &robot)?)
                .form([("name", "Robot"), ("roles[]", role.as_str())]),
            r#"insert into "service_account_roles""#,
        ),
    ] {
        statements.lock().unwrap_or_else(PoisonError::into_inner).clear();
        request
            .with_cookies_from(&browser)
            .acting_as(&uwe)
            .await
            .assert_redirect();

        let statements = std::mem::take(&mut *statements.lock().unwrap_or_else(PoisonError::into_inner));
        assert_locked_before_checked_and_given(path, &statements, giving);
    }
    assert!(
        User::find_or_fail(carl.id)
            .await?
            .roles()
            .await?
            .iter()
            .any(|held| held.id == team.id)
    );
    assert!(robot.roles().await?.iter().any(|held| held.id == team.id));

    Ok(())
}

// Roles and permissions sent together are given in one change of access, under the same lock as a role alone: the
// role's row is locked, what it grants is read after the lock, and both are given before the transaction commits.
#[laravel::test(app = app::testing::working)]
async fn roles_and_permissions_together_lock_the_role_first(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let uwe = uwe().await?;
    uwe.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    let team = create!(Role { name: "Team" }).await?;
    team.sync_permissions(&[USE_MCP]).await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    let statements = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&statements);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.sql.to_lowercase());
    });

    let browser = common::with_sudo(&app, &uwe, "password").await;
    for (path, request, giving) in [
        (
            "users.store",
            app.post(route!(users::store)?).json(json!({
                "name": "Ada", "email": "ada@example.com", "roles": [team.id], "permissions": [USE_MCP.name()],
            })),
            r#"insert into "user_roles""#,
        ),
        (
            "users.update",
            app.put(route!(users::update, &carl)?).json(json!({
                "name": "Carl", "email": "carl@example.com", "roles": [team.id], "permissions": [USE_MCP.name()],
            })),
            r#"insert into "user_roles""#,
        ),
        (
            "service_accounts.store",
            app.post(route!(service_accounts::store)?).json(json!({
                "name": "Import", "is_active": true, "roles": [team.id], "permissions": [USE_MCP.name()],
            })),
            r#"insert into "service_account_roles""#,
        ),
        (
            "service_accounts.update",
            app.put(route!(service_accounts::update, &robot)?)
                .json(json!({ "name": "Robot", "roles": [team.id], "permissions": [USE_MCP.name()] })),
            r#"insert into "service_account_roles""#,
        ),
    ] {
        statements.lock().unwrap_or_else(PoisonError::into_inner).clear();
        request
            .with_cookies_from(&browser)
            .acting_as(&uwe)
            .await
            .assert_redirect();

        let statements = std::mem::take(&mut *statements.lock().unwrap_or_else(PoisonError::into_inner));
        assert_locked_before_checked_and_given(path, &statements, giving);
    }
    for user in [
        &carl,
        &User::query()
            .filter(User::email.eq("ada@example.com"))
            .first_or_fail()
            .await?,
    ] {
        let user = User::find_or_fail(user.id).await?;
        assert!(user.roles().await?.iter().any(|held| held.id == team.id));
        assert_eq!(names(&user.direct_permissions().await?), [USE_MCP.name()]);
    }
    let import = ServiceAccount::query()
        .filter(ServiceAccount::name.eq("Import"))
        .first_or_fail()
        .await?;
    for account in [&robot, &import] {
        assert!(account.roles().await?.iter().any(|held| held.id == team.id));
        assert_eq!(names(&account.direct_permissions().await?), [USE_MCP.name()]);
    }

    Ok(())
}

/// In `statements`, the transaction locks the role, then reads what it grants, then gives it, with no commit between.
/// The checks before the transaction only spare a refusal the password; the ones that count lock the role inside it
/// and read it again after the lock.
fn assert_locked_before_checked_and_given(path: &str, statements: &[String], giving: &str) {
    let after = |from: usize, found: &dyn Fn(&str) -> bool| {
        statements[from..]
            .iter()
            .position(|statement| found(statement))
            .map(|at| from + at)
    };
    let transaction = app_transaction(statements);
    let begin = transaction.as_ref().map(|(begin, _)| *begin);
    let lock = begin.and_then(|begin| {
        after(begin, &|statement| {
            // Whichever column it reads: that is the package's choice.
            statement.ends_with(r#" from "roles" where "id" in ($1) for share"#)
        })
    });
    let checked = lock.and_then(|lock| {
        after(lock, &|statement| {
            statement.starts_with(r#"select "role_permissions"."permission" from "role_permissions""#)
        })
    });
    let given = after(0, &|statement| statement.starts_with(giving));
    match (transaction, lock, checked, given) {
        (Some((begin, commit)), Some(lock), Some(checked), Some(given)) => {
            assert!(
                begin < lock && lock < checked && checked < given,
                "{path}: {statements:#?}"
            );
            assert!(!statements[begin..given].contains(&commit), "{path}: {statements:#?}");
        }
        _ => panic!("{path}: no lock before checking what the role grants: {statements:#?}"),
    }
}

// A change that takes every role and permission away holds the account before it writes the account's row, as one that
// gives does: in the opposite order, two changes at the same moment could wait for each other, and PostgreSQL would
// abort one as a deadlock. A change that leaves roles and permissions out grants nothing and holds nothing.
#[laravel::test(app = app::testing::working)]
async fn taking_all_access_holds_the_account_first(app: Application) -> laravel::Result<()> {
    let uwe = uwe().await?;
    uwe.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    let team = create!(Role { name: "Team" }).await?;
    team.sync_permissions(&[USE_MCP]).await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    carl.assign_role(&team).await?;
    let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    robot.assign_role(&team).await?;
    let statements = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&statements);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.sql.to_lowercase());
    });

    let browser = common::with_sudo(&app, &uwe, "password").await;
    for (path, request, row, holds) in [
        (
            "users.update, taking all",
            app.put(route!(users::update, &carl)?)
                .json(json!({ "name": "Carla", "email": "carl@example.com", "roles": [], "permissions": [] })),
            r#"update "users""#,
            true,
        ),
        (
            "users.update, leaving access out",
            app.put(route!(users::update, &carl)?)
                .json(json!({ "name": "Carlo", "email": "carl@example.com" })),
            r#"update "users""#,
            false,
        ),
        (
            "service_accounts.update, taking all",
            app.put(route!(service_accounts::update, &robot)?)
                .json(json!({ "name": "Robota", "roles": [], "permissions": [] })),
            r#"update "service_accounts""#,
            true,
        ),
        (
            "service_accounts.update, leaving access out",
            app.put(route!(service_accounts::update, &robot)?)
                .json(json!({ "name": "Robotic" })),
            r#"update "service_accounts""#,
            false,
        ),
    ] {
        statements.lock().unwrap_or_else(PoisonError::into_inner).clear();
        request
            .with_cookies_from(&browser)
            .acting_as(&uwe)
            .await
            .assert_redirect();

        let statements = std::mem::take(&mut *statements.lock().unwrap_or_else(PoisonError::into_inner));
        let begin = app_transaction(&statements).map_or(statements.len(), |(begin, _)| begin);
        let held = statements
            .iter()
            .position(|statement| statement.contains("pg_advisory_xact_lock"));
        let held_in_transaction = statements[begin..]
            .iter()
            .position(|statement| statement.contains("pg_advisory_xact_lock"))
            .map(|at| begin + at);
        let written = statements.iter().position(|statement| statement.starts_with(row));
        match (holds, held, held_in_transaction, written) {
            (true, _, Some(held), Some(written)) => assert!(held < written, "{path}: {statements:#?}"),
            (false, None, None, Some(_)) => {}
            _ => panic!("{path}: {statements:#?}"),
        }
    }
    assert!(carl.roles().await?.is_empty());
    assert!(robot.roles().await?.is_empty());
    assert_eq!(User::find_or_fail(carl.id).await?.name, "Carlo");
    assert_eq!(ServiceAccount::find_or_fail(robot.id).await?.name, "Robotic");

    Ok(())
}

// Access beyond one's own is refused before the confirmation is asked for: even unconfirmed, the answer is about the
// access.
#[laravel::test]
async fn access_beyond_ones_own_is_refused_before_the_confirmation(app: Application) -> laravel::Result<()> {
    let uwe = uwe().await?;
    uwe.give_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    let big = create!(Role { name: "Groß" }).await?;
    big.sync_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let account = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let big_id = big.id.to_string();

    app.post(route!(users::store)?)
        .acting_as(&uwe)
        .form([
            ("name", "New"),
            ("email", "new@example.com"),
            ("roles[]", big_id.as_str()),
        ])
        .await
        .assert_invalid_messages(&[("roles", REFUSED)])
        .assert_invalid(&["roles"]);
    app.put(route!(users::update, &bob)?)
        .acting_as(&uwe)
        .form([
            ("name", "Bob"),
            ("email", "bob@example.com"),
            ("roles[]", big_id.as_str()),
        ])
        .await
        .assert_invalid_messages(&[("roles", REFUSED)]);
    app.post(route!(service_accounts::store)?)
        .acting_as(&uwe)
        .form([("name", "Export"), ("roles[]", big_id.as_str())])
        .await
        .assert_invalid_messages(&[("roles", REFUSED)]);
    app.put(route!(service_accounts::update, &account)?)
        .acting_as(&uwe)
        .form([("name", "Import"), ("roles[]", big_id.as_str())])
        .await
        .assert_invalid_messages(&[("roles", REFUSED)]);

    app.assert_database_missing("users", json!({ "email": "new@example.com" }))
        .await;
    assert!(bob.roles().await?.is_empty());
    assert!(account.roles().await?.is_empty());

    Ok(())
}
