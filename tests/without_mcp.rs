//! A build without the `mcp` feature: no MCP endpoint, OAuth route, token, agent or service account, no page, menu
//! entry, right or text of them, and an installation that had them, with its service accounts, tokens, switches,
//! granted rights and audit entries still in the database, keeps working.

#![cfg(not(feature = "mcp"))]

mod common;

#[path = "../database/migrations/mcp/2026_12_04_150000_create_service_accounts_tables.rs"]
mod create_service_accounts_tables;
#[path = "../database/migrations/mcp/2026_12_07_110000_index_service_accounts_created_by.rs"]
mod index_service_accounts_created_by;

use app::http::handlers::{profile, users};
use app::models::User;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, VIEW_AUDIT};
use app::testing::with_second_factor;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_audit::http;
use laravel_rust_localization::{Locale, Translator};
use laravel_rust_permissions::{HasPermissions, Role, roles};
use serde_json::Value;

const MIGRATIONS: [&str; 2] = [
    "2026_12_04_150000_create_service_accounts_tables",
    "2026_12_07_110000_index_service_accounts_created_by",
];

/// The rights a build with MCP declares, which this one doesn't know.
const MCP_RIGHTS: [&str; 3] = ["mcp.use", "mcp.manage", "administration.service_accounts"];

async fn super_admin() -> laravel::Result<User> {
    let root = User::factory().super_admin().create().await?;
    with_second_factor(&root).await?;

    Ok(root)
}

/// Who manages users and roles and reads the log, the pages that showed MCP's tokens, rights and entries.
async fn administrator() -> laravel::Result<User> {
    let ada = create!(User::factory() { name: "Ada" }).await?;
    for permission in [MANAGE_USERS, MANAGE_ROLES, VIEW_AUDIT] {
        ada.give_permission(&permission).await?;
    }
    with_second_factor(&ada).await?;

    Ok(ada)
}

