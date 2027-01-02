//! What happens at the moment an account's credentials change, on connections of their own: whichever comes first, no
//! token for MCP from before the change works after it, and ending every session holds the accounts in the order
//! every other change does.

#![cfg(feature = "mcp")]

mod common;
mod races;

use app::mcp::Area;
use app::models::User;
use app::permissions::USE_MCP;
use app::testing::{flashed, mcp, mcp_token};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use races::{Race, Step, database_server, hold_until, on_fresh_database};
use serde_json::json;

const PASSWORD: &str = "mein-langes-passwort";

// The new token holds Ada's account and waits to count her tokens when the command comes: the command waits for her
// row, and the moment it writes must be one after the token was made.
#[laravel::test(app = database_server)]
async fn a_token_made_while_every_session_ends_does_not_outlive_them(_server: Application) -> laravel::Result<()> {
    on_fresh_database("credentials_changed_races", async |own| {
        let ada = create!(User::factory().with_permissions([USE_MCP]) { name: "Ada", password: PASSWORD }).await?;
        let browser = common::with_sudo(own, &ada, PASSWORD).await;
        let old = mcp_token(&ada, &[Area::Profile], false).await?;
        let race = Race::with_second_side(1);

        let held = hold_until("LOCK TABLE api_tokens IN ACCESS EXCLUSIVE MODE", &race);
        let making = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.post("/profile/mcp-tokens")
                    .with_cookies_from(&browser)
                    .acting_as(&ada)
                    .json(json!({
                        "name": "Laptop", "expires_in_days": 90, "access": "read_write", "areas": ["profile"],
                        "current_password": PASSWORD,
                    }))
                    .await,
            )
        };
        let ending = async {
            race.waited_for.wait().await?;
            let every_session = async { own.command("authentication:end-sessions --all").await };
            Ok::<_, laravel::Error>(race.second_side(every_session).await)
        };
        let (held, made, ended) = laravel::task::join!(held, making, ending);
        held?;
        ended?.assert_successful();

        let made = flashed(&made?, "mcp_token").unwrap_or_default();
        let Some(new) = made["plain"].as_str() else {
            return Err(laravel::Error::msg("the token that came first was refused"));
        };
        mcp(own, new, "ping", json!({})).await.assert_unauthorized();
        mcp(own, &old, "ping", json!({})).await.assert_unauthorized();

        Ok(())
    })
    .await
}

// The new password is being saved and Ada's row held for it when the token is asked for with the old one: the request
// has confirmed the password before the change shows, and makes the token once the row is free.
#[laravel::test(app = database_server)]
async fn a_token_asked_for_with_the_old_password_does_not_outlive_the_change(
    _server: Application,
) -> laravel::Result<()> {
    on_fresh_database("credentials_changed_races_password", async |own| {
        let ada = create!(User::factory().with_permissions([USE_MCP]) { name: "Ada", password: PASSWORD }).await?;
        let browser = common::with_sudo(own, &ada, PASSWORD).await;
        let race = Race::with_second_side(0);

        // What the listeners of a new password do, held open until the token's request waits for the row.
        let changing = format!(
            "UPDATE users SET credentials_changed_at = now() WHERE id = {id}; \
             DELETE FROM api_tokens WHERE holder_type = 'user' AND holder_id = {id}",
            id = ada.id
        );
        let held = hold_until(&changing, &race);
        let asking = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.post("/profile/mcp-tokens")
                    .with_cookies_from(&browser)
                    .acting_as(&ada)
                    .json(json!({
                        "name": "Laptop", "expires_in_days": 90, "access": "read_write", "areas": ["profile"],
                        "current_password": PASSWORD,
                    }))
                    .await,
            )
        };
        let (held, asked) = laravel::task::join!(held, asking);
        held?;

        let asked = asked?;
        let shown = flashed(&asked, "mcp_token").unwrap_or_default();
        if let Some(plain) = shown["plain"].as_str() {
            mcp(own, plain, "ping", json!({})).await.assert_unauthorized();
        }
        own.assert_database_missing("api_tokens", json!({ "holder_id": ada.id }))
            .await;

        Ok(())
    })
    .await
}

