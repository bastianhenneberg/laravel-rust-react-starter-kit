//! Accounts deleted while something else is under way. A token someone makes for themselves holds the account's row
//! first, as the deletion does: what comes second waits, and no token outlives the account it was made for, nor its
//! being switched off. A deletion the database ends for a deadlock runs again.

#![cfg(feature = "mcp")]

mod common;
mod races;

use app::http::handlers::profile::{self, mcp_tokens};
use app::http::handlers::{service_accounts, users};
use app::mcp::Area;
use app::models::{ServiceAccount, User};
use app::permissions::{MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use app::testing::{mcp_call, mcp_token};
use laravel::db::{self, AssertSqlSafe};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{HOLDER_CHANGED, USER};
use laravel_rust_permissions::HasPermissions;
use races::{Race, database_server, hold_until, on_fresh_database};

const PASSWORD: &str = "mein-langes-passwort";

// The deletion holds Uwe's account and waits to take the token he had: the token he asks for meanwhile waits for the
// account and is refused, as for an account that changed.
//
// Before the tokens, the deletion writes the account's sign-in records, whose foreign key shares the account's row
// until it ends: the token would wait for that as well. They lose that key here, so the deletion's own lock is what
// the token waits for.
#[laravel::test(app = database_server)]
async fn a_token_made_while_the_own_account_goes_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("account_deletion_races_token", async |own| {
        db::default_connection()?
            .query(AssertSqlSafe(
                "ALTER TABLE authentication_events DROP CONSTRAINT authentication_events_user_id_foreign; \
                 ALTER TABLE authentication_accounts DROP CONSTRAINT authentication_accounts_user_id_foreign",
            ))
            .unprepared()
            .await?;
        let uwe = create!(
            User::factory()
                .with_permissions([USE_MCP, MANAGE_USERS])
                .with_second_factor() { name: "Uwe", email: "uwe@example.com", password: PASSWORD }
        )
        .await?;
        mcp_token(&uwe, &[Area::Users], true).await?;
        let deleting_browser = common::with_sudo(own, &uwe, PASSWORD).await;
        let making_browser = common::with_sudo(own, &uwe, PASSWORD).await;
        let race = Race::with_second_side(1);

        let entry = format!(
            "SELECT * FROM api_tokens WHERE holder_type = '{USER}' AND holder_id = {} FOR UPDATE",
            uwe.id
        );
        let held = hold_until(&entry, &race);
        let deleting = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.delete(route!(profile::destroy)?)
                    .with_cookies_from(&deleting_browser)
                    .acting_as(&uwe)
                    .form([("email", "uwe@example.com")])
                    .await,
            )
        };
        let making = async {
            race.waited_for.wait().await?;
            let request = own
                .post(route!(mcp_tokens::store)?)
                .with_cookies_from(&making_browser)
                .acting_as(&uwe)
                .form([
                    ("name", "Laptop"),
                    ("expires_in_days", "90"),
                    ("access", "read"),
                    ("areas[]", "users"),
                    ("current_password", PASSWORD),
                ]);
            Ok::<_, laravel::Error>(race.second_side(request.into_future()).await)
        };
        let (held, deleted, made) = laravel::task::join!(held, deleting, making);
        held?;

        deleted?.assert_redirect();
        made?.assert_invalid_messages(&[("name", HOLDER_CHANGED)]);
        own.assert_database_missing("users", json!({ "id": uwe.id })).await;
        own.assert_database_count("api_tokens", 0).await;

        Ok(())
    })
    .await
}

// Olga switches Uwe off, which holds his account and waits to take the token he had: the token he asks for meanwhile
// waits for the account and is refused, or it would work once he is switched on again. As above, the sign-in records
// lose their foreign key, so the account's own lock is what the token waits for.
#[laravel::test(app = database_server)]
async fn a_token_made_while_the_account_is_switched_off_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("account_deletion_races_switch", async |own| {
        db::default_connection()?
            .query(AssertSqlSafe(
                "ALTER TABLE authentication_events DROP CONSTRAINT authentication_events_user_id_foreign; \
                 ALTER TABLE authentication_accounts DROP CONSTRAINT authentication_accounts_user_id_foreign",
            ))
            .unprepared()
            .await?;
        let olga = olga().await?;
        let uwe = create!(
            User::factory()
                .with_permissions([USE_MCP]) { name: "Uwe", email: "uwe@example.com", password: PASSWORD }
        )
        .await?;
        mcp_token(&uwe, &[Area::Profile], true).await?;
        let making_browser = common::with_sudo(own, &uwe, PASSWORD).await;
        let race = Race::with_second_side(1);

        let entry = format!(
            "SELECT * FROM api_tokens WHERE holder_type = '{USER}' AND holder_id = {} FOR UPDATE",
            uwe.id
        );
        let held = hold_until(&entry, &race);
        let switching = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.put(route!(users::update, &uwe)?)
                    .acting_as(&olga)
                    .json(json!({ "is_active": false }))
                    .await,
            )
        };
        let making = async {
            race.waited_for.wait().await?;
            let request = own
                .post(route!(mcp_tokens::store)?)
                .with_cookies_from(&making_browser)
                .acting_as(&uwe)
                .form([
                    ("name", "Laptop"),
                    ("expires_in_days", "90"),
                    ("access", "read"),
                    ("areas[]", "profile"),
                    ("current_password", PASSWORD),
                ]);
            Ok::<_, laravel::Error>(race.second_side(request.into_future()).await)
        };
        let (held, switched, made) = laravel::task::join!(held, switching, making);
        held?;

        switched?.assert_redirect();
        made?.assert_invalid_messages(&[("name", HOLDER_CHANGED)]);
        own.assert_database_has("users", json!({ "id": uwe.id, "is_active": false }))
            .await;
        own.assert_database_count("api_tokens", 0).await;

        Ok(())
    })
    .await
}

