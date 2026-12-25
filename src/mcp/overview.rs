//! Everyone's tokens and the log of what they did, as the administration's MCP pages show them. Revoking stays in
//! the browser, so a token can't end other tokens.

use laravel::lang;
use laravel::time::civil::Date;
use laravel::validation::Validate;
use laravel_rust_mcp_access::oversight::actions::{self, ActionFilter};
use laravel_rust_mcp_access::oversight::tokens::{self, TokenFilter, TokenStatus};
use laravel_rust_mcp_access::{
    Called, Effect, Holder, McpRequest, Origin, Outcome, Tool, arguments, is_connected, last_clients_of,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Actor, Area, acting, areas_of, is_read_only, object};
use crate::actions::mcp;
use crate::support::printable::Printable;

#[derive(Deserialize, Validate)]
struct ChosenTokens {
    #[validate(max_length(64))]
    holder: Option<String>,
    status: Option<TokenStatus>,
    #[validate(min_value(1))]
    page: Option<u64>,
}

pub struct TokensList;

impl Tool<Actor> for TokensList {
    fn name(&self) -> &'static str {
        "mcp_tokens_list"
    }

    fn area(&self) -> Area {
        Area::Mcp
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "The tokens of every account you may see, 25 a page: holder, areas, last use, client and whether \
             connected (used within the last 10 minutes). Filter by account (holder) and status. Revoking works only \
             in the browser."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "holder": { "type": "string", "description": "user:ID or service_account:ID" },
                "status": { "type": "string", "enum": TokenStatus::ALL },
                "page": { "type": "integer", "minimum": 1 },
            },
        }))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let chosen: ChosenTokens = arguments(input).await?;
            let filter = TokenFilter {
                holder: chosen.holder,
                status: chosen.status,
                page: chosen.page,
                ..TokenFilter::default()
            };
            let found = tokens::list(mcp::visible_to(me), &filter).await?;
            let owners = mcp::actors_of(
                found
                    .items()
                    .iter()
                    .map(|token| Holder::new(&token.holder_type, token.holder_id)),
            )
            .await?;
            let clients = last_clients_of(found.items()).await?;
            let tokens: Vec<Value> = found
                .items()
                .iter()
                .map(|token| {
                    json!({
                        "id": token.id,
                        "holder": {
                            "kind": token.holder_type,
                            "id": token.holder_id,
                            "name": owners.get(&Holder::new(&token.holder_type, token.holder_id)).map(Actor::name),
                        },
                        "name": token.name,
                        "areas": areas_of(token),
                        "read_only": is_read_only(token),
                        "last_used_at": token.last_used_at,
                        "last_client": clients.get(&token.id),
                        "connected": is_connected(token),
                        "expires_at": token.expires_at,
                        "expired": token.is_expired(),
                    })
                })
                .collect();

            Ok(json!({ "tokens": tokens, "page": found.current_page(), "last_page": found.last_page() }))
        })
    }
}

#[derive(Deserialize, Validate)]
struct ChosenActions {
    #[validate(max_length(64))]
    holder: Option<String>,
    token: Option<i64>,
    #[validate(max_length(255), Printable)]
    tool: Option<String>,
    outcome: Option<Outcome>,
    from: Option<Date>,
    to: Option<Date>,
    #[validate(min_value(1))]
    page: Option<u64>,
}

pub struct ActionsList;

impl Tool<Actor> for ActionsList {
    fn name(&self) -> &'static str {
        "mcp_actions_list"
    }

    fn area(&self) -> Area {
        Area::Mcp
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "The log of every account you may see, 50 a page, newest first: what tokens and agents changed, refused \
             attempts included. Filter by account (holder), token, tool, outcome and period (from/to, dates in UTC)."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        let date = json!({ "type": "string", "format": "date" });

        object(json!({
            "type": "object",
            "properties": {
                "holder": { "type": "string", "description": "user:ID or service_account:ID" },
                "token": { "type": "integer", "description": "token id" },
                "tool": { "type": "string" },
                "outcome": { "type": "string", "enum": Outcome::ALL },
                "from": date,
                "to": date,
                "page": { "type": "integer", "minimum": 1 },
            },
        }))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let chosen: ChosenActions = arguments(input).await?;
            let filter = ActionFilter {
                holder: chosen.holder,
                token: chosen.token,
                tool: chosen.tool,
                outcome: chosen.outcome,
                from: chosen.from,
                to: chosen.to,
                page: chosen.page,
                ..ActionFilter::default()
            };
            let found = actions::list(mcp::visible_to(me), &filter).await?;
            let hidden = mcp::hidden_among(me, found.items()).await?;
            let actions: Vec<Value> = found
                .items()
                .iter()
                .map(|action| {
                    let mut entry = json!({
                        "id": action.id,
                        "created_at": action.created_at,
                        "holder": { "kind": action.holder_type, "id": action.holder_id, "name": action.holder_name },
                        "tool": action.tool,
                        "arguments": action.arguments.0,
                        "outcome": action.outcome,
                    });
                    match action.origin() {
                        Origin::Token { id, name } => {
                            entry["source"] = "mcp".into();
                            entry["token"] = json!({ "id": id, "name": name });
                        }
                        Origin::Browser { by, name } => {
                            entry["source"] = "web".into();
                            entry["by"] = mcp::made_by(&by, &name, &hidden).into();
                        }
                        Origin::Agent { principal, session } => {
                            entry["source"] = "agent".into();
                            entry["agent"] = json!({ "principal": principal, "session": session });
                        }
                        // Unrecorded, or an origin a later version of the package adds.
                        _ => entry["source"] = "web".into(),
                    }
                    entry
                })
                .collect();

            Ok(json!({ "actions": actions, "page": found.current_page(), "last_page": found.last_page() }))
        })
    }
}