/// What a build with MCP left behind: the service accounts' tables with an account `user` created and its migrations,
/// a token of `user` in the token table, MCP's switches, its rights granted to `user` and to a role, and the entries
/// the log wrote about the account and the token. The token table is as laravel-rust-api-tokens creates it, in the
/// columns that name its holder.
async fn left_by_a_build_with_mcp(user: &User) -> laravel::Result<Role> {
    db::transaction(async |tx| {
        create_service_accounts_tables::migrate(tx).await?;
        index_service_accounts_created_by::migrate(tx).await
    })
    .await?;
    for migration in MIGRATIONS {
        db::query!("INSERT INTO migrations (migration, batch) VALUES ({migration}, 1)")
            .update()
            .await?;
    }
    db::query!(
        "INSERT INTO service_accounts (name, created_by, created_at, updated_at) VALUES ('Wartung', {user.id}, now(), now())"
    )
    .update()
    .await?;
    db::query!(
        "CREATE TABLE api_tokens (id bigserial PRIMARY KEY, holder_type varchar(32) NOT NULL, holder_id bigint NOT NULL, \
         name varchar(255) NOT NULL)"
    )
    .update()
    .await?;
    db::query!("INSERT INTO api_tokens (holder_type, holder_id, name) VALUES ('user', {user.id}, 'Laptop')")
        .update()
        .await?;
    for (name, value) in [("mcp-access", "true"), ("mcp-access_areas", r#"{"roles":"off"}"#)] {
        db::query!("INSERT INTO features (name, scope, value) VALUES ({name}, '__laravel_global', {value})")
            .update()
            .await?;
    }
    let helpers = create!(Role { name: "Helfer" }).await?;
    helpers.grant(&MANAGE_USERS).await?;
    for right in MCP_RIGHTS {
        db::query!("INSERT INTO user_permissions (user_id, permission) VALUES ({user.id}, {right})")
            .update()
            .await?;
        db::query!("INSERT INTO role_permissions (role_id, permission) VALUES ({helpers.id}, {right})")
            .update()
            .await?;
    }
    for (action, subject, label) in [
        ("created", "service_account", "Wartung"),
        ("mcp_tokens.issued", "user", user.name.as_str()),
    ] {
        db::query!(
            "INSERT INTO audit_entries (occurred_at, action, subject_type, subject_id, subject_label, actor_type, \
             actor_id, actor_label, changes) VALUES (now(), {action}, {subject}, '1', {label}, 'user', {user.id}, \
             {user.name}, '[]')"
        )
        .update()
        .await?;
    }

    Ok(helpers)
}

#[laravel::test]
async fn no_route_of_mcp_answers(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;

    for page in [
        "/administration/service-accounts",
        "/administration/service-accounts/create",
        "/administration/mcp/tokens",
        "/administration/mcp/actions",
        "/super-admin/mcp/settings",
        "/oauth/authorize",
        "/oauth/connections",
        "/.well-known/oauth-authorization-server",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        app.get(page).acting_as(&root).await.assert_not_found();
    }
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    app.post("/mcp").json(call).await.assert_not_found();
    app.post("/oauth/token")
        .form([("grant_type", "client_credentials")])
        .await
        .assert_not_found();
    app.post("/profile/mcp-tokens")
        .acting_as(&root)
        .json(json!({ "name": "Laptop" }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn no_menu_names_mcp_or_the_service_accounts(app: Application) -> laravel::Result<()> {
    let root = super_admin().await?;

    app.get(route!(users::index)?)
        .acting_as(&root)
        .await
        .assert_inertia()
        .satisfies("navigation", |items: Vec<Value>| {
            items.iter().all(|item| {
                let href = item["href"].as_str().unwrap_or_default();
                !href.contains("/mcp") && !href.contains("/service-accounts")
            })
        })
        .satisfies("super_admin_menu", |menu: Vec<Value>| {
            menu.iter()
                .all(|entry| !entry["href"].as_str().unwrap_or_default().contains("/mcp"))
        })
        .missing("translations.app.nav.mcp")
        .missing("translations.app.nav.service_accounts")
        .missing("translations.mcp-access");

    Ok(())
}

#[laravel::test]
async fn the_profile_and_an_accounts_page_list_no_tokens(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let bob = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("profile/Edit")
        .missing("mcp")
        .missing("agents");
    app.get(route!(users::edit, &bob)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("users/Form")
        .missing("mcp_tokens")
        .satisfies("access.groups", |groups: Vec<Value>| {
            groups.iter().all(|group| {
                group["permissions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|permission| !MCP_RIGHTS.contains(&permission["name"].as_str().unwrap_or_default()))
            })
        });

    Ok(())
}

#[laravel::test]
async fn the_texts_of_mcp_are_not_loaded(app: Application) -> laravel::Result<()> {
    let translator = app.scope(laravel::resolve::<Translator>).await?;
    for language in ["de", "en"] {
        for key in [
            "app.nav.mcp",
            "app.service_accounts.title",
            "app.users.mcp_tokens",
            "app.profile.agents",
            "app.users.created_link_by_a_person",
            "mcp.tools.profile_get",
            "mcp-access.not_found",
            "permissions.mcp.use",
            "permissions.administration.service_accounts",
            "validation.api_tokens_unauthenticated",
            "validation.service_account_name_taken",
        ] {
            assert_eq!(
                translator.translate(&Locale::parse(language)?, key, ()),
                key,
                "{language}"
            );
        }
    }

    Ok(())
}

#[laravel::test]
async fn deleting_an_account_speaks_of_no_tokens(app: Application) -> laravel::Result<()> {
    let translator = app.scope(laravel::resolve::<Translator>).await?;
    for language in ["de", "en"] {
        for key in [
            "app.users.delete_hint",
            "app.profile.delete_hint",
            "app.console.confirm_delete",
        ] {
            let text = translator.translate(&Locale::parse(language)?, key, ());
            assert_ne!(text, key, "{language}");
            let lower = text.to_lowercase();
            assert!(
                !lower.contains("token") && !lower.contains("agent"),
                "{language} {key}: {text}"
            );
        }
    }

    Ok(())
}

#[laravel::test]
async fn mcp_brings_no_table_or_migration(app: Application) -> laravel::Result<()> {
    for migration in MIGRATIONS {
        app.assert_database_missing("migrations", json!({ "migration": migration }))
            .await;
    }
    for table in ["service_accounts", "api_tokens", "oauth_clients"] {
        assert!(
            !db::transaction(async |tx| tx.schema().has_table(table).await).await?,
            "{table}"
        );
    }

    Ok(())
}

// An installation that ran a build with MCP keeps its tables, rows and switches; this build leaves them alone, and its
// pages, the log with the entries about MCP among them, and deleting an account work as before.
#[laravel::test]
async fn what_a_build_with_mcp_left_changes_nothing(app: Application) -> laravel::Result<()> {
    let ada = administrator().await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let helpers = left_by_a_build_with_mcp(&bob).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&bob)
        .await
        .assert_ok()
        .assert_inertia()
        .missing("mcp");
    app.get(route!(users::edit, &bob)?)
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_inertia()
        .missing("mcp_tokens")
        .equals("access.direct", json!([]));
    app.get(route!(roles::edit, &helpers)?)
        .acting_as(&ada)
        .await
        .assert_ok();

    let index = route!(http::index::<User>)?;
    app.get(&index).acting_as(&ada).await.assert_ok();
    app.get(format!("{index}?subject=service_account"))
        .acting_as(&ada)
        .await
        .assert_ok();
    let entries: Vec<i64> = db::table("audit_entries")
        .filter(db::col("subject_type").eq("service_account"))
        .pluck::<i64>("id")
        .await?;
    app.get(route!(http::show::<User>, entries[0])?)
        .acting_as(&ada)
        .header("accept-language", "de")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("entry.subject.label", "Wartung")
        .equals("entry.subject.kind_label", "Dienstkonto");
    let issued: Vec<i64> = db::table("audit_entries")
        .filter(db::col("action").eq("mcp_tokens.issued"))
        .pluck::<i64>("id")
        .await?;
    app.get(route!(http::show::<User>, issued[0])?)
        .acting_as(&ada)
        .header("accept-language", "de")
        .await
        .assert_inertia()
        .equals("entry.action_label", "Token ausgestellt");

    // Deleting the account that made the service account sets its creator to null, as the table's key says, and leaves
    // its token, which nothing reads any more.
    app.delete(route!(users::destroy, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .await
        .assert_redirect();
    assert!(User::find(bob.id).await?.is_none());
    app.assert_database_has("service_accounts", json!({ "name": "Wartung", "created_by": null }))
        .await;
    app.assert_database_has("api_tokens", json!({ "holder_id": bob.id }))
        .await;

    Ok(())
}
