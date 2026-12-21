//! The sign-in's tools for MCP: they read where an account's sign-in stands, and change nothing about its factors or
//! its sessions, which need a person with sudo in the browser.

#![cfg(feature = "mcp")]

use std::sync::atomic::Ordering;

use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_USERS, USE_MCP};
use app::testing::{count_queries, mcp_call, mcp_token, mcp_tools};
use laravel::crypt;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, mail};
use laravel_rust_authentication::sessions;
use laravel_rust_mcp_access::McpArea;
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

async fn mcp_user(name: &str) -> laravel::Result<User> {
    let email = format!("{}@example.com", name.to_lowercase());
    let user = create!(User::factory() { name: name, email: email, locale: StoredLocale::stored("de") }).await?;
    user.give_permission(&USE_MCP).await?;

    Ok(user)
}

/// A second factor that is on, as the package keeps it.
async fn second_factor_on(user: &User) -> laravel::Result<()> {
    let secret = crypt::encrypt_string("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")?;
    let now = laravel::now();
    db::query!(
        "INSERT INTO authentication_two_factor (user_id, secret, confirmed_at, created_at, updated_at)
            VALUES ({user.id}, {secret}, {now}, {now}, {now})"
    )
    .update()
    .await?;

    Ok(())
}

const FIREFOX: &str = "Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0";

/// `user` signed in to a browser, with the code where the account has a second factor, which notes it in the log.
async fn signed_in(app: &Application, user: &User) -> laravel::Result<()> {
    let password = app
        .post(route!(sessions::store::<User>)?)
        .header("user-agent", FIREFOX)
        .json(json!({ "email": user.email, "password": "password" }))
        .await;
    if password.status() == 204 {
        return Ok(());
    }
    assert_eq!(password.json()["two_factor"], true, "{}", password.text());

    app.travel(30.seconds());
    let code = app
        .post("/two-factor-challenge")
        .with_cookies_from(&password)
        .header("user-agent", FIREFOX)
        .json(json!({ "code": app::testing::second_factor_code() }))
        .await;
    assert!(code.status().is_success(), "{}", code.text());

    Ok(())
}

/// A sign-in, as the log notes it: the tests' breach service knows no password.
fn signed_in_once(user: &User) -> Vec<(i64, String)> {
    vec![(user.id, "signed_in".to_owned())]
}

/// An entry about `user` that `by` caused, through `token` if any, as a first-password link or a reset leaves.
async fn acted_on(user: &User, by: &User, token: Option<i64>) -> laravel::Result<()> {
    let now = laravel::now();
    db::query!(
        "INSERT INTO authentication_events (user_id, by_user_id, by_token_id, kind, created_at)
            VALUES ({user.id}, {by.id}, {token}, 'first_password_link_sent', {now})"
    )
    .update()
    .await?;

    Ok(())
}

