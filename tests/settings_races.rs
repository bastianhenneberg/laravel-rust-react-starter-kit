//! Two MCP changes of the sign-in settings at the same moment: each changes the settings as they are stored once held,
//! so a change of one setting keeps what the other did to another.

#![cfg(feature = "mcp")]

use app::mcp::Area;
use app::models::User;
use app::permissions::USE_MCP;
use app::testing::{mcp_call, mcp_token};
use laravel::db::{self, AssertSqlSafe, col};
use laravel::testing::prelude::*;
use laravel_rust_authentication::{Methods, TwoFactor};

/// The test application without a copy of the database, whose connection makes and drops [`on_own_database`]'s.
fn database_server() -> Application {
    app::testing::settings().create()
}

/// The test application on a database of its own, made and migrated now: requests at the same moment run on
/// connections of their own there, where a test's database lets them take turns on its one connection.
async fn on_own_database(name: &str) -> laravel::Result<Application> {
    drop_database(name).await?;
    db::default_connection()?
        .outside_transaction()
        .query(AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .unprepared()
        .await?;
    let base = std::env::var("DATABASE_URL").unwrap_or_default();
    let server = base.rsplit_once('/').map_or(base.as_str(), |(server, _)| server);
    let url = format!("{server}/{name}");
    let app = app::testing::settings()
        .with_envs([("DATABASE_URL", url.as_str())])
        .create();
    app.command("migrate").await.assert_successful();

    Ok(app)
}

/// Drops the database, also while connections to it are still open.
async fn drop_database(name: &str) -> laravel::Result<()> {
    db::default_connection()?
        .outside_transaction()
        .query(AssertSqlSafe(format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")))
        .unprepared()
        .await?;

    Ok(())
}

/// Holds the stored settings until `count` statements on this database wait for a lock, checking every 20 milliseconds,
/// and fails when they don't within five seconds. Each check clears the activity snapshot, which a transaction would
/// otherwise keep from its first look.
async fn hold_settings_until_waited_for(count: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::table("features")
            .filter(col("name").eq("authentication_methods"))
            .select(["name"])
            .lock_for_update()
            .get::<(String,)>()
            .await?;
        for _ in 0..250 {
            db::query!("SELECT pg_stat_clear_snapshot()").statement().await?;
            let waiting = db::query!(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'"
            )
            .scalar::<i64>()
            .await?;
            if waiting == Some(count) {
                return Ok(());
            }
            laravel::task::sleep(20.milliseconds()).await;
        }

        Err(laravel::Error::msg(format!(
            "{count} statements didn't come to wait for the settings within five seconds"
        )))
    })
    .await
}

// Both read the settings before either saves; one closes resetting by mail, the other requires a second factor.
#[laravel::test(app = database_server)]
async fn two_tokens_that_change_different_settings_both_stay(_server: Application) -> laravel::Result<()> {
    let name = format!("settings_races_{}", std::process::id());
    let own = on_own_database(&name).await?;
    let (token, before) = own
        .scope(async || {
            let sam = User::factory()
                .super_admin()
                .with_permissions([USE_MCP])
                .with_second_factor()
                .create()
                .await?;
            let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
            Ok::<_, laravel::Error>((token, Methods::current().await?))
        })
        .await?;
    assert!(before.password_reset());
    assert_eq!(before.two_factor(), TwoFactor::Optional);

    let held = own.scope(async || hold_settings_until_waited_for(2).await);
    let closing = mcp_call(
        &own,
        &token,
        "authentication_update",
        json!({ "password_reset": false }),
    );
    let requiring = mcp_call(
        &own,
        &token,
        "authentication_update",
        json!({ "two_factor": "required" }),
    );
    let (held, closed, required) = laravel::task::join!(held, closing, requiring);
    let stored = own.scope(Methods::current).await;
    drop_database(&name).await?;
    held?;

    assert_eq!(closed["isError"], json!(false), "{closed}");
    assert_eq!(required["isError"], json!(false), "{required}");
    let stored = stored?;
    assert!(!stored.password_reset());
    assert_eq!(stored.two_factor(), TwoFactor::Required);
    // Each answers with what it stored, the other's change included where it came first.
    for answer in [&closed, &required] {
        let settings = &answer["structuredContent"]["settings"];
        assert!(
            settings["password_reset"] == json!(false) || settings["two_factor"] == json!("required"),
            "{answer}"
        );
    }
    assert!(
        closed["structuredContent"]["settings"]["two_factor"] == json!("required")
            || required["structuredContent"]["settings"]["password_reset"] == json!(false),
        "the later answer misses the earlier change: {closed} {required}"
    );

    Ok(())
}
