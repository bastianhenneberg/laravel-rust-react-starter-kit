//! A service account's OAuth clients, in a build with OAuth: listed with the account, and deleted by a token, which
//! makes none.

use laravel::db;
use laravel::lang;
use laravel::validation::Validate;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_oauth::Client;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::found;
use crate::actions::service_accounts::{self, Change};
use crate::mcp::{Actor, Area, acting, object};
use crate::models::ServiceAccount;
use crate::support::printable::Printable;

/// The clients acting for `account`, as the account's listing shows them.
pub(super) async fn listed(account: &ServiceAccount) -> laravel::Result<Value> {
    Ok(Client::acting_for_holder(account)
        .await?
        .iter()
        .map(|client| json!({ "client_id": client.client_id, "name": client.name, "created_at": client.created_at }))
        .collect())
}

/// Which of the account's clients the tool deletes, by the `client_id` the account's listing shows.
#[derive(Deserialize, Validate)]
struct ChosenClient {
    #[validate(required, max_length(255), Printable)]
    client: Option<String>,
}

pub struct DeleteClient;

impl Tool<Actor> for DeleteClient {
    fn name(&self) -> &'static str {
        Change::ClientDeleted.name()
    }

    fn area(&self) -> Area {
        Area::ServiceAccounts
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Deletes a client of a service account, by its `client_id`. It stops getting tokens, and its token stops \
             working at once. New clients and secrets are made in the browser only."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "service_account": { "type": "integer" },
                "client": { "type": "string", "maxLength": 255 },
            },
            "required": ["service_account", "client"],
        }))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let account = found(me, &input).await?;
            Box::pin(db::transaction(async |_| {
                let account = service_accounts::hold(me, &account).await?;
                let chosen: ChosenClient = arguments(input).await?;
                let client = service_accounts::client_of(&account, &chosen.client.unwrap_or_default()).await?;
                client.remove().await
            }))
            .await?;

            Ok(json!({ "message": lang::get!("Client deleted.") }))
        })
    }
}
