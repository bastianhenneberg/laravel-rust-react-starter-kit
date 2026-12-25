//! A service account's clients get tokens with their secret and without a browser. Administrators make them and give
//! them new secrets in the browser, with their access confirmed; a token deletes one, but makes none.

#![cfg(feature = "oauth")]

mod common;

use app::http::handlers::service_accounts;
use app::http::handlers::service_accounts::{oauth_client_secrets, oauth_clients};
use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use app::testing::{audit_trail, flashed, mcp, mcp_call, mcp_token};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_mcp_access::{McpAction, Origin, Outcome};
use laravel_rust_oauth::Client;
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

const PASSWORD: &str = "mein-langes-passwort";

/// Olga looks after service accounts and may use MCP herself, so she may make their clients.
async fn administrator() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP])
            .with_second_factor() { name: "Olga", locale: StoredLocale::stored("de"), password: PASSWORD }
    )
    .await
}

/// An account whose programs look after users, as Olga may too.
async fn account(name: &str) -> laravel::Result<ServiceAccount> {
    let account = create!(ServiceAccount::factory() { name }).await?;
    account.give_permission(&USE_MCP).await?;
    account.give_permission(&MANAGE_USERS).await?;

    Ok(account)
}

/// A token for the MCP endpoint, as a program asks for one with its client's secret.
async fn token_with(app: &Application, client_id: &str, secret: &str) -> TestResponse {
    app.post("/oauth/token")
        .form([
            ("grant_type", "client_credentials"),
            ("client_id", client_id),
            ("client_secret", secret),
            ("scope", "users"),
            ("resource", "http://localhost/mcp"),
        ])
        .await
}

async fn logged() -> laravel::Result<Vec<(String, bool)>> {
    Ok(McpAction::query()
        .order_by(McpAction::id)
        .get()
        .await?
        .into_iter()
        .map(|action| {
            let from_browser = matches!(action.origin(), Origin::Browser { .. });
            (action.tool, from_browser)
        })
        .collect())
}

async fn audited(account: &ServiceAccount) -> laravel::Result<Vec<String>> {
    let reader = create!(User::factory().super_admin() { name: "Rita" }).await?;

    Ok(audit_trail(&reader, "service_account", account.id)
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .filter(|action| action.starts_with("oauth_"))
        .collect())
}

