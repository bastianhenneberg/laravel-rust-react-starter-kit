#![cfg(feature = "mcp")]

use std::sync::atomic::Ordering;

use app::http::handlers::{profile, users};
use app::mcp::Area;
use app::models::{SERVICE_ACCOUNT, ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_MCP, MANAGE_ROLES, MANAGE_USERS, USE_MCP};
use app::testing::{SESSION_READ, count_queries, flashed, mcp, mcp_call, mcp_token, mcp_tools};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use laravel_rust_api_tokens::{ApiToken, USER};
use laravel_rust_mcp_access::oversight::{actions, tokens};
use laravel_rust_mcp_access::{McpAction, Outcome};
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

/// Someone who manages MCP, and so sees everyone's tokens and the log.
async fn overseer(locale: &str) -> laravel::Result<User> {
    let olga = create!(User::factory() { name: "Olga", locale: StoredLocale::stored(locale) }).await?;
    olga.give_permission(&MANAGE_MCP).await?;
    olga.give_permission(&USE_MCP).await?;

    Ok(olga)
}

/// A user with an MCP token, returning the token's id.
async fn holder(name: &str) -> laravel::Result<(User, i64)> {
    let user = create!(User::factory() { name }).await?;
    user.give_permission(&USE_MCP).await?;
    let token = another_token(&user).await?;

    Ok((user, token))
}

/// Gives `user` one more token, returning its id.
async fn another_token(user: &User) -> laravel::Result<i64> {
    mcp_token(user, &[Area::Profile], false).await?;

    ApiToken::query()
        .filter(ApiToken::holder_id.eq(user.id))
        .order_by(ApiToken::id.desc())
        .first_or_fail()
        .await
        .map(|token| token.id)
}

/// An entry of the log, as a call of `tool` by `user`'s token would leave it.
async fn logged(user: &User, token: i64, tool: &str, outcome: Outcome, minutes_ago: i64) -> laravel::Result<McpAction> {
    create!(McpAction {
        holder_type: USER.to_owned(),
        holder_id: user.id,
        holder_name: user.name.clone(),
        token_id: Some(token),
        token_name: "Laptop".to_owned(),
        tool: tool.to_owned(),
        arguments: Json(json!({ "name": "New" })),
        outcome,
        created_at: laravel::now().minus(minutes_ago.minutes()).timestamp(),
    })
    .await
}

