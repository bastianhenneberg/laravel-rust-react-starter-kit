//! Deleting an account: the owner in their profile, an administrator in the browser or through MCP, and the console.
//! Nothing kept for the account outlives it, and the logs keep its name.

mod common;

use std::sync::atomic::Ordering;

use app::avatar::DeleteAvatar;
use app::http::handlers::{profile, users};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use app::testing::count_queries;
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_call_in, mcp_token};
use laravel::db;
#[cfg(feature = "mcp")]
use laravel::db::Json;
use laravel::model::create;
use laravel::queue;
use laravel::storage;
use laravel::stream::TryStreamExt;
use laravel::testing::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::USER;
#[cfg(feature = "oauth")]
use laravel_rust_mcp_access::{Access, NewToken, issue};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{McpAction, Outcome};
#[cfg(feature = "oauth")]
use laravel_rust_oauth::{Client, Grant};
use laravel_rust_permissions::{HasPermissions, Role};

const PASSWORD: &str = "password";

/// What each further OAuth client of an account adds to its deletion: its event, noted in the audit log.
#[cfg(feature = "oauth")]
const PER_CLIENT: usize = 1;
#[cfg(not(feature = "oauth"))]
const PER_CLIENT: usize = 0;
/// What each further agent the account connected adds: the OAuth package ends each grant on its own, under its locks
/// and its access token's, reading its client again, with its event, noted in the audit log.
#[cfg(feature = "oauth")]
const PER_AGENT: usize = 10;
#[cfg(not(feature = "oauth"))]
const PER_AGENT: usize = 0;

async fn administrator(locale: &str) -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([
                MANAGE_USERS,
                #[cfg(feature = "mcp")]
                USE_MCP,
            ])
            .with_second_factor() { name: "Olga", locale: StoredLocale::stored(locale) }
    )
    .await
}

/// Bob with one of everything an account gathers: a role, a picture, an MCP token he used, an OAuth client of his, an
/// agent he connected, a session in a browser and the browser he stays signed in with.
async fn bob() -> laravel::Result<User> {
    let bob = create!(User::factory() { name: "Bob", avatar: Some("bob.webp".to_owned()) }).await?;
    let sales = format!("Vertrieb {}", bob.id);
    bob.assign_role(&create!(Role { name: sales }).await?).await?;
    storage::put("avatars/bob.webp", b"webp".to_vec()).await?;
    #[cfg(feature = "mcp")]
    used_mcp(&bob).await?;
    signed_in_browser(&bob, "").await?;

    Ok(bob)
}

/// A browser Bob signed in with and stays signed in with, its session and the device it remembers.
async fn signed_in_browser(bob: &User, which: &str) -> laravel::Result<()> {
    let session = format!("bobs-browser-{}{which}", bob.id);
    db::table("sessions")
        .insert(db::values! {
            id: session.as_str(),
            user_id: bob.id,
            payload: "",
            last_activity: laravel::now(),
        })
        .await?;
    db::table("authentication_remembered_devices")
        .insert(db::values! {
            user_id: bob.id,
            selector: format!("bobs-selector-{}{which}", bob.id),
            verifier_hash: "0".repeat(64),
            password_key: "key",
            session_id: session.as_str(),
            expires_at: laravel::now() + 30.days(),
            created_at: laravel::now(),
            updated_at: laravel::now(),
        })
        .await?;

    Ok(())
}

