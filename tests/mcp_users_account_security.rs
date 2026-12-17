#![cfg(feature = "mcp")]

mod common;

use app::actions::through::Through;
use app::features::MailStatus;
use app::http::handlers::users;
use app::mcp::{Actor, Area};
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, USE_MCP};
use app::testing::{mcp_call, mcp_token};
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, Tools, arguments};
use laravel_rust_permissions::{HasPermissions, Role};
use serde_json::{Map, Value};
use std::sync::Arc;

async fn manager() -> laravel::Result<User> {
    let ada =
        create!(User::factory() { name: "Ada", email: "ada@example.com", locale: StoredLocale::stored("de") }).await?;
    ada.give_permission(&USE_MCP).await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;

    Ok(ada)
}

// Access and passwords change only in the browser: a token changes the address and password of no existing account,
// so a stolen one can't take its own over.
#[laravel::test]
async fn a_token_changes_neither_password_nor_address_of_its_own_account(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;

    let refused = mcp_call(
        &app,
        &token,
        "users_update",
        json!({
            "user": ada.id, "name": "Ada", "email": "mallory@example.com",
            "password": "a-fresh-new-password", "is_active": true,
            "permissions": ["mcp.use", "administration.users"],
        }),
    )
    .await;

    assert_eq!(refused["isError"], json!(true));
    let now = User::find_or_fail(ada.id).await?;
    assert_eq!(now.email, "ada@example.com");
    assert!(!laravel::hash::check("a-fresh-new-password", &now.password).await);

    // ...nor anyone else's.
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let refused = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Bob", "email": "mallory@example.com", "password": "a-fresh-new-password", "is_active": true }),
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({ "email": ["Das geht nur im Browser."] })
    );
    let now = User::find_or_fail(bob.id).await?;
    assert_eq!(now.email, "bob@example.com");
    assert!(!laravel::hash::check("a-fresh-new-password", &now.password).await);

    // ...and roles or permissions sent as null are sent all the same, which would take them all away.
    let refused = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Bob", "roles": null, "permissions": null }),
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({ "roles": ["Das geht nur im Browser."], "permissions": ["Das geht nur im Browser."] })
    );

    Ok(())
}

