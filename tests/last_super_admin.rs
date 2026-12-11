mod common;

use std::sync::{Arc, Mutex, PoisonError};

use app::http::handlers::users;
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::User;
#[cfg(feature = "mcp")]
use app::permissions::MANAGE_USERS;
use app::testing::{app_transaction, fresh};
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token};
use laravel::db;
use laravel::task;
use laravel::testing::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
#[cfg(feature = "mcp")]
use serde_json::Value;

async fn super_admin() -> laravel::Result<User> {
    let super_admin = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&super_admin).await?;

    Ok(super_admin)
}

#[cfg(feature = "mcp")]
fn switching_off(user: &User) -> Value {
    json!({ "user": user.id, "name": user.name, "is_active": false })
}

async fn active_super_admins() -> laravel::Result<u64> {
    User::query()
        .filter(User::is_super_admin.eq(true))
        .filter(User::is_active.eq(true))
        .count()
        .await
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn without_a_token_or_the_super_admin_area_nobody_reaches_a_super_admin(app: Application) -> laravel::Result<()> {
    let ada = super_admin().await?;
    let account = ServiceAccount::factory().acting_as_super_admin().create().await?;
    account.give_permission(&MANAGE_USERS).await?;
    let users_only = mcp_token(&account, &[Area::Users], false).await?;

    mcp(
        &app,
        "no-token",
        "tools/call",
        json!({ "name": "users_update", "arguments": switching_off(&ada) }),
    )
    .await
    .assert_unauthorized();

    let refused = mcp_call(&app, &users_only, "users_update", switching_off(&ada)).await;
    assert_eq!(refused["isError"], json!(true), "{refused}");

    assert!(fresh(&ada).await?.is_active);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn the_console_keeps_the_last_super_admin(app: Application) -> laravel::Result<()> {
    let ada = super_admin().await?;
    User::factory().super_admin().inactive().create().await?;

    app.command_args(["super-admin", &ada.email, "--revoke"])
        .await
        .assert_failed()
        .assert_error_output_contains("Das ist der letzte aktive Super-Admin. Ernenne zuerst einen weiteren.");
    assert!(fresh(&ada).await?.is_super_admin);

    let bob = super_admin().await?;
    app.command_args(["super-admin", &ada.email, "--revoke"])
        .await
        .assert_successful();
    assert!(!fresh(&ada).await?.is_super_admin);
    assert!(fresh(&bob).await?.is_super_admin);

    Ok(())
}

#[laravel::test]
async fn a_super_admin_switches_off_another_through_the_form(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let ada = super_admin().await?;

    app.put(route!(users::update, &ada)?)
        .acting_as(&operator)
        .form([
            ("name", ada.name.as_str()),
            ("email", ada.email.as_str()),
            ("is_active", "0"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(!fresh(&ada).await?.is_active);
    assert!(fresh(&operator).await?.is_active);

    Ok(())
}

// The test application sends these over one connection, one after the other: they hold the outcome, and the tests
// that the active super admins are locked before writing hold the order of two saves at once...
#[laravel::test]
async fn two_super_admins_switching_each_other_off_one_after_the_other_leave_one(
    app: Application,
) -> laravel::Result<()> {
    let ada = super_admin().await?;
    let bob = super_admin().await?;

    task::map([(&ada, &bob), (&bob, &ada)], 2, async |(me, other)| {
        app.put(route!(users::update, other)?)
            .acting_as(me)
            .json(json!({ "name": other.name, "email": other.email, "is_active": false }))
            .await;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    assert_eq!(active_super_admins().await?, 1);

    Ok(())
}

#[laravel::test]
async fn two_super_admins_revoking_each_other_one_after_the_other_leave_one(app: Application) -> laravel::Result<()> {
    let ada = super_admin().await?;
    let bob = super_admin().await?;

    task::map([(&ada, &bob), (&bob, &ada)], 2, async |(me, other)| {
        app.delete(route!(users::super_admin::destroy, other)?)
            .with_cookies_from(&common::with_sudo(&app, me, "password").await)
            .acting_as(me)
            .json(json!({}))
            .await;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    assert_eq!(active_super_admins().await?, 1);

    Ok(())
}

/// Every statement the application sends from now on, in order.
fn record_statements() -> Arc<Mutex<Vec<String>>> {
    let statements = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&statements);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.sql.clone());
    });

    statements
}

/// Takes what was recorded so far, leaving the record empty for the next request.
fn taken(statements: &Mutex<Vec<String>>) -> Vec<String> {
    std::mem::take(&mut *statements.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The active super admins were locked in id order, so that two saves at once take their locks in the same order,
/// within the transaction that then wrote to `users`: a second save taking one away waits and counts after it.
fn assert_locked_before_writing(statements: &[String]) {
    let lowered: Vec<String> = statements.iter().map(|statement| statement.to_lowercase()).collect();
    let position = |found: &dyn Fn(&str) -> bool| lowered.iter().position(|statement| found(statement));
    let transaction = app_transaction(&lowered);
    let lock = position(&|statement| {
        let order = statement.find(r#"order by "users"."id""#);
        let for_update = statement.find("for update");

        statement.starts_with(
            r#"select "users"."id" from "users" where "users"."is_super_admin" = $1 and "users"."is_active" = $2"#,
        ) && statement.ends_with("for update")
            && order
                .zip(for_update)
                .is_some_and(|(order, for_update)| order < for_update)
    });
    let write = position(&|statement| statement.starts_with(r#"update "users""#));

    match (transaction, lock, write) {
        (Some((begin, commit)), Some(lock), Some(write)) => {
            assert!(begin < lock && lock < write, "{statements:#?}");
            assert!(!lowered[begin..write].contains(&commit), "{statements:#?}");
        }
        _ => panic!("no lock before the write: {statements:#?}"),
    }
}

#[laravel::test]
async fn switching_off_locks_the_active_super_admins_before_writing(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let ada = super_admin().await?;
    let statements = record_statements();

    app.put(route!(users::update, &ada)?)
        .acting_as(&operator)
        .json(json!({ "name": ada.name, "email": ada.email, "is_active": false }))
        .await
        .assert_redirect_to(route!(users::index)?);
    assert_locked_before_writing(&taken(&statements));

    Ok(())
}

#[laravel::test]
async fn revoking_locks_the_active_super_admins_before_writing(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let ada = super_admin().await?;
    let bob = super_admin().await?;
    let statements = record_statements();

    app.delete(route!(users::super_admin::destroy, &ada)?)
        .with_cookies_from(&common::with_sudo(&app, &operator, "password").await)
        .acting_as(&operator)
        .json(json!({}))
        .await
        .assert_redirect();
    assert_locked_before_writing(&taken(&statements));

    app.command_args(["super-admin", &bob.email, "--revoke"])
        .await
        .assert_successful();
    assert_locked_before_writing(&taken(&statements));

    Ok(())
}