#[laravel::test(app = app::testing::working)]
async fn guests_and_users_without_the_right_change_no_client(app: Application) -> laravel::Result<()> {
    let import = account("Import").await?;
    let client = Client::acting_for(&import, "Nightly")?.await?.client;
    let store = route!(oauth_clients::store, &import)?;
    let rotate = route!(oauth_client_secrets::update, &import, &client)?;
    let destroy = route!(oauth_clients::destroy, &import, &client)?;

    app.post(&store)
        .form([("name", "Backup")])
        .await
        .assert_redirect_to("/login");
    app.put(&rotate).await.assert_redirect_to("/login");
    app.delete(&destroy).await.assert_redirect_to("/login");

    let bob = create!(User::factory() { password: PASSWORD }).await?;
    bob.give_permission(&MANAGE_USERS).await?;
    bob.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&bob).await?;
    app.post(&store)
        .with_cookies_from(&common::with_sudo(&app, &bob, PASSWORD).await)
        .acting_as(&bob)
        .form([("name", "")])
        .await
        .assert_not_found();
    app.put(&rotate).acting_as(&bob).await.assert_not_found();
    app.delete(&destroy).acting_as(&bob).await.assert_not_found();

    app.assert_database_count("oauth_clients", 1).await;
    app.assert_database_has("oauth_clients", json!({ "id": client.id, "name": "Nightly" }))
        .await;
    assert_eq!(logged().await?, []);
    // The secret it had still works: nobody gave it a new one.
    let first = Client::query()
        .first()
        .await?
        .unwrap_or_else(|| unreachable!("made above"));
    assert_eq!(first.client_id, client.client_id);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_client_is_made_with_confirmed_access_and_its_secret_shown_once(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let import = account("Import").await?;
    let page = route!(service_accounts::edit, &import)?;
    let store = route!(oauth_clients::store, &import)?;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;

    // Without having confirmed her access, Olga makes none.
    app.post(&store)
        .acting_as(&olga)
        .from(&page)
        .form([("name", "Nightly")])
        .await
        .assert_invalid_messages(&[("confirmation", "Bestätige zuerst dein Passwort.")]);
    // ...nor one without a name, or with one too long or unprintable.
    for name in ["", &"x".repeat(101), "Nacht\u{7}"] {
        app.post(&store)
            .with_cookies_from(&sudo)
            .acting_as(&olga)
            .from(&page)
            .form([("name", name)])
            .await
            .assert_redirect_back_with_errors(&["name"]);
    }
    app.assert_database_count("oauth_clients", 0).await;

    let made = app
        .post(&store)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .from(&page)
        .form([("name", "Nightly")])
        .await;
    made.assert_redirect_to(&page);
    let shown = flashed(&made, "client_secret").expect("the secret is shown once");
    let toast = flashed(&made, "toast").expect("a toast");
    assert_eq!(toast["message"], json!("Client created. Copy its secret now."));
    let client = Client::query()
        .first()
        .await?
        .unwrap_or_else(|| unreachable!("made above"));
    assert!(client.is_acting_for(&import));
    assert_eq!(
        (
            shown["name"].clone(),
            shown["client_id"].clone(),
            shown["token_url"].clone()
        ),
        (
            json!("Nightly"),
            json!(client.client_id),
            json!("http://localhost/oauth/token")
        )
    );
    let secret = shown["secret"].as_str().unwrap_or_default();
    assert!(secret.starts_with("oauth_cs_"));
    app.assert_database_has(
        "oauth_clients",
        json!({ "name": "Nightly", "kind": "confidential", "holder_type": "service_account", "holder_id": import.id }),
    )
    .await;

    // The program gets its token with the secret, without a browser.
    token_with(&app, &client.client_id, secret).await.assert_ok();

    // ...the page lists it, and the logs keep that Olga made it.
    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("clients.clients", 1)
        .equals("clients.clients.0.name", "Nightly")
        .equals("clients.clients.0.client_id", client.client_id.as_str());
    assert_eq!(logged().await?, [("service_account_clients_create".to_owned(), true)]);
    assert!(
        McpAction::query()
            .get()
            .await?
            .iter()
            .all(|action| !action.arguments.0.to_string().contains(secret))
    );
    assert_eq!(audited(&import).await?, ["oauth_clients.created"]);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn only_who_may_use_mcp_makes_a_client_or_a_secret(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    olga.revoke_permission(&USE_MCP).await?;
    // An account holding nothing Olga lacks, which she may change, so only her missing right stops her.
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    let client = Client::acting_for(&import, "Nightly")?.await?.client;
    let page = route!(service_accounts::edit, &import)?;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;

    app.get(&page)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("clients.create", json!(null))
        .equals("clients.clients.0.rotate", json!(null))
        .satisfies("clients.clients.0.destroy", |href: String| {
            href.ends_with(&format!("/oauth-clients/{}", client.id))
        });
    // ...asked before the input, so an empty name is refused for the right, not for being empty.
    app.post(route!(oauth_clients::store, &import)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .form([("name", "")])
        .await
        .assert_forbidden();
    app.put(route!(oauth_client_secrets::update, &import, &client)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_forbidden();
    app.assert_database_count("oauth_clients", 1).await;
    assert_eq!(audited(&import).await?, ["oauth_clients.created"]);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_new_secret_ends_the_old_one_and_its_token(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let import = account("Import").await?;
    let other = account("Export").await?;
    let new = Client::acting_for(&import, "Nightly")?.await?;
    let old_secret = new.secret.as_ref().map_or_default(|secret| secret.expose().to_owned());
    let theirs = Client::acting_for(&other, "Fremd")?.await?.client;
    let old_token = token_with(&app, &new.client.client_id, &old_secret).await.json();
    let page = route!(service_accounts::edit, &import)?;
    let rotate = route!(oauth_client_secrets::update, &import, &new.client)?;

    app.put(&rotate)
        .acting_as(&olga)
        .from(&page)
        .await
        .assert_invalid_messages(&[("confirmation", "Bestätige zuerst dein Passwort.")]);
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;
    // Another account's client isn't this page's, nor is one that isn't there.
    app.put(route!(oauth_client_secrets::update, &import, &theirs)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_not_found();
    let missing = format!("{}/{}/secret", route!(oauth_clients::store, &import)?, theirs.id + 100);
    app.put(missing)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_not_found();
    token_with(&app, &new.client.client_id, &old_secret).await.assert_ok();

    let rotated = app
        .put(&rotate)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .from(&page)
        .await;
    rotated.assert_redirect_to(&page);
    let shown = flashed(&rotated, "client_secret").expect("the new secret is shown once");
    let new_secret = shown["secret"].as_str().unwrap_or_default();
    assert_ne!(new_secret, old_secret);
    assert_eq!(
        flashed(&rotated, "toast").expect("a toast")["message"],
        json!("New secret created. Copy it now.")
    );

    token_with(&app, &new.client.client_id, &old_secret)
        .await
        .assert_unauthorized();
    mcp(
        &app,
        old_token["access_token"].as_str().unwrap_or_default(),
        "tools/list",
        json!({}),
    )
    .await
    .assert_unauthorized();
    token_with(&app, &new.client.client_id, new_secret).await.assert_ok();
    assert_eq!(
        logged().await?,
        [("service_account_clients_rotate_secret".to_owned(), true)]
    );
    assert_eq!(
        audited(&import).await?,
        ["oauth_clients.secret_rotated", "oauth_clients.created"]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn deleting_an_account_removes_the_clients_acting_for_it(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let import = account("Import").await?;
    let other = account("Export").await?;
    let nightly = Client::acting_for(&import, "Nightly")?.await?.client;
    let theirs = Client::acting_for(&other, "Fremd")?.await?.client;

    app.delete(route!(service_accounts::destroy, &import)?)
        .acting_as(&olga)
        .await
        .assert_redirect();

    app.assert_database_missing("oauth_clients", json!({ "id": nightly.id }))
        .await;
    app.assert_database_has("oauth_clients", json!({ "id": theirs.id }))
        .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn deleting_a_client_ends_its_token(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let import = account("Import").await?;
    let other = account("Export").await?;
    let new = Client::acting_for(&import, "Nightly")?.await?;
    let secret = new.secret.as_ref().map_or_default(|secret| secret.expose().to_owned());
    let theirs = Client::acting_for(&other, "Fremd")?.await?.client;
    let token = token_with(&app, &new.client.client_id, &secret).await.json();
    let page = route!(service_accounts::edit, &import)?;

    app.delete(route!(oauth_clients::destroy, &import, &theirs)?)
        .acting_as(&olga)
        .await
        .assert_not_found();

    let deleted = app
        .delete(route!(oauth_clients::destroy, &import, &new.client)?)
        .acting_as(&olga)
        .from(&page)
        .await;
    deleted.assert_redirect_to(&page);
    assert_eq!(
        flashed(&deleted, "toast").expect("a toast")["message"],
        json!("Client deleted.")
    );
    app.assert_database_missing("oauth_clients", json!({ "id": new.client.id }))
        .await;
    app.assert_database_has("oauth_clients", json!({ "id": theirs.id }))
        .await;
    app.assert_database_count("oauth_grants", 0).await;
    mcp(
        &app,
        token["access_token"].as_str().unwrap_or_default(),
        "tools/list",
        json!({}),
    )
    .await
    .assert_unauthorized();
    token_with(&app, &new.client.client_id, &secret)
        .await
        .assert_unauthorized();
    assert_eq!(logged().await?, [("service_account_clients_delete".to_owned(), true)]);
    assert_eq!(
        audited(&import).await?,
        ["oauth_clients.deleted", "oauth_clients.created"]
    );
    // A removed client stays removed: a new secret for it and a second removal answer 404 and log nothing.
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;
    app.put(route!(oauth_client_secrets::update, &import, &new.client)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_not_found();
    app.delete(route!(oauth_clients::destroy, &import, &new.client)?)
        .acting_as(&olga)
        .await
        .assert_not_found();
    app.assert_database_count("oauth_clients", 1).await;
    assert_eq!(logged().await?, [("service_account_clients_delete".to_owned(), true)]);
    assert_eq!(
        audited(&import).await?,
        ["oauth_clients.deleted", "oauth_clients.created"]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn an_account_holding_more_than_its_administrator_keeps_its_clients(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let stronger = account("Stark").await?;
    stronger.give_permission(&MANAGE_MCP).await?;
    let client = Client::acting_for(&stronger, "Nightly")?.await?.client;
    let theirs = Client::acting_for(&account("Fremd").await?, "Fremd")?.await?.client;
    let sudo = common::with_sudo(&app, &olga, PASSWORD).await;

    app.get(route!(service_accounts::edit, &stronger)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("clients.create", json!(null))
        .equals("clients.clients.0.rotate", json!(null))
        .equals("clients.clients.0.destroy", json!(null));
    app.post(route!(oauth_clients::store, &stronger)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .form([("name", "")])
        .await
        .assert_forbidden();
    app.put(route!(oauth_client_secrets::update, &stronger, &client)?)
        .with_cookies_from(&sudo)
        .acting_as(&olga)
        .await
        .assert_forbidden();
    app.delete(route!(oauth_clients::destroy, &stronger, &client)?)
        .acting_as(&olga)
        .await
        .assert_forbidden();
    // Another account's client is as missing through it as one that never was: the address names a client by its
    // sequential id.
    for id in [theirs.id, theirs.id + 1000] {
        app.put(route!(oauth_client_secrets::update, &stronger, id)?)
            .with_cookies_from(&sudo)
            .acting_as(&olga)
            .await
            .assert_not_found();
        app.delete(route!(oauth_clients::destroy, &stronger, id)?)
            .acting_as(&olga)
            .await
            .assert_not_found();
    }
    app.assert_database_count("oauth_clients", 2).await;

    Ok(())
}

fn refusal(result: &Value) -> (Value, Value) {
    (result["isError"].clone(), result["content"][0]["text"].clone())
}

#[laravel::test(app = app::testing::working)]
async fn a_token_lists_and_deletes_clients(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
    let import = account("Import").await?;
    let other = account("Export").await?;
    let stronger = account("Stark").await?;
    stronger.give_permission(&MANAGE_MCP).await?;
    let new = Client::acting_for(&import, "Nightly")?.await?;
    let theirs = Client::acting_for(&other, "Fremd")?.await?.client;
    let kept = Client::acting_for(&stronger, "Bleibt")?.await?.client;
    let delete = |account: &ServiceAccount, client: &str| json!({ "service_account": account.id, "client": client });

    let described = mcp_call(
        &app,
        &token,
        "service_accounts_get",
        json!({ "service_account": import.id }),
    )
    .await;
    assert_eq!(
        described["structuredContent"]["oauth_clients"],
        json!([{ "client_id": new.client.client_id, "name": "Nightly", "created_at": new.client.created_at }])
    );
    assert!(!described.to_string().contains("oauth_cs_"));

    // The account comes before the input: one that isn't there is not found, one holding more is refused.
    let refused = mcp_call(
        &app,
        &token,
        "service_account_clients_delete",
        json!({ "service_account": other.id + 100 }),
    )
    .await;
    assert_eq!(refusal(&refused), (json!(true), json!("Nicht gefunden.")));
    let refused = mcp_call(
        &app,
        &token,
        "service_account_clients_delete",
        json!({ "service_account": stronger.id }),
    )
    .await;
    assert_eq!(refused["isError"], json!(true));
    assert_eq!(refused["structuredContent"]["errors"], json!(null), "{refused}");
    // ...then the input, then the client, which must be the account's.
    let invalid = mcp_call(
        &app,
        &token,
        "service_account_clients_delete",
        json!({ "service_account": import.id }),
    )
    .await;
    assert!(invalid["structuredContent"]["errors"]["client"].is_array(), "{invalid}");
    let refused = mcp_call(
        &app,
        &token,
        "service_account_clients_delete",
        delete(&import, &theirs.client_id),
    )
    .await;
    assert_eq!(refusal(&refused), (json!(true), json!("Nicht gefunden.")));

    let deleted = mcp_call(
        &app,
        &token,
        "service_account_clients_delete",
        delete(&import, &new.client.client_id),
    )
    .await;
    assert_eq!(
        deleted["structuredContent"]["message"],
        json!("Client-Zugang gelöscht.")
    );
    app.assert_database_missing("oauth_clients", json!({ "id": new.client.id }))
        .await;
    app.assert_database_count("oauth_clients", 2).await;
    assert!(Client::query().find(kept.id).await?.is_some());
    assert_eq!(
        audited(&import).await?,
        ["oauth_clients.deleted", "oauth_clients.created"]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_console_makes_a_client_for_a_service_account(app: Application) -> laravel::Result<()> {
    let import = account("Import").await?;

    app.command(&format!(
        "oauth:client Nightly --acting-for service_account:{}",
        import.id
    ))
    .await
    .assert_successful()
    .assert_output_contains("oauth_cs_");
    app.command("oauth:client Nobody --acting-for user:1")
        .await
        .assert_failed();

    let client = Client::query()
        .first()
        .await?
        .unwrap_or_else(|| unreachable!("made above"));
    assert!(client.is_acting_for(&import));
    assert_eq!(audited(&import).await?, ["oauth_clients.created"]);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn no_tool_makes_a_client_and_without_the_right_none_deletes_one(app: Application) -> laravel::Result<()> {
    let olga = administrator().await?;
    let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
    let import = account("Import").await?;
    let delete = |account: &ServiceAccount, client: &str| json!({ "service_account": account.id, "client": client });

    // A token makes no client and no secret, or it could make itself a way in that outlives it.
    let tools = mcp(&app, &token, "tools/list", json!({})).await.json();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| name.contains("client"))
        .collect();
    assert_eq!(names, ["service_account_clients_delete"]);

    // ...and without the right, the tool isn't there to read any input.
    olga.revoke_permission(&MANAGE_SERVICE_ACCOUNTS).await?;
    mcp(
        &app,
        &token,
        "tools/call",
        json!({ "name": "service_account_clients_delete", "arguments": delete(&import, "") }),
    )
    .await
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: service_account_clients_delete" } }));
    let outcomes: Vec<(String, Outcome)> = McpAction::query()
        .order_by(McpAction::id)
        .get()
        .await?
        .into_iter()
        .map(|action| (action.tool, action.outcome))
        .collect();
    assert_eq!(outcomes, []);
    app.assert_database_count("oauth_clients", 0).await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_deactivated_account_gets_no_token(app: Application) -> laravel::Result<()> {
    let mut account = account("Warenwirtschaft").await?;
    let new = Client::acting_for(&account, "Nächtlicher Import")?.await?;
    let secret = new.secret.as_ref().map_or_default(|secret| secret.expose().to_owned());
    update!(account { is_active: false }).await?;

    let refused = token_with(&app, &new.client.client_id, &secret).await;

    refused.assert_status(400);
    assert_eq!(refused.json()["error"], "unauthorized_client");
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}