#[laravel::test]
async fn only_those_who_manage_mcp_get_in(app: Application) -> laravel::Result<()> {
    let (bob, token) = holder("Bob").await?;
    let pages = [route!(tokens::index)?, route!(actions::index)?];
    let revoking = [
        route!(tokens::destroy, token)?,
        route!(tokens::revoke_all, USER, bob.id)?,
    ];

    for page in &pages {
        app.get(page).await.assert_redirect_to("/login");
    }
    for revoke in &revoking {
        app.delete(revoke).await.assert_redirect_to("/login");
    }

    // Managing users or roles is not enough.
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    for page in &pages {
        app.get(page).acting_as(&admin).await.assert_not_found();
    }
    for revoke in &revoking {
        app.delete(revoke).acting_as(&admin).await.assert_not_found();
    }
    assert_eq!(ApiToken::query().count().await?, 1);

    let olga = overseer("de").await?;
    app.get(route!(profile::edit)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("administration.href", "/administration/mcp/tokens");
    app.get(&pages[0])
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("navigation.0.title", "MCP-Zugänge")
        .equals("navigation.1.title", "MCP-Protokoll");

    Ok(())
}

#[laravel::test]
async fn everyones_tokens_are_listed_with_their_holder_client_and_status(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let (ada, ada_token) = holder("Ada").await?;
    let (bob, bob_token) = holder("Bob").await?;
    let (_, old_token) = holder("Cleo").await?;
    let root = create!(User::factory().super_admin() { name: "Root" }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    mcp_token(&root, &[Area::Profile], false).await?;
    let mut used = ApiToken::find_or_fail(ada_token).await?;
    update!(used {
        last_used_at: Some(laravel::now().minus(3.minutes()).timestamp())
    })
    .await?;
    laravel::db::query!(
        "INSERT INTO mcp_token_clients (token_id, name, created_at, updated_at)
            VALUES ({ada_token}, 'claude-code 2.1.0', now(), now())"
    )
    .update()
    .await?;
    let mut idle = ApiToken::find_or_fail(bob_token).await?;
    update!(idle {
        last_used_at: Some(laravel::now().minus(2.hours()).timestamp())
    })
    .await?;
    let mut expired = ApiToken::find_or_fail(old_token).await?;
    update!(expired {
        expires_at: laravel::now().minus(1.days()).timestamp()
    })
    .await?;
    // Bob holds what Olga lacks, so she sees his token but may not end it.
    bob.give_permission(&MANAGE_ROLES).await?;

    let list = route!(tokens::index)?;
    app.get(&list)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Tokens")
        .has_count("tokens", 3)
        .equals("tokens.0.holder.name", "Ada")
        .equals("tokens.0.holder.href", json!(null))
        .equals("tokens.0.connected", true)
        .equals("tokens.0.last_client", "claude-code 2.1.0")
        .satisfies("tokens.0.revoke", |revoke: String| revoke.ends_with(&format!("/{ada_token}")))
        .equals("tokens.1.holder.name", "Bob")
        .equals("tokens.1.connected", false)
        .equals("tokens.1.revoke", json!(null))
        .equals("tokens.2.holder.name", "Cleo")
        .equals("tokens.2.expired", true)
        .equals("holders", json!([{ "id": format!("user:{}", ada.id), "name": "Ada" }, { "id": format!("user:{}", bob.id), "name": "Bob" }, { "id": format!("user:{}", expired.holder_id), "name": "Cleo" }]))
        .equals("revoke_all", json!(null));

    for (status, name) in [("connected", "Ada"), ("idle", "Bob"), ("expired", "Cleo")] {
        app.get(format!("{list}?status={status}"))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .has_count("tokens", 1)
            .equals("tokens.0.holder.name", name);
    }
    app.get(format!("{list}?holder=user:{}", ada.id))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("tokens", 1)
        .equals("holder_name", "Ada")
        .satisfies("revoke_all", |revoke: String| {
            revoke.ends_with(&format!("/holders/user/{}/tokens", ada.id))
        });
    app.get(format!("{list}?holder=user:{}", bob.id))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("revoke_all", json!(null));
    // Asking for the super admin by id tells neither their name nor their tokens.
    app.get(format!("{list}?holder=user:{}", root.id))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("tokens", 0)
        .equals("holder_name", json!(null))
        .satisfies("holders", |holders: Vec<Value>| {
            holders.iter().all(|holder| holder["name"] != "Root")
        });

    // The super admin sees their own as well, and where to find each account if they manage those.
    root.give_permission(&MANAGE_MCP).await?;
    root.give_permission(&MANAGE_USERS).await?;
    app.get(&list)
        .acting_as(&root)
        .await
        .assert_inertia()
        .has_count("tokens", 4)
        .satisfies("tokens.0.holder.href", |href: String| {
            href.ends_with(&format!("/users/{}/edit", ada.id))
        });

    Ok(())
}

// An app that also gives tokens to its devices, say, which the list leaves out: they don't count either.
#[laravel::test]
async fn tokens_of_a_kind_of_holder_the_app_does_not_know_are_not_counted(app: Application) -> laravel::Result<()> {
    let olga = overseer("en").await?;
    let (bob, _) = holder("Bob").await?;
    for _ in 0..27 {
        let mut token = ApiToken::find_or_fail(another_token(&bob).await?).await?;
        update!(token { holder_type: "device" }).await?;
    }

    app.get(route!(tokens::index)?)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("pages.total", 1)
        .has_count("tokens", 1)
        .equals("tokens.0.holder.name", "Bob");

    Ok(())
}

#[laravel::test]
async fn the_token_list_sorts_as_asked_and_ignores_a_column_it_cannot_sort(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let (ada, never_used) = holder("Ada").await?;
    let used_earlier = another_token(&ada).await?;
    let used_last = another_token(&ada).await?;
    for (id, name, hours_ago) in [(used_earlier, "Bravo", 5), (used_last, "Charlie", 1)] {
        let mut token = ApiToken::find_or_fail(id).await?;
        update!(token {
            name: name.to_owned(),
            last_used_at: Some(laravel::now().minus(hours_ago.hours()).timestamp())
        })
        .await?;
    }
    let mut first = ApiToken::find_or_fail(never_used).await?;
    update!(first {
        name: "Alpha".to_owned()
    })
    .await?;
    let list = route!(tokens::index)?;

    for (query, sort, direction, order) in [
        ("", "last_used", "desc", [used_last, used_earlier, never_used]),
        (
            "?sort=last_used&direction=asc",
            "last_used",
            "asc",
            [used_earlier, used_last, never_used],
        ),
        ("?sort=name", "name", "asc", [never_used, used_earlier, used_last]),
        (
            "?sort=name&direction=desc",
            "name",
            "desc",
            [used_last, used_earlier, never_used],
        ),
        (
            "?sort=created&direction=asc",
            "created",
            "asc",
            [never_used, used_earlier, used_last],
        ),
        (
            "?sort=holder&direction=sideways",
            "last_used",
            "desc",
            [used_last, used_earlier, never_used],
        ),
    ] {
        app.get(format!("{list}{query}"))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .equals("query.sort", sort)
            .equals("query.direction", direction)
            .equals("tokens.0.id", order[0])
            .equals("tokens.1.id", order[1])
            .equals("tokens.2.id", order[2]);
    }

    Ok(())
}

// Tokens of the same name keep one order, the id's, so none of them moves to another page between two visits.
#[laravel::test]
async fn tokens_of_the_same_name_keep_their_order(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let (ada, first) = holder("Ada").await?;
    let second = another_token(&ada).await?;
    let third = another_token(&ada).await?;
    for id in [first, second, third] {
        let mut token = ApiToken::find_or_fail(id).await?;
        update!(token {
            name: "Gleich".to_owned()
        })
        .await?;
    }

    for (query, order) in [
        ("?sort=name", [first, second, third]),
        ("?sort=name&direction=desc", [third, second, first]),
    ] {
        app.get(format!("{}{query}", route!(tokens::index)?))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .equals("tokens.0.id", order[0])
            .equals("tokens.1.id", order[1])
            .equals("tokens.2.id", order[2]);
    }

    Ok(())
}

#[laravel::test]
async fn the_token_list_reads_the_same_however_many_holders(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    holder("Ada").await?;
    let list = route!(tokens::index)?;
    app.get(&list).acting_as(&olga).await.assert_ok();

    let queries = count_queries();
    app.get(&list).acting_as(&olga).await.assert_ok();
    let one = queries.swap(0, Ordering::SeqCst);
    for name in ["Bob", "Cleo", "Dan", "Eve", "Finn"] {
        holder(name).await?;
    }
    queries.store(0, Ordering::SeqCst);
    app.get(&list).acting_as(&olga).await.assert_ok();
    let many = queries.load(Ordering::SeqCst);

    assert_eq!(many, one, "one holder: {one} queries, six: {many}");
    // The switches with one query, as in production.
    assert!(one <= 8 + SESSION_READ, "{one} queries");

    Ok(())
}

#[laravel::test]
async fn a_token_or_all_of_a_holder_are_revoked_with_a_toast(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let (ada, first) = holder("Ada").await?;
    let second = another_token(&ada).await?;
    let third = another_token(&ada).await?;
    let (bob, bobs) = holder("Bob").await?;
    let list = route!(tokens::index)?;

    let revoked = app
        .delete(route!(tokens::destroy, first)?)
        .acting_as(&olga)
        .from(&list)
        .await;
    revoked.assert_redirect_to(&list);
    assert_eq!(
        flashed(&revoked, "toast"),
        Some(json!({ "type": "success", "message": "mcp-access.tokens.revoked" }))
    );
    app.assert_database_missing("api_tokens", json!({ "id": first })).await;

    let all = app
        .delete(route!(tokens::revoke_all, USER, ada.id)?)
        .acting_as(&olga)
        .from(&list)
        .await;
    all.assert_redirect_to(&list);
    assert_eq!(
        flashed(&all, "toast"),
        Some(json!({ "type": "success", "message": "mcp-access.tokens.revoked_all", "replace": { "count": 2 } }))
    );
    for gone in [second, third] {
        app.assert_database_missing("api_tokens", json!({ "id": gone })).await;
    }
    app.assert_database_has("api_tokens", json!({ "id": bobs })).await;
    // Without a token, Ada is nobody Olga may name by her id, as she manages MCP and not users.
    let filtered = format!("{list}?holder=user:{}", ada.id);
    app.get(&filtered)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("tokens", 0)
        .equals("holder_name", json!(null))
        .equals("revoke_all", json!(null))
        .satisfies("holders", |holders: Vec<Value>| {
            holders.iter().all(|holder| holder["id"] != format!("user:{}", ada.id))
        });
    // ...while whoever manages users anyway sees her stay chosen, though she holds no token anymore.
    olga.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&olga).await?;
    app.get(&filtered)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("holder_name", "Ada")
        .satisfies("holders", |holders: Vec<Value>| {
            holders.iter().any(|holder| holder["id"] == format!("user:{}", ada.id))
        });

    // Nobody ends the access of an account holding more, nor learns of a super admin's.
    bob.give_permission(&MANAGE_ROLES).await?;
    app.delete(route!(tokens::destroy, bobs)?)
        .acting_as(&olga)
        .await
        .assert_forbidden();
    app.delete(route!(tokens::revoke_all, USER, bob.id)?)
        .acting_as(&olga)
        .await
        .assert_forbidden();
    let root = create!(User::factory().super_admin() { name: "Root" }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    let roots = another_token(&root).await?;
    app.delete(route!(tokens::destroy, roots)?)
        .acting_as(&olga)
        .await
        .assert_not_found();
    for kept in [bobs, roots] {
        app.assert_database_has("api_tokens", json!({ "id": kept })).await;
    }

    Ok(())
}

#[laravel::test]
async fn the_log_of_everyone_is_filtered_and_paged(app: Application) -> laravel::Result<()> {
    app.travel_to(date(2026, 12, 5).at(12, 0, 0, 0).in_tz("UTC")?);
    let olga = overseer("en").await?;
    let (ada, ada_token) = holder("Ada").await?;
    let (bob, bob_token) = holder("Bob").await?;
    let root = create!(User::factory().super_admin() { name: "Root" }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    let roots = another_token(&root).await?;
    logged(&ada, ada_token, "users_update", Outcome::Done, 60 * 24 * 3).await?;
    logged(&ada, ada_token, "roles_create", Outcome::Denied, 30).await?;
    logged(&bob, bob_token, "users_update", Outcome::Invalid, 10).await?;
    logged(&root, roots, "theme_set", Outcome::Done, 5).await?;
    let log = route!(actions::index)?;

    app.get(&log)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .component("vendor/mcp-access/Actions")
        .has_count("actions", 3)
        .equals("actions.0.holder", "Bob")
        .equals("actions.0.tool", "users_update")
        .equals("actions.0.outcome", "invalid")
        .equals("actions.0.arguments", json!({ "name": "New" }))
        .equals("actions.2.holder", "Ada")
        .equals(
            "holders",
            json!([{ "id": format!("user:{}", ada.id), "name": "Ada" }, { "id": format!("user:{}", bob.id), "name": "Bob" }]),
        )
        .satisfies("tools", |tools: Vec<String>| {
            tools.contains(&"users_update".to_owned()) && !tools.contains(&"users_list".to_owned())
        });

    let today = laravel::time::today();
    for (query, count) in [
        (format!("holder=user:{}", ada.id), 2),
        (format!("holder=user:{}&token={ada_token}", ada.id), 2),
        ("tool=users_update".to_owned(), 2),
        ("outcome=denied".to_owned(), 1),
        (format!("from={today}"), 2),
        (format!("to={}", today.yesterday()?), 1),
        ("outcome=bogus&tool=".to_owned(), 3),
    ] {
        app.get(format!("{log}?{query}"))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .has_count("actions", count);
    }
    app.get(format!("{log}?holder=user:{}", ada.id))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("tokens", json!([{ "id": ada_token, "name": "Laptop" }]));
    app.get(format!("{log}?holder=user:{}", root.id))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("actions", 0)
        .equals("tokens", json!([]));

    // The super admin sees theirs, and a gone account's entries stay readable without a link.
    root.give_permission(&MANAGE_MCP).await?;
    app.get(&log)
        .acting_as(&root)
        .await
        .assert_inertia()
        .has_count("actions", 4);
    bob.delete().await?;
    app.get(&log)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("actions.0.holder", "Bob")
        .equals("actions.0.holder_href", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_log_splits_its_days_at_midnight_utc(app: Application) -> laravel::Result<()> {
    app.travel_to(date(2026, 12, 5).at(0, 5, 0, 0).in_tz("UTC")?);
    let olga = overseer("en").await?;
    let (ada, token) = holder("Ada").await?;
    logged(&ada, token, "users_update", Outcome::Done, 3).await?;
    logged(&ada, token, "roles_create", Outcome::Done, 10).await?;
    let log = route!(actions::index)?;

    for (query, tool) in [("from=2026-12-05", "users_update"), ("to=2026-12-04", "roles_create")] {
        app.get(format!("{log}?{query}"))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .has_count("actions", 1)
            .equals("actions.0.tool", tool);
    }

    Ok(())
}

// A page of actions by many holders, each through tokens of their own, reads what a page by one does.
#[laravel::test]
async fn a_page_by_many_holders_reads_what_one_by_one_holder_does(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let (ada, token) = holder("Ada").await?;
    for minutes in 0..50 {
        logged(&ada, token, "users_update", Outcome::Done, 100 + minutes).await?;
    }
    let log = route!(actions::index)?;
    // The first visit stores the default of each switch, which the counted visits then only read.
    app.get(&log).acting_as(&olga).await.assert_ok();
    let queries = count_queries();
    app.get(&log).acting_as(&olga).await.assert_ok();
    let one_holder = queries.swap(0, Ordering::SeqCst);

    for name in ["Bea", "Carl", "Dora", "Emil", "Fritz"] {
        let (person, first) = holder(name).await?;
        let second = another_token(&person).await?;
        for minutes in 0..10 {
            let token = if minutes % 2 == 0 { first } else { second };
            logged(&person, token, "roles_update", Outcome::Done, minutes).await?;
        }
    }
    queries.store(0, Ordering::SeqCst);
    app.get(&log)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("actions", 50)
        .equals("actions.0.tool", "roles_update");

    assert_eq!(queries.swap(0, Ordering::SeqCst), one_holder);

    Ok(())
}

#[laravel::test]
async fn the_log_comes_in_pages_of_fifty_reading_the_same_for_each(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let (ada, token) = holder("Ada").await?;
    for minutes in 0..51 {
        logged(&ada, token, "users_update", Outcome::Done, minutes).await?;
    }
    let log = route!(actions::index)?;
    // The first visit stores the default of each switch, which the counted visits then only read.
    app.get(&log).acting_as(&olga).await.assert_ok();

    let queries = count_queries();
    app.get(&log)
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("actions", 50)
        .equals("pages.last", 2)
        .equals("pages.total", 51);
    let first = queries.swap(0, Ordering::SeqCst);
    app.get(format!("{log}?page=2"))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .has_count("actions", 1);
    let second = queries.load(Ordering::SeqCst);

    assert_eq!(first, second);
    assert!(first <= 7, "{first} queries");

    // The pages keep the filters and the sorting, oldest first when asked.
    app.get(format!("{log}?outcome=done&sort=created&direction=asc"))
        .acting_as(&olga)
        .await
        .assert_inertia()
        .equals("query.direction", "asc")
        .satisfies("actions", |actions: Vec<Value>| {
            actions[0]["created_at"].as_str() < actions[1]["created_at"].as_str()
        })
        .satisfies("pages.next", |next: String| {
            next.contains("outcome=done") && next.contains("direction=asc") && next.contains("page=2")
        });
    app.get(format!("{log}?page=3"))
        .acting_as(&olga)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn everyone_sees_their_own_last_actions_on_their_profile(app: Application) -> laravel::Result<()> {
    let (ada, token) = holder("Ada").await?;
    let (bob, bobs) = holder("Bob").await?;
    for minutes in 0..52 {
        logged(&ada, token, "profile_update", Outcome::Done, minutes).await?;
    }
    logged(&bob, bobs, "profile_update", Outcome::Done, 0).await?;
    // A service account whose id is Ada's: its entries are no more hers than Bob's.
    let robot = ServiceAccount::factory().create().await?;
    update!(ServiceAccount::query().filter(ServiceAccount::id.eq(robot.id)) { id: ada.id }).await?;
    create!(McpAction {
        holder_type: SERVICE_ACCOUNT.to_owned(),
        holder_id: ada.id,
        holder_name: robot.name,
        token_id: None,
        token_name: "Import".to_owned(),
        tool: "users_update".to_owned(),
        arguments: Json(json!({})),
        outcome: Outcome::Done,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    app.get(route!(profile::edit)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("mcp.actions", 50)
        .satisfies("mcp.actions", |actions: Vec<Value>| {
            actions
                .iter()
                .all(|action| action["holder"] == "Ada" && action["tool"] == "profile_update")
        });

    Ok(())
}

#[laravel::test]
async fn the_user_page_links_to_their_log_for_whoever_manages_mcp(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let (bob, _) = holder("Bob").await?;
    let page = route!(users::edit, &bob)?;

    app.get(&page)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("mcp_tokens.log", json!(null));
    admin.give_permission(&MANAGE_MCP).await?;
    let log = app
        .get(&page)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .prop("mcp_tokens.log")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    assert!(
        log.ends_with(&format!("/administration/mcp/actions?holder=user%3A{}", bob.id)),
        "{log}"
    );
    // ...which the log reads as the holder it names, offering their tokens to narrow it further:
    app.get(&log)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("tokens", 1);

    Ok(())
}

#[laravel::test]
async fn the_mcp_log_names_whom_an_agent_acted_for(app: Application) -> laravel::Result<()> {
    let olga = overseer("en").await?;
    let token = mcp_token(&olga, &[Area::Mcp], false).await?;
    for (session, tool) in [(Some("chat-7"), "users_update"), (None, "users_create")] {
        create!(McpAction {
            holder_type: USER.to_owned(),
            holder_id: olga.id,
            holder_name: olga.name.clone(),
            agent_principal: Some("job:42".to_owned()),
            agent_session: session.map(ToOwned::to_owned),
            tool: tool.to_owned(),
            arguments: Json(json!({})),
            outcome: Outcome::Done,
            created_at: laravel::now().timestamp(),
        })
        .await?;

        let log = mcp_call(&app, &token, "mcp_actions_list", json!({ "tool": tool })).await;
        let action = &log["structuredContent"]["actions"][0];
        assert_eq!(action["source"], "agent", "{log}");
        assert_eq!(action["agent"], json!({ "principal": "job:42", "session": session }));
        assert_eq!(action.get("token"), None);
    }

    Ok(())
}

#[laravel::test]
async fn the_mcp_tools_read_as_the_pages_and_only_with_the_right(app: Application) -> laravel::Result<()> {
    let olga = overseer("de").await?;
    let everyday = mcp_token(&olga, &[Area::Profile], false).await?;
    let token = mcp_token(&olga, &[Area::Profile, Area::Mcp], true).await?;
    let (ada, ada_token) = holder("Ada").await?;
    logged(&ada, ada_token, "users_update", Outcome::Done, 1).await?;
    let root = create!(User::factory().super_admin() { name: "Root" }).await?;
    app::testing::with_second_factor(&root).await?;
    root.give_permission(&USE_MCP).await?;
    let roots = another_token(&root).await?;
    logged(&root, roots, "theme_set", Outcome::Done, 0).await?;

    assert!(
        !mcp_tools(&app, &everyday)
            .await
            .iter()
            .any(|tool| tool.starts_with("mcp_"))
    );
    assert_eq!(
        mcp_tools(&app, &token)
            .await
            .into_iter()
            .filter(|tool| tool.starts_with("mcp_"))
            .collect::<Vec<_>>(),
        ["mcp_tokens_list", "mcp_actions_list"]
    );

    laravel::db::query!(
        "INSERT INTO mcp_token_clients (token_id, name, created_at, updated_at)
            VALUES ({ada_token}, 'claude-code 2.1.0', now(), now())"
    )
    .update()
    .await?;
    let listed = mcp_call(
        &app,
        &token,
        "mcp_tokens_list",
        json!({ "holder": format!("user:{}", ada.id) }),
    )
    .await;
    assert_eq!(
        listed["structuredContent"]["tokens"][0]["holder"],
        json!({ "kind": "user", "id": ada.id, "name": "Ada" })
    );
    assert_eq!(
        listed["structuredContent"]["tokens"][0]["last_client"],
        "claude-code 2.1.0"
    );
    let all = mcp_call(&app, &token, "mcp_tokens_list", json!({})).await;
    // Olga's own two and Ada's, but not the super admin's.
    assert_eq!(all["structuredContent"]["tokens"].as_array().map(Vec::len), Some(3));

    let log = mcp_call(&app, &token, "mcp_actions_list", json!({ "tool": "users_update" })).await;
    assert_eq!(
        log["structuredContent"]["actions"],
        json!([{
            "id": log["structuredContent"]["actions"][0]["id"],
            "created_at": log["structuredContent"]["actions"][0]["created_at"],
            "holder": { "kind": "user", "id": ada.id, "name": "Ada" },
            "source": "mcp",
            "token": { "id": ada_token, "name": "Laptop" },
            "tool": "users_update",
            "arguments": { "name": "New" },
            "outcome": "done",
        }])
    );
    let everyone = mcp_call(&app, &token, "mcp_actions_list", json!({})).await;
    assert_eq!(
        everyone["structuredContent"]["actions"].as_array().map(Vec::len),
        Some(1)
    );
    // Days up to the last a timestamp holds answer like any other.
    for (days, found) in [
        (json!({ "from": "9999-12-31" }), 0),
        (json!({ "to": "9999-12-30" }), 1),
        (json!({ "to": "9999-12-31" }), 1),
    ] {
        let log = mcp_call(&app, &token, "mcp_actions_list", days.clone()).await;
        assert_eq!(
            log["structuredContent"]["actions"].as_array().map(Vec::len),
            Some(found),
            "{days}"
        );
    }

    let wrong = mcp_call(
        &app,
        &token,
        "mcp_actions_list",
        json!({ "page": 0, "from": "gestern" }),
    )
    .await;
    assert_eq!(wrong["isError"], json!(true));

    // Without the right, neither tool even reads its input.
    olga.revoke_permission(&MANAGE_MCP).await?;
    for tool in ["mcp_tokens_list", "mcp_actions_list"] {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": { "page": 0 } }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }

    Ok(())
}

#[laravel::test]
async fn the_overview_speaks_german_and_english(app: Application) -> laravel::Result<()> {
    let olga = User::factory().create().await?;
    olga.give_permission(&MANAGE_MCP).await?;

    for language in ["de", "en"] {
        app.get(route!(tokens::index)?)
            .acting_as(&olga)
            .header("accept-language", language)
            .await
            .assert_inertia()
            .equals("locale", language);
    }

    Ok(())
}
