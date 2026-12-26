//! The agents a person connected in the browser, as the page of connected agents shows them, and ending one.

use laravel::lang;
use laravel::validation::Validate;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Actor, Area, object};

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "agents_list"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "The agents you connected in the browser, such as Claude Code: what each may do, when it last got a token \
             and when you have to agree again."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let connections = laravel_rust_oauth::connections_of(actor.user()?).await?;

            Ok(json!({
                "agents": connections
                    .into_iter()
                    .map(|connection| json!({
                        "id": connection.id,
                        "name": connection.client,
                        "host": connection.host,
                        "allowed": connection
                            .scopes
                            .iter()
                            .map(|scope| match scope.label {
                                Some(label) => lang::get!(label.english()),
                                None => scope.name.clone(),
                            })
                            .collect::<Vec<_>>(),
                        "connected_at": connection.created_at,
                        "used_at": connection.used_at,
                        "ends_at": connection.expires_at,
                    }))
                    .collect::<Vec<_>>(),
            }))
        })
    }
}

/// Which agent to disconnect, by the `id` [`List`] gives.
#[derive(Deserialize, Validate)]
struct Chosen {
    #[validate(required)]
    agent: Option<i64>,
}

pub struct Disconnect;

impl Tool<Actor> for Disconnect {
    fn name(&self) -> &'static str {
        "agents_disconnect"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Disconnects a connected agent (`agent`, the `id` from `agents_list`). Its tokens stop working at once; \
             it connects again only in the browser."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "agent": { "type": "integer" } },
            "required": ["agent"],
        }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let chosen: Chosen = arguments(input).await?;
            if !laravel_rust_oauth::disconnect(user, chosen.agent.unwrap_or_default()).await? {
                return Err(laravel::abort(404));
            }

            Ok(json!({ "message": lang::get!("Agent disconnected.") }))
        })
    }
}
