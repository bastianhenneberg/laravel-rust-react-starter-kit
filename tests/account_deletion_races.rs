//! A token someone makes for themselves while their account is being deleted. Both hold the account's row first: what
//! comes second waits, and no token outlives the account it was made for.

#![cfg(feature = "mcp")]

mod common;
mod races;

use app::http::handlers::profile::{self, mcp_tokens};
use app::mcp::Area;
use app::models::User;
use app::permissions::{MANAGE_USERS, USE_MCP};
use app::testing::mcp_token;
use laravel::db::{self, AssertSqlSafe};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::USER;
use races::{Race, database_server, hold_until, on_fresh_database};

const PASSWORD: &str = "mein-langes-passwort";

// The deletion holds Uwe's account and waits to take the token he had: the token he asks for meanwhile waits for the
// account and is refused, as for one that doesn't exist.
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
        made?.assert_not_found();
        own.assert_database_missing("users", json!({ "id": uwe.id })).await;
        own.assert_database_count("api_tokens", 0).await;

        Ok(())
    })
    .await
}