// Uwe deletes himself, Olga deletes Ute, and the console Udo, each while another transaction holds a permission of
// theirs and then wants their account.
#[laravel::test(app = database_server)]
async fn a_persons_deletion_that_meets_a_deadlock_runs_again(_server: Application) -> laravel::Result<()> {
    on_fresh_database("account_deletion_races_people", async |own| {
        let olga = olga().await?;
        let [uwe, ute, udo] = [
            create!(User::factory().with_permissions([USE_MCP]) { email: "uwe@example.com", password: PASSWORD })
                .await?,
            create!(User::factory().with_permissions([USE_MCP]) { email: "ute@example.com" }).await?,
            create!(User::factory().with_permissions([USE_MCP]) { email: "udo@example.com" }).await?,
        ];

        let uwes_browser = common::with_sudo(own, &uwe, PASSWORD).await;
        let deleting = own
            .delete(route!(profile::destroy)?)
            .with_cookies_from(&uwes_browser)
            .acting_as(&uwe)
            .form([("email", "uwe@example.com")]);
        in_a_deadlock("user", uwe.id, 1, deleting.into_future())
            .await?
            .assert_redirect();

        let olgas_browser = common::with_sudo(own, &olga, PASSWORD).await;
        let deleting = own
            .delete(route!(users::destroy, &ute)?)
            .with_cookies_from(&olgas_browser)
            .acting_as(&olga);
        in_a_deadlock("user", ute.id, 2, deleting.into_future())
            .await?
            .assert_redirect();

        let deleting = own
            .command_args(["users:delete", "udo@example.com"])
            .expects_confirmation("Delete the account udo@example.com with its tokens and sign-ins?", true);
        in_a_deadlock("user", udo.id, 3, deleting.into_future())
            .await?
            .assert_successful();

        for deleted in [uwe, ute, udo] {
            own.assert_database_missing("users", json!({ "id": deleted.id })).await;
        }

        Ok(())
    })
    .await
}

// The same for service accounts, deleted by Olga in the browser and by her MCP tool.
#[laravel::test(app = database_server)]
async fn a_service_accounts_deletion_that_meets_a_deadlock_runs_again(_server: Application) -> laravel::Result<()> {
    on_fresh_database("account_deletion_races_robots", async |own| {
        let olga = olga().await?;
        let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
        let agent = create!(ServiceAccount::factory() { name: "Agent" }).await?;
        for account in [&robot, &agent] {
            account.give_permission(&USE_MCP).await?;
        }

        let deleting = own.delete(route!(service_accounts::destroy, &robot)?).acting_as(&olga);
        in_a_deadlock("service_account", robot.id, 1, deleting.into_future())
            .await?
            .assert_redirect();

        let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
        let arguments = json!({ "service_account": agent.id });
        let deleting = mcp_call(own, &token, "service_accounts_delete", arguments);
        let answer = in_a_deadlock("service_account", agent.id, 2, deleting).await?;
        assert_eq!(answer["isError"], json!(false), "{answer}");

        own.assert_database_count("service_accounts", 0).await;

        Ok(())
    })
    .await
}

async fn olga() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([MANAGE_USERS, MANAGE_SERVICE_ACCOUNTS, USE_MCP])
            .with_second_factor() { name: "Olga", password: PASSWORD }
    )
    .await
}

/// Runs `deleting`, the deletion of the `holder` with `id`, into a deadlock, the database's `nth`, and answers with
/// what it answers.
///
/// Another transaction holds the account's permissions, which go last, with its row, and once the deletion waits for
/// them it wants the row the deletion holds. PostgreSQL ends the one that notices first, here always the deletion, as
/// the other one looks only after a minute.
async fn in_a_deadlock<T>(holder: &str, id: i64, nth: i64, deleting: impl Future<Output = T>) -> laravel::Result<T> {
    let race = Race::with_second_side(0);
    let permissions = format!(
        "SET LOCAL deadlock_timeout = '1min'; \
         SELECT * FROM {holder}_permissions WHERE {holder}_id = {id} FOR UPDATE"
    );
    let row = format!("SELECT id FROM {holder}s WHERE id = {id} FOR UPDATE");

    let other = db::transaction(async |_| {
        let connection = db::default_connection()?;
        connection.query(AssertSqlSafe(&permissions)).unprepared().await?;
        race.holding.set();
        for _ in 0..250 {
            if app::testing::statements_waiting_for_a_lock().await? > 0 {
                break;
            }
            laravel::task::sleep(20.milliseconds()).await;
        }
        connection.query(AssertSqlSafe(&row)).unprepared().await?;

        Ok(())
    });
    let deleted = async {
        race.holding.wait().await?;
        Ok::<_, laravel::Error>(deleting.await)
    };
    let (other, deleted) = laravel::task::join!(other, deleted);
    other?;
    assert_deadlocks(nth).await?;

    deleted
}

/// Waits until this database has counted `expected` deadlocks: a connection reports what it met within a second or two.
async fn assert_deadlocks(expected: i64) -> laravel::Result<()> {
    let mut counted = 0;
    for _ in 0..100 {
        counted = db::query!("SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()")
            .scalar::<i64>()
            .await?
            .unwrap_or_default();
        if counted >= expected {
            break;
        }
        laravel::task::sleep(50.milliseconds()).await;
    }
    assert_eq!(counted, expected, "deadlocks in this database");

    Ok(())
}
