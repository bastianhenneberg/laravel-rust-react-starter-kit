//! Two MCP changes of the sign-in settings at the same moment: each changes the settings as they are stored once held,
//! so a change of one setting keeps what the other did to another.

#![cfg(feature = "mcp")]

use app::mcp::Area;
use app::models::User;
use app::permissions::USE_MCP;
use app::testing::{mcp_call, mcp_token};
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_authentication::{Methods, TwoFactor};

/// The test application without a copy of the database, whose connection makes and drops the race's own.
fn database_server() -> Application {
    app::testing::settings().create()
}

/// Holds the stored settings until `count` statements on this database wait for a lock, checking every 20 milliseconds,
/// and fails when they don't within five seconds.
async fn hold_settings_until_waited_for(count: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::table("features")
            .filter(col("name").eq("authentication_methods"))
            .select(["name"])
            .lock_for_update()
            .get::<(String,)>()
            .await?;
        for _ in 0..250 {
            if app::testing::statements_waiting_for_a_lock().await? == count {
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
    let own = app::testing::on_own_database(&name).await?;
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
    app::testing::drop_database(&name).await?;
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