// What only a super admin may do needs the ticked area `super_admin`.
#[laravel::test]
async fn other_super_admins_need_the_super_admin_area(app: Application) -> laravel::Result<()> {
    let sam =
        create!(User::factory() { name: "Sam", is_super_admin: true, locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&sam).await?;
    sam.give_permission(&USE_MCP).await?;
    let root = create!(User::factory() { name: "Root", email: "root@example.com", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;
    let token = mcp_token(&sam, &[Area::Users], false).await?;

    let refused = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": root.id, "name": "Root", "email": "mallory@example.com", "password": "uebernommen-123", "is_active": true }),
    )
    .await;

    assert_eq!(refused["content"][0]["text"], json!("Nicht gefunden."));
    assert_eq!(User::find_or_fail(root.id).await?.email, "root@example.com");

    // ...and outside the list, like for an administrator, Sam's own account included.
    let listed = mcp_call(&app, &token, "users_list", json!({})).await;
    assert_eq!(listed["structuredContent"]["users"], json!([]));

    Ok(())
}

// A token gives people neither a password nor access, whatever it holds itself,
// what it sends anyway is refused on its field, in the holder's language, and nothing changes.
#[laravel::test(app = app::testing::working)]
async fn a_token_gives_people_neither_password_nor_access(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mut ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;

    for (locale, browser_only) in [("de", "Das geht nur im Browser."), ("en", "Only in the browser.")] {
        update!(ada {
            locale: StoredLocale::stored(locale)
        })
        .await?;

        let created = mcp_call(
            &app,
            &token,
            "users_create",
            json!({ "name": "Eve", "email": "eve@example.com", "password": "a-long-enough-password",
                    "roles": [sales.id], "permissions": [MANAGE_USERS.name()] }),
        )
        .await;
        assert_eq!(
            created["structuredContent"]["errors"],
            json!({ "roles": [browser_only], "permissions": [browser_only] })
        );

        // ...also to take access away, or for nothing at all.
        let changed = mcp_call(
            &app,
            &token,
            "users_update",
            json!({ "user": bob.id, "name": "Bob", "roles": [], "permissions": [] }),
        )
        .await;
        assert_eq!(
            changed["structuredContent"]["errors"],
            json!({ "roles": [browser_only], "permissions": [browser_only] })
        );
    }

    app.assert_database_missing("users", json!({ "email": "eve@example.com" }))
        .await;
    bob.assign_role(&sales).await?;
    let saved = mcp_call(&app, &token, "users_update", json!({ "user": bob.id, "name": "Bob" })).await;
    assert_eq!(saved["isError"], json!(false), "{saved}");
    assert_eq!(bob.roles().await?.len(), 1);

    Ok(())
}

// Without working email the person would never get in, so a token creates nobody.
#[laravel::test]
async fn a_token_creates_nobody_without_working_email(app: Application) -> laravel::Result<()> {
    let mut ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;

    for (locale, message) in [
        (
            "de",
            "Ohne funktionierenden Mailversand lässt sich das Konto nicht anlegen: Der Link zum Festlegen des Passworts käme nicht an.",
        ),
        (
            "en",
            "Without working email the account can't be created: the link to choose a password wouldn't arrive.",
        ),
    ] {
        update!(ada {
            locale: StoredLocale::stored(locale)
        })
        .await?;
        let refused = mcp_call(
            &app,
            &token,
            "users_create",
            json!({ "name": "Eve", "email": "eve@example.com" }),
        )
        .await;
        assert_eq!(refused["structuredContent"]["errors"], json!({ "email": [message] }));
    }
    app.assert_database_missing("users", json!({ "email": "eve@example.com" }))
        .await;

    Ok(())
}

// No token switches a super admin off or back on, not even a super admin's own; only a person
// in the browser does. A service account doesn't even find them (`mcp_users`).
#[laravel::test]
async fn no_token_switches_a_super_admin_on_or_off(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory() { name: "Root", email: "root@example.com", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;
    let away = create!(User::factory().inactive() { name: "Weg", is_super_admin: true }).await?;
    let sam =
        create!(User::factory() { name: "Sam", is_super_admin: true, locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&sam).await?;
    sam.give_permission(&USE_MCP).await?;
    let token = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;

    for (user, is_active) in [(&root, false), (&away, true)] {
        let refused = mcp_call(
            &app,
            &token,
            "users_update",
            json!({ "user": user.id, "name": user.name, "is_active": is_active }),
        )
        .await;
        assert_eq!(
            refused["structuredContent"]["errors"],
            json!({ "is_active": ["Einen Super-Admin schaltet nur ein Mensch im Browser an oder ab."] })
        );
        assert_eq!(User::find_or_fail(user.id).await?.is_active, !is_active);
    }

    // ...while a name is no standing, and the switch as it is says nothing new.
    let renamed = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": root.id, "name": "Root Admin", "is_active": true }),
    )
    .await;
    assert_eq!(renamed["isError"], json!(false), "{renamed}");
    assert_eq!(User::find_or_fail(root.id).await?.name, "Root Admin");

    Ok(())
}

// A token switches people off, but switching one back on gives their access back, which only a
// person in the browser does; that holds for an account switched off before its first password too.
#[laravel::test]
async fn a_token_switches_people_off_but_not_back_on(app: Application) -> laravel::Result<()> {
    let mut ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let waiting = create!(User::factory().unverified().inactive() { name: "New" }).await?;

    let switched_off = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Bob", "is_active": false }),
    )
    .await;
    assert_eq!(switched_off["isError"], json!(false), "{switched_off}");
    assert!(!User::find_or_fail(bob.id).await?.is_active);

    for (locale, message) in [
        (
            "de",
            "Ein abgeschaltetes Konto schaltet nur ein Mensch im Browser wieder ein.",
        ),
        ("en", "Only a person in the browser switches an account back on."),
    ] {
        update!(ada {
            locale: StoredLocale::stored(locale)
        })
        .await?;
        for user in [&bob, &waiting] {
            let refused = mcp_call(
                &app,
                &token,
                "users_update",
                json!({ "user": user.id, "name": user.name, "is_active": true }),
            )
            .await;
            assert_eq!(
                refused["structuredContent"]["errors"],
                json!({ "is_active": [message] }),
                "{locale} {}",
                user.name
            );
            assert!(!User::find_or_fail(user.id).await?.is_active);
        }
    }

    Ok(())
}

// The super admin right itself changes only through the session's user: the action takes no service account, and no
// token reaches its route.
#[laravel::test]
async fn no_token_reaches_the_super_admin_switch(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory() { name: "Root", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;
    let agent = ServiceAccount::factory().acting_as_super_admin().create().await?;
    let token = mcp_token(&agent, &[Area::Users, Area::SuperAdmin], false).await?;

    let response = app
        .delete(route!(users::super_admin::destroy, &root)?)
        .header("authorization", format!("Bearer {token}"))
        .await;
    response.assert_redirect_to("/login");
    assert!(User::find_or_fail(root.id).await?.is_super_admin);

    Ok(())
}

// A browser session is the browser only without a token beside it: a request that brings both, the session cookie of
// someone signed in and a bearer token, doesn't count as made in the browser.
#[laravel::test(app = app::testing::working)]
async fn a_bearer_token_beside_a_session_is_no_browser(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let ada = manager().await?;
    let confirmed = common::with_sudo(&app, &ada, "password").await;
    let token = mcp_token(&ada, &[Area::Users], false).await?;

    app.post(route!(users::store)?)
        .with_cookies_from(&confirmed)
        .acting_as(&ada)
        .header("authorization", format!("Bearer {token}"))
        .form([("name", "Handlanger"), ("email", "handlanger@example.com")])
        .await
        .assert_forbidden();
    app.assert_database_missing("users", json!({ "email": "handlanger@example.com" }))
        .await;

    app.post(route!(users::store)?)
        .with_cookies_from(&confirmed)
        .acting_as(&ada)
        .form([("name", "Handlanger"), ("email", "handlanger@example.com")])
        .await
        .assert_redirect_to(route!(users::index)?);
    app.assert_database_has("users", json!({ "email": "handlanger@example.com" }))
        .await;

    Ok(())
}

// A token changes no password, so that a stolen one takes no account over. Setting the password of an account it
// creates is the same door: whoever holds the token signs in with that password in the browser, where address and
// password of every account below are open to them.
#[laravel::test]
async fn a_token_sets_no_password_for_an_account_it_creates(app: Application) -> laravel::Result<()> {
    let ada =
        create!(User::factory() { name: "Ada", email: "ada@example.com", locale: StoredLocale::stored("de") }).await?;
    ada.give_permission(&USE_MCP).await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let known = "bekanntes-passwort-1";

    mcp_call(
        &app,
        &token,
        "users_create",
        json!({ "name": "Handlanger", "email": "handlanger@example.com", "password": known, "permissions": ["administration.users"] }),
    )
    .await;

    let created = User::query()
        .filter(User::email.eq("handlanger@example.com"))
        .first()
        .await?;
    if let Some(created) = created {
        let signs_in = laravel::hash::check(known, &created.password).await;
        let manages_users = created.has_permission(&MANAGE_USERS).await?;
        assert!(
            !(signs_in && manages_users),
            "the token's holder signs in to a new account that changes others' address and password in the browser"
        );
    }

    Ok(())
}

/// A tool that asks for nothing but the proof to look after an account, as one would that forgot to check the account
/// first: what the app's own tools check before they act hides the proof's own refusal.
struct Prove;

#[laravel::input]
struct Target {
    user: i64,
}

impl Tool<Actor> for Prove {
    fn name(&self) -> &'static str {
        "prove"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        "Proves that the holder may look after an account.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        Map::new()
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let Target { user } = arguments(input).await?;
            let target = User::find_or_fail(user).await?;
            let proof = Through::token(request, me).manage_proof(&target).await?;

            Ok(json!({ "actor": proof.actor().id, "target": proof.target().id }))
        })
    }
}

fn with_the_proof_as_a_tool() -> Application {
    app::testing::configure()
        .with_services(|app| {
            app.instance(Tools::<Actor>::new([Arc::new(Prove) as Arc<dyn Tool<Actor>>]));
        })
        .create()
}

// A writing token proves who its holder is, not that they may look after everyone.
#[laravel::test(app = with_the_proof_as_a_tool)]
async fn a_token_is_no_proof_for_an_account_its_holder_may_not_manage(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let bob = User::factory().create().await?;
    let keeper = User::factory().create().await?;
    keeper.give_permission(&MANAGE_ROLES).await?;
    let root = User::factory().super_admin().create().await?;

    let proven = mcp_call(&app, &token, "prove", json!({ "user": bob.id })).await;
    assert_eq!(
        proven["structuredContent"],
        json!({ "actor": ada.id, "target": bob.id }),
        "{proven}"
    );

    for beyond_ada in [&keeper, &root, &ada] {
        let refused = mcp_call(&app, &token, "prove", json!({ "user": beyond_ada.id })).await;
        assert_eq!(refused["isError"], json!(true), "{refused}");
        assert_eq!(
            refused["content"][0]["text"],
            json!("Das darfst du nicht."),
            "{refused}"
        );
    }

    Ok(())
}
