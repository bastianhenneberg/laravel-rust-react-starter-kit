//! Agents sign in to MCP in the browser: the person agrees on the consent page, the agent gets a token for the MCP
//! endpoint alone, and it acts there with what the person allowed and may still do. The log keeps the connection and
//! its end, not every hourly token.

#![cfg(feature = "oauth")]

mod common;

use app::features::MailStatus;
use app::http::handlers::{profile, users};
use app::mcp::Area;
use app::models::User;
use app::permissions::{MANAGE_USERS, USE_MCP};
use app::testing::{
    SESSION_READ, SESSION_WRITE, audit_trail, count_queries, mcp, mcp_call, mcp_token, reset_token, with_second_factor,
};
use laravel::feature;
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_authentication::Methods;
use laravel_rust_mcp_access::{McpAction, Outcome};
use laravel_rust_oauth::{Client, Grant};
use laravel_rust_permissions::HasPermissions;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

/// The verifier and its S256 challenge of RFC 7636's example.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const REDIRECT_URI: &str = "http://127.0.0.1:33418/callback";

async fn agent() -> laravel::Result<Client> {
    Ok(Client::public("Claude Code", ["http://127.0.0.1/callback"])
        .await?
        .client)
}

async fn mcp_user(name: &str) -> laravel::Result<User> {
    let user = create!(User::factory() { name }).await?;
    user.give_permission(&USE_MCP).await?;

    Ok(user)
}

fn authorization(client: &Client, scope: &str) -> String {
    format!(
        "response_type=code&client_id={}&redirect_uri=http%3A%2F%2F127.0.0.1%3A33418%2Fcallback\
         &code_challenge={CHALLENGE}&code_challenge_method=S256&scope={}&state=s\
         &resource=http%3A%2F%2Flocalhost%2Fmcp",
        client.client_id,
        scope.replace(' ', "%20").replace(':', "%3A"),
    )
}

async fn ask(app: &Application, user: &User, client: &Client, scope: &str) -> TestResponse {
    app.get(format!("/oauth/authorize?{}", authorization(client, scope)))
        .acting_as(user)
        .header("accept", "application/json")
        .await
}

/// The code the agent gets once the person allows the profile.
async fn allowed_code(app: &Application, user: &User, client: &Client) -> String {
    code_for(app, user, client, "profile", &["profile"]).await
}

/// The person allows `kept`; the agent exchanges the code.
async fn connect(app: &Application, user: &User, client: &Client, scope: &str, kept: &[&str]) -> Value {
    let code = code_for(app, user, client, scope, kept).await;

    app.post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", VERIFIER),
            ("client_id", client.client_id.as_str()),
        ])
        .await
        .json()
}

/// The code of the answer when the person allows `kept`.
async fn code_for(app: &Application, user: &User, client: &Client, scope: &str, kept: &[&str]) -> String {
    let page = ask(app, user, client, scope).await;
    page.assert_ok();
    let answer = app
        .post("/oauth/authorize")
        .acting_as(user)
        .with_cookies_from(&page)
        .json(json!({ "authorization": page.json()["authorization"], "scopes": kept }))
        .await;
    let location = answer.json()["redirect_to"].as_str().unwrap_or_default().to_owned();
    location
        .split(['?', '&'])
        .find_map(|pair| pair.strip_prefix("code="))
        .unwrap_or_default()
        .to_owned()
}

