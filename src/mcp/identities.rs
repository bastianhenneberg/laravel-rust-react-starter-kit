//! The user's own accounts at providers such as Google: listed and unlinked, never linked.

use laravel::lang;
use laravel::validation::Validate;
use laravel_rust_authentication::identities;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Actor, Area, object};

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "identities_list"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Your accounts at providers such as Google that are linked here: when linked, when last used and whether \
             they sign you in now. Linking one happens only in the browser."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(json!({ "identities": identities::of(actor.user()?).await? })) })
    }
}

/// Which linked account to unlink, by the `id` [`List`] gives.
#[derive(Deserialize, Validate)]
struct Chosen {
    #[validate(required)]
    identity: Option<i64>,
}

pub struct Unlink;

impl Tool<Actor> for Unlink {
    fn name(&self) -> &'static str {
        "identities_unlink"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Unlinks one of your accounts at a provider (`identity`, the `id` from `identities_list`), so it no longer \
             signs you in here. It signs you out of every browser, ends every token and agent of yours, this one \
             included, and you get an email. The last way to sign in stays."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "identity": { "type": "integer" } },
            "required": ["identity"],
        }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let chosen: Chosen = arguments(input).await?;
            identities::unlink_by_token(request, Area::Profile, user, chosen.identity.unwrap_or_default()).await?;

            Ok(json!({ "message": lang::get!(
                "Account unlinked. You are signed out of every browser, and every token and agent of yours has ended, \
                 this one included."
            ) }))
        })
    }
}