fn kinds(listed: &Value) -> Vec<(i64, String)> {
    listed["structuredContent"]["entries"]
        .as_array()
        .map_or_default(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry["user_id"].as_i64().unwrap_or_default(),
                        entry["kind"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_token_reads_where_its_own_sign_in_stands(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let anna = mcp_user("Anna").await?;
    let bob = mcp_user("Bob").await?;
    signed_in(&app, &anna).await?;
    signed_in(&app, &bob).await?;
    second_factor_on(&anna).await?;
    let token = mcp_token(&anna, &[Area::Profile], true).await?;
    // The first request stores the switches' defaults, which the counted requests then only read.
    mcp_tools(&app, &token).await;

    let queries = count_queries();
    let status = mcp_call(&app, &token, "security_status", json!({})).await;
    let reading_status = queries.swap(0, Ordering::SeqCst);
    let devices = mcp_call(&app, &token, "devices_list", json!({})).await;
    let reading_devices = queries.swap(0, Ordering::SeqCst);
    let log = mcp_call(&app, &token, "security_log_list", json!({})).await;
    let reading_log = queries.load(Ordering::SeqCst);

    assert_eq!(
        status["structuredContent"]["two_factor"]["state"],
        json!("on"),
        "{status}"
    );
    assert_eq!(
        status["structuredContent"]["devices"],
        json!({ "signed_in": 1, "remembered": 0 })
    );
    // The secret of a setup never leaves the browser.
    assert_eq!(status["structuredContent"]["two_factor"]["setup"], json!(null));
    // ...and a build without passkeys counts none.
    assert_eq!(
        status["structuredContent"].get("passkeys").is_some(),
        cfg!(feature = "passkeys"),
        "{status}"
    );
    let browsers = &devices["structuredContent"]["sessions"];
    assert_eq!(browsers.as_array().map(Vec::len), Some(1), "{devices}");
    assert_eq!(browsers[0]["this_browser"], json!(false));
    assert!(
        browsers[0]["browser"]
            .as_str()
            .is_some_and(|browser| browser.contains("Firefox")),
        "{devices}"
    );
    // ...and the log is Anna's own.
    assert_eq!(kinds(&log), signed_in_once(&anna));
    // MCP's switch, the token and its last use, the account, the other switches and the permissions, then sessions
    // and remembered browsers, the second factor and its codes, or the page of the log and its count.
    assert!(reading_status <= 10, "security_status: {reading_status} queries");
    assert!(reading_devices <= 8, "devices_list: {reading_devices} queries");
    assert!(reading_log <= 8, "security_log_list: {reading_log} queries");

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn user_managers_read_the_log_of_the_accounts_they_see(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let ada = mcp_user("Ada").await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    let bob = mcp_user("Bob").await?;
    let root = create!(User::factory() { name: "Root", email: "root@example.com", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;
    signed_in(&app, &bob).await?;
    signed_in(&app, &root).await?;
    let token = mcp_token(&ada, &[Area::Users], true).await?;
    mcp_tools(&app, &token).await;

    let queries = count_queries();
    let everyone = mcp_call(&app, &token, "security_log_all", json!({})).await;
    let reading = queries.load(Ordering::SeqCst);
    let bobs = mcp_call(&app, &token, "security_log_all", json!({ "user": bob.id })).await;
    let roots = mcp_call(&app, &token, "security_log_all", json!({ "user": root.id, "page": 0 })).await;

    // The super admin's entries stay hidden from an administrator, and the account isn't found, before its
    // wrong page is.
    assert_eq!(kinds(&everyone), signed_in_once(&bob));
    assert_eq!(kinds(&bobs), signed_in_once(&bob));
    assert_eq!(roots["content"][0]["text"], json!("Nicht gefunden."), "{roots}");
    // One of them asks whether the manager's second factor is on.
    assert!(reading <= 9, "security_log_all: {reading} queries");
    // Entries one made on another's account are checked once for whether a super admin made them; more people, each
    // with entries of their own, read at that cost.
    let mut counted = Vec::new();
    for names in [["Cleo", "Dina", "Emil"], ["Finn", "Greta", "Hugo"]] {
        for name in names {
            let person = mcp_user(name).await?;
            signed_in(&app, &person).await?;
            db::query!(
                "INSERT INTO authentication_events (user_id, by_user_id, kind, created_at)
                    VALUES ({bob.id}, {person.id}, 'two_factor_reset', now())"
            )
            .update()
            .await?;
        }
        queries.store(0, Ordering::SeqCst);
        mcp_call(&app, &token, "security_log_all", json!({})).await;
        counted.push(queries.load(Ordering::SeqCst));
    }
    assert_eq!(counted, [reading + 1, reading + 1]);

    // A super admin sees every entry.
    root.give_permission(&USE_MCP).await?;
    let sam = mcp_token(&root, &[Area::Users, Area::SuperAdmin], true).await?;
    let all = kinds(&mcp_call(&app, &sam, "security_log_all", json!({})).await);
    assert!(all.contains(&(root.id, "signed_in".to_owned())), "{all:?}");
    // ...but only through a token that may act as one: without that area, the super admins stay hidden from them too.
    root.give_permission(&MANAGE_USERS).await?;
    let roots_users_only = mcp_token(&root, &[Area::Users], true).await?;
    let narrowed = kinds(&mcp_call(&app, &roots_users_only, "security_log_all", json!({})).await);
    assert!(!narrowed.iter().any(|(user, _)| *user == root.id), "{narrowed:?}");
    assert!(narrowed.contains(&(bob.id, "signed_in".to_owned())), "{narrowed:?}");

    // ...and who acted on an account: an administrator sees that someone did, never which super admin.
    let roots_token: i64 = db::table("api_tokens").max("id").await?.unwrap_or_default();
    acted_on(&bob, &root, Some(roots_token)).await?;
    acted_on(&bob, &ada, None).await?;
    let by = |listed: &Value| -> Vec<Value> {
        listed["structuredContent"]["entries"]
            .as_array()
            .map_or_default(|entries| {
                entries
                    .iter()
                    .take(2)
                    .map(|entry| json!([entry["by_someone_else"], entry["by_user_id"], entry["by_token_id"]]))
                    .collect()
            })
    };
    let seen_by_ada = mcp_call(&app, &token, "security_log_all", json!({ "user": bob.id })).await;
    assert_eq!(
        by(&seen_by_ada),
        [json!([true, ada.id, null]), json!([true, null, null])],
        "{seen_by_ada}"
    );
    let seen_by_root = mcp_call(&app, &sam, "security_log_all", json!({ "user": bob.id })).await;
    assert_eq!(
        by(&seen_by_root),
        [json!([true, ada.id, null]), json!([true, root.id, roots_token])],
        "{seen_by_root}"
    );

    // ...and neither does the account's owner in their own log.
    let bobs_token = mcp_token(&bob, &[Area::Profile], true).await?;
    let own = mcp_call(&app, &bobs_token, "security_log_list", json!({})).await;
    assert_eq!(
        by(&own),
        [json!([true, ada.id, null]), json!([true, null, null])],
        "{own}"
    );

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn only_whoever_may_reads_the_sign_in_and_before_the_input(app: Application) -> laravel::Result<()> {
    let anna = mcp_user("Anna").await?;
    let root = create!(User::factory() { name: "Root", email: "root@example.com", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;
    let importer = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    importer.give_permission(&USE_MCP).await?;
    importer.give_permission(&MANAGE_USERS).await?;
    let annas = mcp_token(&anna, &[Area::Profile], true).await?;
    let importers = mcp_token(&importer, &[Area::Users], true).await?;

    // Without the users' right, nobody sees everyone's log; a service account has no sign-in of its own.
    let listed = mcp_tools(&app, &annas).await;
    assert!(listed.contains(&"security_log_list".to_owned()), "{listed:?}");
    assert!(!listed.contains(&"security_log_all".to_owned()), "{listed:?}");
    let listed = mcp_tools(&app, &importers).await;
    assert!(!listed.contains(&"security_status".to_owned()), "{listed:?}");
    // ...and an account it may not see isn't found, before its wrong page is refused.
    let refused = mcp_call(
        &app,
        &importers,
        "security_log_all",
        json!({ "user": root.id, "page": 0 }),
    )
    .await;
    assert_eq!(refused["content"][0]["text"], json!("Nicht gefunden."), "{refused}");

    Ok(())
}

// Switching a factor off, new recovery codes and ending sessions need a person with sudo in the browser: no tool does
// any of it, not for the own account and not for anyone else's, whatever the token may.
#[laravel::test]
async fn no_mcp_tool_resets_a_factor(app: Application) -> laravel::Result<()> {
    let root = create!(User::factory() { name: "Root", email: "root@example.com", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    root.give_permission(&MANAGE_USERS).await?;
    let bob = mcp_user("Bob").await?;
    second_factor_on(&bob).await?;
    // Every module on, so every tool is there to be looked at.
    #[cfg(feature = "notes")]
    app::testing::with_notes().await?;
    let token = mcp_token(&root, Area::ALL, false).await?;

    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"security_status".to_owned()), "{tools:?}");
    let changing = [
        "two_factor",
        "recovery",
        "device",
        "session",
        "password_update",
        "passkey",
    ];
    let reaching: Vec<&String> = tools
        .iter()
        .filter(|tool| changing.iter().any(|word| tool.contains(word)))
        // Reading the browsers and the passkeys, and naming a passkey, weaken nothing.
        .filter(|tool| !matches!(tool.as_str(), "devices_list" | "passkeys_list" | "passkeys_rename"))
        .collect();
    assert!(reaching.is_empty(), "{reaching:?}");

    // Fields a tool doesn't know change nothing either.
    mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Bob", "two_factor": false, "recovery_codes": [] }),
    )
    .await;
    assert_eq!(
        db::table("authentication_two_factor")
            .filter(db::col("user_id").eq(bob.id))
            .count()
            .await?,
        1
    );

    Ok(())
}
