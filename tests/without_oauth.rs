//! A build with MCP and without the `oauth` feature: no authorization server, no agent and no client of a service
//! account, no page section or text of them, while MCP takes its personal tokens as before; and an installation that had
//! OAuth, with its clients, grants and audit entries still in the database, keeps working.

#![cfg(all(feature = "mcp", not(feature = "oauth")))]

mod common;

use app::http::handlers::{profile, service_accounts, users};
use app::mcp::Area;
use app::models::{ServiceAccount, User};
use app::permissions::{MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP, VIEW_AUDIT};
use app::testing::{mcp_call, mcp_token, mcp_tools, with_second_factor};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_audit::http;
use laravel_rust_localization::{Locale, Translator};
use laravel_rust_mcp_access::McpArea;
use laravel_rust_permissions::HasPermissions;

/// The migrations of laravel-rust-oauth, which a build with OAuth ran.
const MIGRATIONS: [&str; 4] = [
    "2026_12_07_100000_create_oauth_clients_table",
    "2026_12_07_100100_create_oauth_grants_table",
    "2026_12_07_100200_create_oauth_authorization_codes_table",
    "2026_12_07_100300_create_oauth_refresh_tokens_table",
];

/// Ada looks after users and service accounts, uses MCP and reads the log.
async fn administrator() -> laravel::Result<User> {
    let ada = create!(User::factory() { name: "Ada" }).await?;
    for permission in [MANAGE_USERS, MANAGE_SERVICE_ACCOUNTS, USE_MCP, VIEW_AUDIT] {
        ada.give_permission(&permission).await?;
    }
    with_second_factor(&ada).await?;

    Ok(ada)
}

/// What a build with OAuth left behind: its migrations, a client of `account` and one `user` connected as an agent with
/// its grant, the switch of the authorization server, and the entries the log wrote about both. The tables are as
/// laravel-rust-oauth creates them, in the columns that name the holder and the client.
async fn left_by_a_build_with_oauth(user: &User, account: &ServiceAccount) -> laravel::Result<()> {
    for migration in MIGRATIONS {
        db::query!("INSERT INTO migrations (migration, batch) VALUES ({migration}, 1)")
            .update()
            .await?;
    }
    db::query!(
        "CREATE TABLE oauth_clients (id bigserial PRIMARY KEY, client_id varchar(255) NOT NULL UNIQUE, \
         name varchar(255) NOT NULL, holder_type varchar(32), holder_id bigint)"
    )
    .update()
    .await?;
    db::query!(
        "CREATE TABLE oauth_grants (id bigserial PRIMARY KEY, oauth_client_id bigint NOT NULL REFERENCES oauth_clients \
         ON DELETE CASCADE, holder_type varchar(32) NOT NULL, holder_id bigint NOT NULL)"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO oauth_clients (client_id, name, holder_type, holder_id) VALUES \
         ('oauth_nightly', 'Nightly', 'service_account', {account.id}), ('oauth_agent', 'Claude', NULL, NULL)"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO oauth_grants (oauth_client_id, holder_type, holder_id) \
         SELECT id, 'user', {user.id} FROM oauth_clients WHERE client_id = 'oauth_agent'"
    )
    .update()
    .await?;
    db::query!("INSERT INTO features (name, scope, value) VALUES ('oauth', '__laravel_global', 'true')")
        .update()
        .await?;
    for (action, subject, id, label) in [
        ("mcp_agents.connected", "user", user.id.to_string(), user.name.as_str()),
        (
            "oauth_clients.created",
            "service_account",
            account.id.to_string(),
            account.name.as_str(),
        ),
    ] {
        db::query!(
            "INSERT INTO audit_entries (occurred_at, action, subject_type, subject_id, subject_label, actor_type, \
             actor_id, actor_label, changes) VALUES (now(), {action}, {subject}, {id}, {label}, 'user', \
             {user.id}, {user.name}, '[]')"
        )
        .update()
        .await?;
    }

    Ok(())
}