// Deleting an account and switching it off hold the active super admins before the account. Ending every session holds
// them first as well, though Bob's key comes before Rita's: else each would hold what the other waits for.
#[laravel::test(app = database_server)]
async fn ending_every_session_holds_the_super_admins_before_the_others(_server: Application) -> laravel::Result<()> {
    on_fresh_database("credentials_changed_races_order", async |own| {
        let bob = create!(User::factory() { name: "Bob" }).await?;
        let rita = create!(User::factory().super_admin() { name: "Rita" }).await?;
        assert!(bob.id < rita.id);
        let race = Race::with_second_side(1);

        let bobs = format!("SELECT id FROM users WHERE id = {} FOR UPDATE", bob.id);
        let held = hold_until(&bobs, &race);
        let ending = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(own.command("authentication:end-sessions --all").await)
        };
        let asking = async {
            race.waited_for.wait().await?;
            let ritas_if_free = db::query!("SELECT id FROM users WHERE id = {rita.id} FOR UPDATE SKIP LOCKED");
            race.second_side(ritas_if_free.scalar::<i64>()).await
        };
        let (held, ended, free) = laravel::task::join!(held, ending, asking);
        held?;
        ended?.assert_successful();
        assert_eq!(free?, None, "Rita is held while Bob is waited for");

        Ok(())
    })
    .await
}

// A change of Ada's account holds it and ends her sessions after. Ending every session waits for her before it ends any:
// else each would hold what the other waits for.
#[laravel::test(app = database_server)]
async fn ending_every_session_holds_the_accounts_before_their_sessions(_server: Application) -> laravel::Result<()> {
    on_fresh_database("credentials_changed_races_sessions", async |own| {
        let ada = create!(User::factory() { name: "Ada", email: "ada@example.com", password: PASSWORD }).await?;
        own.post("/login")
            .json(json!({ "email": "ada@example.com", "password": PASSWORD }))
            .await
            .assert_no_content();
        let race = Race::with_second_side(1);

        let adas = format!("SELECT id FROM users WHERE id = {} FOR UPDATE", ada.id);
        let held = hold_until(&adas, &race);
        let ending = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(own.command("authentication:end-sessions --all").await)
        };
        let asking = async {
            race.waited_for.wait().await?;
            let adas_if_free =
                db::query!("SELECT user_id FROM sessions WHERE user_id = {ada.id} FOR UPDATE SKIP LOCKED");
            race.second_side(adas_if_free.scalar::<i64>()).await
        };
        let (held, ended, free) = laravel::task::join!(held, ending, asking);
        held?;
        ended?.assert_successful();
        assert_eq!(
            free?,
            Some(ada.id),
            "Ada's session is left alone while her account is waited for"
        );
        own.assert_database_missing("sessions", json!({ "user_id": ada.id }))
            .await;

        Ok(())
    })
    .await
}

// A sign-in is being recorded for Ada and for Rita, a super admin, when every session ends: the records name their
// accounts, which the command holds, but change none of their keys. So the command doesn't wait for them; else a
// request that recorded one and then waits for a session the command ended would wait in a circle with it.
#[laravel::test(app = database_server)]
async fn ending_every_session_does_not_wait_for_a_row_that_names_an_account(
    _server: Application,
) -> laravel::Result<()> {
    on_fresh_database("credentials_changed_races_key", async |own| {
        let ada = create!(User::factory() { name: "Ada" }).await?;
        let rita = create!(User::factory().super_admin() { name: "Rita" }).await?;
        let (holding, ended) = (Step::default(), Step::default());

        let recording = db::transaction(async |_| {
            for id in [ada.id, rita.id] {
                db::query!(
                    "INSERT INTO authentication_events (user_id, kind, created_at) VALUES ({id}, 'signed_in', now())"
                )
                .statement()
                .await?;
            }
            holding.set();
            Ok(ended.wait().await.is_ok())
        });
        let ending = async {
            holding.wait().await?;
            let ending = own.command("authentication:end-sessions --all").await;
            ended.set();
            Ok::<_, laravel::Error>(ending)
        };
        let (ended_while_recording, ending) = laravel::task::join!(recording, ending);
        ending?.assert_successful();
        assert!(ended_while_recording?, "the command waited for the records");
        own.assert_database_count("authentication_events", 2).await;

        Ok(())
    })
    .await
}