/// An MCP token Bob used, and in a build with OAuth a client of his and an agent he connected.
#[cfg(feature = "mcp")]
async fn used_mcp(bob: &User) -> laravel::Result<()> {
    bob.give_permission(&USE_MCP).await?;
    mcp_token(bob, &[Area::Profile], false).await?;
    create!(McpAction {
        holder_type: USER.to_owned(),
        holder_id: bob.id,
        holder_name: "Bob".to_owned(),
        token_name: "Laptop".to_owned(),
        tool: "profile_get".to_owned(),
        arguments: Json(json!({})),
        outcome: Outcome::Done,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    #[cfg(feature = "oauth")]
    client_and_agent(bob, "").await?;

    Ok(())
}

/// An OAuth client of Bob's, and an agent he connected as the sign-in at the agent leaves it: the agent's grant and the
/// token it holds. `which` tells them apart from his others.
#[cfg(feature = "oauth")]
async fn client_and_agent(bob: &User, which: &str) -> laravel::Result<()> {
    Client::acting_for(bob, format!("Bobs Skript{which}"))?.await?;
    let name = format!("Claude Code{which}");
    let agent = Client::public(&name, ["http://127.0.0.1/callback"]).await?.client;
    let token = issue(
        bob,
        NewToken {
            name: name.clone(),
            access: Access::ReadWrite,
            areas: vec![Area::Profile],
            expires_in_days: None,
        },
    )
    .await?;
    create!(Grant {
        oauth_client_id: agent.id,
        holder_type: USER.to_owned(),
        holder_id: bob.id,
        resource: "http://localhost/mcp".to_owned(),
        scopes: Json(vec!["profile".to_owned()]),
        api_token_id: Some(token.token.id),
        expires_at: (laravel::now() + 1.hours()).timestamp(),
    })
    .await?;

    Ok(())
}

/// That nothing kept for the account outlived it.
async fn assert_nothing_left_of(app: &Application, bob: &User) {
    app.assert_database_missing("users", json!({ "id": bob.id })).await;
    app.assert_database_missing("user_roles", json!({ "user_id": bob.id }))
        .await;
    #[cfg(feature = "mcp")]
    assert_no_mcp_left_of(app, bob).await;
    app.assert_database_missing("sessions", json!({ "user_id": bob.id }))
        .await;
    app.assert_database_missing("authentication_remembered_devices", json!({ "user_id": bob.id }))
        .await;
    app.assert_database_has(
        "audit_entries",
        json!({ "action": "deleted", "subject_type": "user", "subject_id": bob.id.to_string(), "subject_label": "Bob" }),
    )
    .await;
}

/// That his tokens and agents went with the account, and the log of what they did keeps his name.
#[cfg(feature = "mcp")]
async fn assert_no_mcp_left_of(app: &Application, bob: &User) {
    app.assert_database_missing("api_tokens", json!({ "holder_type": "user", "holder_id": bob.id }))
        .await;
    #[cfg(feature = "oauth")]
    app.assert_database_missing("oauth_clients", json!({ "holder_type": "user", "holder_id": bob.id }))
        .await;
    #[cfg(feature = "oauth")]
    app.assert_database_missing("oauth_grants", json!({ "holder_type": "user", "holder_id": bob.id }))
        .await;
    app.assert_database_has("mcp_actions", json!({ "holder_id": bob.id, "holder_name": "Bob" }))
        .await;
}

/// Two more of everything Bob gathered several of: roles, MCP tokens, OAuth clients, agents he connected, and browsers he
/// stays signed in with. What an N+1 would multiply.
async fn more_of_everything(bob: &User) -> laravel::Result<()> {
    for more in 1..=2 {
        let role = format!("Vertrieb {} {more}", bob.id);
        bob.assign_role(&create!(Role { name: role }).await?).await?;
        #[cfg(feature = "mcp")]
        mcp_token(bob, &[Area::Profile], false).await?;
        #[cfg(feature = "oauth")]
        client_and_agent(bob, &format!(" {more}")).await?;
        signed_in_browser(bob, &format!("-{more}")).await?;
    }

    Ok(())
}

async fn pictures() -> laravel::Result<Vec<String>> {
    storage::disk("local")?.all_files("avatars").try_collect().await
}

#[laravel::test(app = app::testing::with_sessions)]
async fn an_administrator_deletes_an_account_and_nothing_of_it_stays(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let jobs = queue::fake().only::<DeleteAvatar>();
    let olga = administrator("de").await?;
    let bob = bob().await?;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;
    let queries = count_queries();

    let deleted = app
        .delete(route!(users::destroy, &bob)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await;
    let ran = queries.load(Ordering::SeqCst);

    deleted.assert_redirect_to(route!(users::index)?);
    assert_eq!(
        app::testing::flashed(&deleted, "toast"),
        Some(json!({ "type": "success", "message": "Account deleted." }))
    );
    assert_nothing_left_of(&app, &bob).await;
    jobs.assert_pushed_where::<DeleteAvatar>(|job| job.name == "bob.webp");
    // One transaction: the same queries however many tokens there are; each OAuth client and agent ends with its own
    // event, as Bob's one of each does here, and the account they name is read once. A build without OAuth has neither,
    // and one without MCP no token either.
    let expected = if cfg!(feature = "oauth") {
        53
    } else if cfg!(feature = "mcp") {
        29
    } else {
        21
    };
    assert_eq!(ran, expected, "queries");

    Ok(())
}

// Three of each instead of one: roles, tokens, sessions and remembered browsers each go with one statement however many
// there are, and each further OAuth client and agent with the queries of its own. The first deletion stores a switch it
// reads, once, so both are counted after one more.
#[laravel::test(app = app::testing::with_sessions)]
async fn more_of_everything_costs_only_the_clients_and_agents_their_own(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let _jobs = queue::fake().only::<DeleteAvatar>();
    let olga = administrator("de").await?;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;
    app.delete(route!(users::destroy, &User::factory().create().await?)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_redirect();
    let mut ran = Vec::new();
    for more in [false, true] {
        let bob = bob().await?;
        if more {
            more_of_everything(&bob).await?;
        }
        let queries = count_queries();

        app.delete(route!(users::destroy, &bob)?)
            .with_cookies_from(&sudo)
            .acting_as(&olga)
            .await
            .assert_redirect_to(route!(users::index)?);
        ran.push(queries.load(Ordering::SeqCst));

        assert_nothing_left_of(&app, &bob).await;
    }
    assert_eq!(
        ran[1],
        ran[0] + 2 * (PER_CLIENT + PER_AGENT),
        "queries for one and for three of each"
    );

    Ok(())
}

#[laravel::test]
async fn guests_and_users_without_the_right_delete_nobody(app: Application) -> laravel::Result<()> {
    let bob = User::factory().create().await?;
    let ada = User::factory().create().await?;
    let root = User::factory().super_admin().create().await?;
    let olga = administrator("de").await?;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;
    let stronger = User::factory().create().await?;
    stronger.give_permission(&MANAGE_ROLES).await?;
    stronger.give_permission(&MANAGE_USERS).await?;

    app.delete(route!(users::destroy, &bob)?)
        .await
        .assert_redirect_to("/login");
    app.delete(route!(users::destroy, &bob)?)
        .acting_as(&ada)
        .await
        .assert_not_found();
    app.delete(route!(users::destroy, &root)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_not_found();
    app.delete(route!(users::destroy, &stronger)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_forbidden();

    app.assert_database_count("users", 5).await;

    Ok(())
}

#[laravel::test]
async fn an_administrator_confirms_first_and_deletes_themselves_only_in_their_profile(
    app: Application,
) -> laravel::Result<()> {
    for (locale, confirm, own) in [
        (
            "de",
            "Bestätige zuerst dein Passwort.",
            "Dein eigenes Konto löschst du in deinem Profil.",
        ),
        (
            "en",
            "Confirm your password first.",
            "You delete your own account in your profile.",
        ),
    ] {
        let olga = administrator(locale).await?;
        let bob = User::factory().create().await?;

        app.delete(route!(users::destroy, &bob)?)
            .acting_as(&olga)
            .await
            .assert_invalid_messages(&[("confirmation", confirm)]);
        app.delete(route!(users::destroy, &olga)?)
            .with_cookies_from(&common::with_sudo(&app, &olga, PASSWORD).await)
            .acting_as(&olga)
            .await
            .assert_invalid_messages(&[("user", own)]);

        app.assert_database_has("users", json!({ "id": bob.id })).await;
        app.assert_database_has("users", json!({ "id": olga.id })).await;
        app.get(route!(users::edit, &olga)?)
            .acting_as(&olga)
            .await
            .assert_inertia()
            .equals("user.destroy", json!(null));
    }

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn the_owner_deletes_their_account_and_is_signed_out(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let jobs = queue::fake().only::<DeleteAvatar>();
    let bob = bob().await?;
    app::testing::with_second_factor(&bob).await?;
    let sudo = common::with_sudo(&app, &bob, PASSWORD).await;

    let deleted = app
        .delete(route!(profile::destroy)?)
        .with_cookies_from(&sudo)
        .acting_as(&bob)
        .json(json!({ "email": format!(" {} ", bob.email.to_uppercase()) }))
        .await;

    deleted.assert_redirect_to("/login");
    assert_eq!(
        app::testing::flashed(&deleted, "toast"),
        Some(json!({ "type": "success", "message": "Your account is deleted." }))
    );
    assert_nothing_left_of(&app, &bob).await;
    jobs.assert_pushed_where::<DeleteAvatar>(|job| job.name == "bob.webp");
    app.get(route!(profile::edit)?)
        .with_cookies_from(&deleted)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn an_address_beyond_ascii_counts_in_any_case_as_the_dialog_does(app: Application) -> laravel::Result<()> {
    let anne = create!(User::factory() { email: "änne@example.com".to_owned() }).await?;
    let sudo = common::with_sudo(&app, &anne, PASSWORD).await;

    app.delete(route!(profile::destroy)?)
        .with_cookies_from(&sudo)
        .acting_as(&anne)
        .json(json!({ "email": "ÄNNE@EXAMPLE.COM" }))
        .await
        .assert_redirect_to("/login");

    app.assert_database_missing("users", json!({ "id": anne.id })).await;

    Ok(())
}

#[laravel::test]
async fn the_owner_confirms_who_they_are_and_types_the_address(app: Application) -> laravel::Result<()> {
    for (locale, confirm, address) in [
        (
            "de",
            "Bestätige zuerst dein Passwort.",
            "Gib die E-Mail-Adresse deines Kontos ein.",
        ),
        (
            "en",
            "Confirm your password first.",
            "Type the email address of your account.",
        ),
    ] {
        let bob = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;

        app.delete(route!(profile::destroy)?)
            .acting_as(&bob)
            .json(json!({ "email": bob.email }))
            .await
            .assert_invalid_messages(&[("confirmation", confirm)]);
        let sudo = common::with_sudo(&app, &bob, PASSWORD).await;
        app.delete(route!(profile::destroy)?)
            .with_cookies_from(&sudo)
            .acting_as(&bob)
            .json(json!({ "email": "jemand@example.com" }))
            .await
            .assert_invalid_messages(&[("email", address)]);
        app.delete(route!(profile::destroy)?)
            .with_cookies_from(&sudo)
            .acting_as(&bob)
            .json(json!({}))
            .await
            .assert_invalid(&["email"]);

        app.assert_database_has("users", json!({ "id": bob.id })).await;
    }
    app.delete(route!(profile::destroy)?)
        .json(json!({ "email": "jemand@example.com" }))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn the_last_active_super_admin_stays(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let jobs = queue::fake().only::<DeleteAvatar>();
    let root = create!(User::factory().super_admin() { avatar: Some("root.webp".to_owned()) }).await?;
    app::testing::with_second_factor(&root).await?;

    app.delete(route!(profile::destroy)?)
        .with_cookies_from(&common::with_sudo(&app, &root, PASSWORD).await)
        .acting_as(&root)
        .json(json!({ "email": root.email }))
        .await
        .assert_invalid_messages(&[(
            "user",
            "Das ist der letzte aktive Super-Admin. Ernenne zuerst einen weiteren.",
        )]);
    app.command_args(["users:delete", &root.email, "--force"])
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("letzte aktive Super-Admin");

    app.assert_database_has("users", json!({ "id": root.id })).await;
    jobs.assert_not_pushed::<DeleteAvatar>();

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::with_sessions)]
async fn a_token_deletes_accounts_but_not_its_own_nor_a_super_admin(app: Application) -> laravel::Result<()> {
    let olga = administrator("de").await?;
    let token = mcp_token(&olga, &[Area::Users], false).await?;
    let bob = bob().await?;

    let deleted = mcp_call(&app, &token, "users_delete", json!({ "user": bob.id })).await;
    assert_eq!(deleted["isError"], json!(false), "{deleted}");
    assert_nothing_left_of(&app, &bob).await;

    let own = mcp_call(&app, &token, "users_delete", json!({ "user": olga.id })).await;
    assert_eq!(
        (own["isError"].clone(), own["content"][0]["text"].clone()),
        (
            json!(true),
            json!("user: Ein Token kann das Konto, für das es handelt, nicht löschen.")
        )
    );

    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    let other_root = User::factory().super_admin().create().await?;
    root.give_permission(&USE_MCP).await?;
    let roots = mcp_token(&root, &[Area::Users, Area::SuperAdmin], false).await?;
    let refused = mcp_call_in(&app, &roots, "en", "users_delete", json!({ "user": other_root.id })).await;
    assert_eq!(
        refused["content"][0]["text"],
        json!("user: Only a person in the browser deletes a super admin.")
    );
    app.assert_database_has("users", json!({ "id": olga.id })).await;
    app.assert_database_has("users", json!({ "id": other_root.id })).await;

    let logged = McpAction::query()
        .filter(McpAction::tool.eq("users_delete"))
        .count()
        .await?;
    assert_eq!(logged, 3, "the log names every call, refused or not");

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn the_console_asks_before_it_deletes(app: Application) -> laravel::Result<()> {
    let bob = bob().await?;
    let asked = if cfg!(feature = "mcp") {
        format!("Das Konto {} mit seinen Tokens und Anmeldungen löschen?", bob.email)
    } else {
        format!("Das Konto {} mit seinen Anmeldungen löschen?", bob.email)
    };

    app.command_args(["users:delete", "niemand@example.com"])
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("niemand@example.com");
    app.command_args(["users:delete", &bob.email])
        .expects_confirmation(&asked, false)
        .await
        .assert_exit_code(1);
    app.assert_database_has("users", json!({ "id": bob.id })).await;

    app.command_args(["users:delete", &bob.email])
        .expects_confirmation(&asked, true)
        .await
        .assert_successful()
        .assert_error_output_contains(&format!("{} ist gelöscht.", bob.email));
    assert_nothing_left_of(&app, &bob).await;

    Ok(())
}

#[laravel::test]
async fn the_picture_goes_once_and_a_second_run_does_no_harm(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    storage::put("avatars/bob.webp", b"webp".to_vec()).await?;

    for _ in 0..2 {
        app.job(DeleteAvatar {
            name: "bob.webp".to_owned(),
        })
        .await
        .assert_succeeded();
        assert_eq!(pictures().await?, Vec::<String>::new());
    }

    Ok(())
}

#[laravel::test]
async fn a_refused_deletion_keeps_the_account_and_its_picture(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let jobs = queue::fake().only::<DeleteAvatar>();
    let bob = bob().await?;
    db::query!(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refused''; END';
         CREATE TRIGGER refuse_deleting BEFORE DELETE ON users FOR EACH ROW EXECUTE FUNCTION refuse();"
    )
    .unprepared()
    .await?;

    app.command_args(["users:delete", &bob.email, "--force"]).await;

    app.assert_database_has("users", json!({ "id": bob.id })).await;
    #[cfg(feature = "mcp")]
    for table in [
        "api_tokens",
        #[cfg(feature = "oauth")]
        "oauth_clients",
    ] {
        app.assert_database_has(table, json!({ "holder_type": "user", "holder_id": bob.id }))
            .await;
    }
    jobs.assert_not_pushed::<DeleteAvatar>();
    assert_eq!(pictures().await?, ["avatars/bob.webp"]);

    Ok(())
}