#[laravel::test]
async fn no_route_of_oauth_answers(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let account = create!(ServiceAccount::factory() { name: "Nightly" }).await?;

    for page in [
        "/oauth/authorize?response_type=code&client_id=oauth_agent",
        "/oauth/connections",
        "/.well-known/oauth-authorization-server",
    ] {
        app.get(page).acting_as(&ada).await.assert_not_found();
    }
    for endpoint in ["/oauth/token", "/oauth/revoke", "/oauth/register"] {
        app.post(endpoint)
            .form([("grant_type", "client_credentials")])
            .await
            .assert_not_found();
    }
    let clients = format!("/administration/service-accounts/{}/oauth-clients", account.id);
    app.post(&clients)
        .acting_as(&ada)
        .json(json!({ "name": "Backup" }))
        .await
        .assert_not_found();
    app.put(format!("{clients}/1/secret"))
        .acting_as(&ada)
        .await
        .assert_not_found();
    app.delete(format!("{clients}/1"))
        .acting_as(&ada)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_profile_and_a_service_account_show_no_agents_or_clients(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let account = create!(ServiceAccount::factory() { name: "Nightly" }).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("profile/Edit")
        .has("mcp")
        .missing("agents");
    app.get(route!(service_accounts::edit, &account)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("service-accounts/Form")
        .has("account.mcp")
        .missing("clients");

    Ok(())
}

#[laravel::test]
async fn mcp_works_with_personal_tokens(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let token = mcp_token(&ada, &[Area::Profile, Area::ServiceAccounts], false).await?;

    let tools = mcp_tools(&app, &token).await;
    assert!(tools.contains(&"profile_get".to_owned()), "{tools:?}");
    assert!(tools.contains(&"service_accounts_get".to_owned()), "{tools:?}");
    for tool in ["agents_list", "agents_disconnect", "service_account_clients_delete"] {
        assert!(!tools.contains(&tool.to_owned()), "{tool}");
    }
    assert_eq!(
        mcp_call(&app, &token, "profile_get", json!({})).await["structuredContent"]["name"],
        "Ada"
    );

    // A service account's description names its tokens, and no clients.
    let account = create!(ServiceAccount::factory() { name: "Nightly" }).await?;
    let described = mcp_call(
        &app,
        &token,
        "service_accounts_get",
        json!({ "service_account": account.id }),
    )
    .await;
    let described = &described["structuredContent"];
    assert_eq!(described["name"], "Nightly");
    assert_eq!(described["tokens"], json!([]));
    assert!(described.get("oauth_clients").is_none(), "{described}");

    Ok(())
}

#[laravel::test]
async fn the_texts_of_oauth_are_not_loaded(app: Application) -> laravel::Result<()> {
    let translator = app.scope(laravel::resolve::<Translator>).await?;
    for language in ["de", "en"] {
        for key in [
            "app.profile.agents",
            "app.oauth_clients.title",
            "mcp.tools.agents_list",
            "validation.oauth_scopes_required",
        ] {
            assert_eq!(
                translator.translate(&Locale::parse(language)?, key, ()),
                key,
                "{language}"
            );
        }
        // MCP's own texts stay.
        assert_ne!(
            translator.translate(&Locale::parse(language)?, "app.service_accounts.title", ()),
            "app.service_accounts.title",
            "{language}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn deleting_an_account_speaks_of_tokens_but_no_agents(app: Application) -> laravel::Result<()> {
    let translator = app.scope(laravel::resolve::<Translator>).await?;
    for language in ["de", "en"] {
        for key in ["app.users.delete_hint", "app.profile.delete_hint"] {
            let text = translator.translate(&Locale::parse(language)?, key, ()).to_lowercase();
            assert!(
                text.contains("token") && !text.contains("agent"),
                "{language} {key}: {text}"
            );
        }
    }

    Ok(())
}

#[laravel::test]
async fn oauth_brings_no_table_or_migration(app: Application) -> laravel::Result<()> {
    for migration in MIGRATIONS {
        app.assert_database_missing("migrations", json!({ "migration": migration }))
            .await;
    }
    for table in ["oauth_clients", "oauth_grants"] {
        assert!(
            !db::transaction(async |tx| tx.schema().has_table(table).await).await?,
            "{table}"
        );
    }
    assert!(db::transaction(async |tx| tx.schema().has_table("api_tokens").await).await?);

    Ok(())
}

// An installation that ran a build with OAuth keeps its clients, grants and switch; this build leaves them alone, and its
// pages, the log with the entries about agents and clients, and deleting accounts work as before.
#[laravel::test]
async fn what_a_build_with_oauth_left_changes_nothing(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    bob.give_permission(&USE_MCP).await?;
    let account = create!(ServiceAccount::factory() { name: "Nightly" }).await?;
    left_by_a_build_with_oauth(&bob, &account).await?;
    // The last token the agent got, bound to the MCP endpoint for an hour, works there until it ends, as it would have
    // with OAuth; there is no server left to give it the next one. Bob's tokens on his profile are his own.
    let agent = bob
        .create_token("Claude")
        .abilities([Area::Profile.ability()])
        .for_resource(laravel_rust_mcp_access::resource("http://localhost"))
        .expires_in_minutes(60)
        .await?;
    let agent = agent.plain_text_token.expose();
    assert_eq!(
        mcp_call(&app, agent, "profile_get", json!({})).await["structuredContent"]["name"],
        "Bob"
    );

    app.get(route!(profile::edit)?)
        .acting_as(&bob)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("mcp.tokens", json!([]))
        .missing("agents");
    app.get(route!(service_accounts::edit, &account)?)
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_inertia()
        .missing("clients");

    let index = route!(http::index::<User>)?;
    for subject in ["user", "service_account"] {
        app.get(format!("{index}?subject={subject}"))
            .acting_as(&ada)
            .await
            .assert_ok();
    }
    let entries: Vec<i64> = db::table("audit_entries")
        .filter(db::col("action").eq("mcp_agents.connected"))
        .pluck::<i64>("id")
        .await?;
    app.get(route!(http::show::<User>, entries[0])?)
        .acting_as(&ada)
        .header("accept-language", "de")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("entry.subject.label", "Bob")
        .equals("entry.action_label", "Agent verbunden");

    // Deleting the account and the service account leaves their agent's grant and client, which nothing reads any more.
    app.delete(route!(users::destroy, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .await
        .assert_redirect();
    assert!(User::find(bob.id).await?.is_none());
    app.assert_database_has("oauth_grants", json!({ "holder_type": "user", "holder_id": bob.id }))
        .await;
    app.delete(route!(service_accounts::destroy, &account)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .await
        .assert_redirect();
    assert!(ServiceAccount::find(account.id).await?.is_none());
    app.assert_database_has("oauth_clients", json!({ "client_id": "oauth_nightly" }))
        .await;

    Ok(())
}