#[laravel::test(app = app::testing::working)]
async fn an_agent_finds_the_server_from_the_mcp_endpoint(app: Application) -> laravel::Result<()> {
    let challenge = app.post("/mcp").json(json!({})).await;
    challenge.assert_unauthorized();
    let header = challenge.header("www-authenticate").unwrap_or_default().to_owned();
    assert!(
        header.contains(r#"resource_metadata="http://localhost/.well-known/oauth-protected-resource/mcp""#),
        "{header}"
    );
    // An agent asks to read the everyday areas to begin with, never for the opt-in ones or writing on its own: it asks
    // for writing when a tool needs it, among the scopes the metadata names.
    let everyday = if cfg!(feature = "notes") {
        "profile users roles service_accounts notes"
    } else {
        "profile users roles service_accounts"
    };
    assert!(header.ends_with(&format!(r#"scope="{everyday}""#)), "{header}");

    app.get("/.well-known/oauth-protected-resource/mcp")
        .await
        .assert_ok()
        .assert_json_path("authorization_servers.0", "http://localhost")
        .assert_json_path("resource", "http://localhost/mcp")
        .assert_json_path(
            "scopes_supported",
            format!("{everyday} mcp:write").split(' ').collect::<Vec<_>>(),
        );
    app.get("/.well-known/oauth-authorization-server")
        .await
        .assert_ok()
        .assert_json_path("issuer", "http://localhost")
        .assert_json_path("authorization_endpoint", "http://localhost/oauth/authorize");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn only_who_may_use_mcp_connects_an_agent(app: Application) -> laravel::Result<()> {
    let client = agent().await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;

    app.get(format!("/oauth/authorize?{}", authorization(&client, "profile")))
        .await
        .assert_redirect();
    ask(&app, &bob, &client, "profile").await.assert_not_found();
    app.get("/oauth/connections").acting_as(&bob).await.assert_not_found();
    assert_eq!(Grant::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_connected_agent_works_through_mcp_with_what_the_person_allowed(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let client = agent().await?;

    let tokens = connect(&app, &ada, &client, "profile mcp:write", &["profile"]).await;
    assert_eq!(tokens["scope"], "profile");
    let access_token = tokens["access_token"].as_str().unwrap_or_default();

    let profile = mcp_call(&app, access_token, "profile_get", json!({})).await;
    assert_eq!(profile["structuredContent"]["name"], "Ada");
    let listed = mcp(&app, access_token, "tools/list", json!({})).await.json();
    let tools: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    // A tool that writes is listed, as Ada may allow writing, but calling it asks the agent to sign in again for it
    // and doesn't run (step-up).
    assert!(tools.contains(&"profile_get"), "{tools:?}");
    assert!(tools.contains(&"profile_update"), "{tools:?}");
    let refused = mcp(
        &app,
        access_token,
        "tools/call",
        json!({ "name": "profile_update", "arguments": { "name": "Eve" } }),
    )
    .await;
    refused.assert_forbidden();
    let challenge = refused.header("www-authenticate").unwrap_or_default().to_owned();
    assert!(challenge.contains(r#"error="insufficient_scope""#), "{challenge}");
    assert!(challenge.contains("mcp:write"), "{challenge}");
    assert!(refused.json()["error"].is_object(), "{}", refused.text());
    assert_eq!(
        User::query().find(ada.id).await?.map(|user| user.name).as_deref(),
        Some("Ada")
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_profile_lists_own_tokens_and_points_to_the_connected_agents(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let client = agent().await?;
    connect(&app, &ada, &client, "profile", &["profile"]).await;

    app.get(route!(profile::edit)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("mcp.tokens", 0)
        .equals("agents", "http://localhost/oauth/connections");
    app.get("/oauth/connections")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/oauth/connections/Index")
        .equals("connections.0.client", "Claude Code");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn with_the_oauth_server_off_the_profile_points_to_no_agents(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    feature::deactivate(laravel_rust_oauth::authorization_server).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("mcp.tokens", 0)
        .missing("agents");
    app.get("/oauth/connections").acting_as(&ada).await.assert_not_found();

    Ok(())
}

/// The packages leave this bridge to the application: authentication tells of a new password, only the listener
/// `revoke_mcp_tokens_after_a_new_password` revokes the account's tokens, and OAuth ends each grant with its token.
/// Without the listener, an agent someone connected with a stolen password stays connected after the owner changed it.
#[laravel::test(app = app::testing::working)]
async fn a_new_password_disconnects_the_agents(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    Methods::current()
        .await?
        .with_password_reset(true)
        .save_without_sudo()
        .await?;
    let mail = mail::fake();
    let ada = mcp_user("Ada").await?;
    let client = agent().await?;
    let still_connected = async |tokens: &Value| {
        let access_token = tokens["access_token"].as_str().unwrap_or_default();
        let answer = mcp(&app, access_token, "ping", json!({})).await;
        Ok::<_, laravel::Error>((answer.status() != 401, Grant::query().count().await?))
    };

    // A password changed in the profile ends what the account connected through OAuth.
    let tokens = connect(&app, &ada, &client, "profile", &["profile"]).await;
    assert_eq!(still_connected(&tokens).await?, (true, 1));
    app.put("/profile/password")
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(json!({
            "password": "a new and long password",
            "password_confirmation": "a new and long password",
        }))
        .await
        .assert_no_content();
    assert_eq!(still_connected(&tokens).await?, (false, 0));

    // ...or chosen through the link of a forgotten password. The account as a request after the change reads it: a
    // consent for it as it was before gives no code.
    let ada = User::query()
        .find(ada.id)
        .await?
        .unwrap_or_else(|| unreachable!("Ada is there"));
    let tokens = connect(&app, &ada, &client, "profile", &["profile"]).await;
    assert_eq!(still_connected(&tokens).await?, (true, 1));
    app.post("/forgot-password")
        .json(json!({ "email": ada.email }))
        .await
        .assert_successful();
    let token = reset_token(&mail).await;
    app.put("/reset-password")
        .json(json!({
            "token": token,
            "email": ada.email,
            "password": "yet another new and long password",
            "password_confirmation": "yet another new and long password",
        }))
        .await
        .assert_successful();
    assert_eq!(still_connected(&tokens).await?, (false, 0));

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_log_keeps_the_connection_and_its_end_not_every_token(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let reader = create!(User::factory().super_admin() { name: "Rita" }).await?;
    let client = agent().await?;
    let tokens = connect(&app, &ada, &client, "profile mcp:write", &["profile", "mcp:write"]).await;
    app.post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", tokens["refresh_token"].as_str().unwrap_or_default()),
            ("client_id", client.client_id.as_str()),
        ])
        .await
        .assert_ok();
    let grant = Grant::query()
        .first()
        .await?
        .unwrap_or_else(|| unreachable!("Ada connected"));
    app.delete(format!("/oauth/connections/{}", grant.id))
        .acting_as(&ada)
        .await
        .assert_redirect();

    let actions: Vec<String> = audit_trail(&reader, "user", ada.id)
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .filter(|action| action.starts_with("mcp_"))
        .collect();
    assert_eq!(actions, ["mcp_agents.disconnected", "mcp_agents.connected"]);

    Ok(())
}

#[laravel::test(app = app::testing::working_in_german)]
async fn a_person_lists_and_disconnects_their_agents_through_mcp(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let bob = mcp_user("Bob").await?;
    let client = agent().await?;
    connect(&app, &ada, &client, "profile", &["profile"]).await;
    connect(&app, &bob, &client, "profile", &["profile"]).await;
    let [bobs, adas] = Grant::query()
        .order_by(Grant::id.desc())
        .get()
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("two grants, not {}", found.len())))?;
    let token = mcp_token(&ada, &[Area::Profile], false).await?;
    let reading = mcp_token(&ada, &[Area::Profile], true).await?;

    let listed = mcp_call(&app, &token, "agents_list", json!({})).await;
    assert_eq!(listed["structuredContent"]["agents"][0]["name"], "Claude Code");
    assert_eq!(listed["structuredContent"]["agents"].as_array().map(Vec::len), Some(1));

    let read_only = mcp(
        &app,
        &reading,
        "tools/call",
        json!({ "name": "agents_disconnect", "arguments": { "agent": adas.id } }),
    )
    .await
    .json();
    assert!(read_only["error"].is_object(), "{read_only}");
    let invalid = mcp_call(&app, &token, "agents_disconnect", json!({})).await;
    assert_eq!(invalid["isError"], true);
    let another = mcp_call(&app, &token, "agents_disconnect", json!({ "agent": bobs.id })).await;
    assert_eq!(another["isError"], true);
    assert_eq!(Grant::query().count().await?, 2);

    let ended = mcp_call(&app, &token, "agents_disconnect", json!({ "agent": adas.id })).await;
    assert_eq!(ended["structuredContent"]["message"], "Agent getrennt.");
    let left: Vec<i64> = Grant::query().get().await?.into_iter().map(|grant| grant.id).collect();
    assert_eq!(left, [bobs.id]);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_agent_tools_check_the_right_before_the_input(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    let users_only = mcp_token(&ada, &[Area::Users], false).await?;
    let invalid = json!({ "agent": "x" });

    // Without the profile's area, neither tool is there to read its input.
    for tool in ["agents_list", "agents_disconnect"] {
        mcp(
            &app,
            &users_only,
            "tools/call",
            json!({ "name": tool, "arguments": invalid }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }
    // ...so nothing reached them to be logged, not even as refused.
    let logged: Vec<(String, Outcome)> = McpAction::query()
        .order_by(McpAction::id)
        .get()
        .await?
        .into_iter()
        .map(|action| (action.tool, action.outcome))
        .collect();
    assert_eq!(logged, []);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_consent_page_offers_only_the_areas_the_person_reaches(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let client = agent().await?;

    let page = ask(&app, &ada, &client, "profile users mcp:write").await;
    let offered: Vec<(String, bool)> = page.json()["scopes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|scope| {
            (
                scope["name"].as_str().unwrap_or_default().to_owned(),
                scope["available"] == true,
            )
        })
        .collect();
    assert_eq!(
        offered,
        [
            ("profile".to_owned(), true),
            ("users".to_owned(), false),
            ("mcp:write".to_owned(), true)
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn an_agent_gets_the_administration_only_when_it_asks_and_from_who_may_give_it(
    app: Application,
) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let rita = create!(User::factory().super_admin() { name: "Rita" }).await?;
    with_second_factor(&rita).await?;
    let client = agent().await?;
    let offered = |page: &TestResponse| -> Vec<(String, bool, bool)> {
        page.json()["scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|scope| {
                (
                    scope["name"].as_str().unwrap_or_default().to_owned(),
                    scope["available"] == true,
                    scope["checked"] == true,
                )
            })
            .collect()
    };

    let unasked = ask(&app, &rita, &client, "profile mcp:write").await;
    assert_eq!(
        offered(&unasked),
        [
            ("profile".to_owned(), true, true),
            ("mcp:write".to_owned(), true, false)
        ]
    );
    let to_rita = ask(&app, &rita, &client, "profile super_admin").await;
    assert_eq!(
        offered(&to_rita),
        [
            ("profile".to_owned(), true, true),
            ("super_admin".to_owned(), true, false)
        ]
    );
    let to_ada = ask(&app, &ada, &client, "profile super_admin").await;
    assert_eq!(
        offered(&to_ada),
        [
            ("profile".to_owned(), true, true),
            ("super_admin".to_owned(), false, false)
        ]
    );

    let ada_tokens = connect(&app, &ada, &client, "profile super_admin", &["profile", "super_admin"]).await;
    assert_eq!(ada_tokens["scope"], "profile");
    let rita_tokens = connect(&app, &rita, &client, "profile super_admin", &["profile", "super_admin"]).await;
    assert_eq!(rita_tokens["scope"], "profile super_admin");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn signing_an_agent_in_stays_within_its_budget(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let client = agent().await?;
    // A first round stores what a first visit stores, such as the switches' defaults.
    connect(&app, &ada, &client, "profile", &["profile"]).await;
    let queries = count_queries();
    let mut used = Vec::new();
    let mut measure = |step: &'static str| {
        used.push((step, queries.swap(0, Ordering::SeqCst)));
    };

    let page = ask(&app, &ada, &client, "profile").await;
    measure("consent page");
    let answer = app
        .post("/oauth/authorize")
        .acting_as(&ada)
        .with_cookies_from(&page)
        .json(json!({ "authorization": page.json()["authorization"], "scopes": ["profile"] }))
        .await;
    measure("approve");
    let location = answer.json()["redirect_to"].as_str().unwrap_or_default().to_owned();
    let code = location
        .split(['?', '&'])
        .find_map(|pair| pair.strip_prefix("code="))
        .unwrap_or_default()
        .to_owned();
    let tokens = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", VERIFIER),
            ("client_id", client.client_id.as_str()),
        ])
        .await
        .json();
    measure("token");
    mcp_call(
        &app,
        tokens["access_token"].as_str().unwrap_or_default(),
        "profile_get",
        json!({}),
    )
    .await;
    measure("mcp call");
    app.get("/oauth/connections").acting_as(&ada).await.assert_ok();
    measure("connections");

    // The approval holds the account in a transaction of its own around the code it stores, so a new password at that
    // moment waits for it or is seen. The token is the code read to find its holder, then one transaction: the holder
    // held first, the code under a lock, a lock for the holder and the agents they gave since counted under it, the
    // holder, the holder held once more as the access token is issued, the access token, the grant, the log's entry
    // naming the holder, the code marked used and the refresh token, besides the switch and the client before it, and
    // the application's other switches, read together once the holder is found.
    assert_eq!(
        used,
        [
            ("consent page", 3 + SESSION_READ),
            ("approve", 8 + SESSION_READ + SESSION_WRITE),
            ("token", 20),
            ("mcp call", 7),
            ("connections", 4 + SESSION_READ)
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_user_form_lists_the_tokens_a_person_issued_not_their_agents(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    mcp_token(&ada, &[Area::Profile], true).await?;
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let client = agent().await?;
    connect(&app, &ada, &client, "profile", &["profile"]).await;

    app.get(route!(app::http::handlers::users::edit, &ada)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("users/Form")
        .has_count("mcp_tokens.tokens", 1)
        .equals("mcp_tokens.tokens.0.name", "Laptop");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_deactivated_person_gets_no_new_token_for_their_agent(app: Application) -> laravel::Result<()> {
    let mut ada = mcp_user("Ada").await?;
    let client = agent().await?;
    let tokens = connect(&app, &ada, &client, "profile", &["profile"]).await;
    let refresh_token = tokens["refresh_token"].as_str().unwrap_or_default();
    update!(ada { is_active: false }).await?;

    let refused = app
        .post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client.client_id.as_str()),
        ])
        .await;

    refused.assert_status(400);
    assert_eq!(refused.json()["error"], "invalid_grant");
    let profile = mcp(
        &app,
        tokens["access_token"].as_str().unwrap_or_default(),
        "tools/list",
        json!({}),
    )
    .await;
    profile.assert_status(401);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn an_agent_stays_disconnected_when_its_person_is_switched_on_again(app: Application) -> laravel::Result<()> {
    an_agent_stays_disconnected(app, true).await
}

// Switched off in the database, as a version that ended nothing left the account.
#[laravel::test(app = app::testing::working)]
async fn an_agent_left_by_an_earlier_version_is_disconnected_when_its_person_is_switched_on(
    app: Application,
) -> laravel::Result<()> {
    an_agent_stays_disconnected(app, false).await
}

async fn switch(app: &Application, admin: &User, user: &User, is_active: bool) -> laravel::Result<()> {
    app.put(route!(users::update, user)?)
        .acting_as(admin)
        .json(json!({ "is_active": is_active }))
        .await
        .assert_redirect_to(route!(users::index)?);

    Ok(())
}

async fn an_agent_stays_disconnected(app: Application, ended_when_off: bool) -> laravel::Result<()> {
    let admin = User::factory()
        .with_permissions([MANAGE_USERS, USE_MCP])
        .with_second_factor()
        .create()
        .await?;
    let mut ada = mcp_user("Ada").await?;
    let client = agent().await?;
    let tokens = connect(&app, &ada, &client, "profile", &["profile"]).await;
    assert_eq!(Grant::query().count().await?, 1);

    if ended_when_off {
        switch(&app, &admin, &ada, false).await?;
        assert_eq!(Grant::query().count().await?, 0);
    } else {
        update!(ada { is_active: false }).await?;
    }
    switch(&app, &admin, &ada, true).await?;

    assert_eq!(Grant::query().count().await?, 0);
    let refused = app
        .post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", tokens["refresh_token"].as_str().unwrap_or_default()),
            ("client_id", client.client_id.as_str()),
        ])
        .await;
    refused.assert_status(400);
    assert_eq!(refused.json()["error"], "invalid_grant");

    Ok(())
}

// A code Ada allowed a moment ago but the agent hasn't exchanged yet gives no token once she is switched off, nor
// once she is switched on again: the mark refuses every code from before.
#[laravel::test(app = app::testing::working)]
async fn an_open_code_gives_no_token_once_its_person_is_switched_off(app: Application) -> laravel::Result<()> {
    let admin = User::factory()
        .with_permissions([MANAGE_USERS, USE_MCP])
        .with_second_factor()
        .create()
        .await?;
    for switched_on_again in [false, true] {
        let ada = mcp_user("Ada").await?;
        let client = agent().await?;
        let code = allowed_code(&app, &ada, &client).await;

        switch(&app, &admin, &ada, false).await?;
        if switched_on_again {
            switch(&app, &admin, &ada, true).await?;
        }

        let refused = app
            .post("/oauth/token")
            .form([
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", REDIRECT_URI),
                ("code_verifier", VERIFIER),
                ("client_id", client.client_id.as_str()),
            ])
            .await;
        refused.assert_status(400);
        assert_eq!(
            refused.json()["error"],
            "invalid_grant",
            "switched on again: {switched_on_again}"
        );
    }

    Ok(())
}

// A build without OAuth that saw a new password left the grant; the mark it left ends the grant here (RFC 9700
// §4.14.2), and the log says why. Until then the agent is no longer listed as connected.
#[laravel::test(app = app::testing::working)]
async fn a_grant_from_before_a_change_another_build_saw_gives_no_new_token(app: Application) -> laravel::Result<()> {
    let ada = mcp_user("Ada").await?;
    let reader = create!(User::factory().super_admin() { name: "Rita" }).await?;
    let client = agent().await?;
    let tokens = connect(&app, &ada, &client, "profile", &["profile"]).await;
    let now = laravel::now().timestamp();
    laravel::db::query!("UPDATE users SET credentials_changed_at = {now} WHERE id = {ada.id}")
        .update()
        .await?;
    laravel::db::query!("DELETE FROM api_tokens WHERE holder_type = 'user' AND holder_id = {ada.id}")
        .update()
        .await?;
    let ada = User::query()
        .find(ada.id)
        .await?
        .unwrap_or_else(|| unreachable!("Ada is there"));
    let listed = app
        .get("/oauth/connections")
        .acting_as(&ada)
        .header("accept", "application/json")
        .await;
    listed.assert_ok();
    assert_eq!(listed.json(), json!([]));
    assert_eq!(Grant::query().count().await?, 1);

    let refused = app
        .post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", tokens["refresh_token"].as_str().unwrap_or_default()),
            ("client_id", client.client_id.as_str()),
        ])
        .await;
    refused.assert_status(400);
    assert_eq!(refused.json()["error"], "invalid_grant");
    assert_eq!(Grant::query().count().await?, 0);

    let [ended, _] = audit_trail(&reader, "user", ada.id)
        .await?
        .into_iter()
        .filter(|entry| entry.action.starts_with("mcp_agents."))
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("connected and disconnected, not {}", found.len())))?;
    assert_eq!(ended.action, "mcp_agents.disconnected");
    assert!(
        serde_json::to_string(&ended.changes)?.contains("credentials_changed"),
        "{:?}",
        ended.changes
    );

    Ok(())
}
