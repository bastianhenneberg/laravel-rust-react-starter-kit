//! Tokens for MCP made while an account's credentials change, on connections of their own: whichever comes first, no
//! token from before the change works after it.

#![cfg(feature = "mcp")]

mod common;
mod races;

use app::mcp::Area;
use app::models::User;
use app::permissions::USE_MCP;
use app::testing::{flashed, mcp, mcp_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use races::{Race, database_server, hold_until, on_fresh_database};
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
