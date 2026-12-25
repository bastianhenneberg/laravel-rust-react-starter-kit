//! The user's own passkeys, with the `passkeys` feature: listed and renamed, never added or removed.

use laravel::lang;
use laravel::validation::invalid;
use laravel_rust_authentication::passkeys::{self, INVALID_NAME, PasskeyName};
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use serde_json::{Map, Value, json};

use super::{Actor, Area, object};
use crate::models::User;

/// The security status, with how many passkeys the user has.
pub(super) async fn counted_in(mut status: Value, user: &User) -> laravel::Result<Value> {
    status["passkeys"] = json!(passkeys::of(user).await?.len());

    Ok(status)
}

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "passkeys_list"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Your passkeys, with name, when added, when last used and whether they are synced. Adding and removing \
             them happens only in the browser."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    // Adding one needs the browser on this site, which is what keeps a passkey from a fake page; removing one needs
    // sudo there, so a stolen token never weakens the account.
    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(json!({ "passkeys": passkeys::of(actor.user()?).await? })) })
    }
}

/// A passkey's new name, which `PasskeyName` checks as the browser's: trimmed, its length and its characters.
#[laravel::input]
struct RenamedPasskey {
    #[validate(required)]
    name: String,
}

pub struct Rename;

impl Tool<Actor> for Rename {
    fn name(&self) -> &'static str {
        "passkeys_rename"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Gives one of your passkeys a new name of at most 100 characters.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "passkey": { "type": "integer" },
                // At most 100 characters once trimmed, which a schema can't say.
                "name": { "type": "string", "minLength": 1 },
            },
            "required": ["passkey", "name"],
        }))
    }

    // A passkey of another account is not found before the name is checked, so an error tells nothing about it.
    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let id = input["passkey"].as_i64().unwrap_or_default();
            if !passkeys::of(user).await?.iter().any(|passkey| passkey.id() == id) {
                return Err(laravel::abort(404));
            }
            let renamed: RenamedPasskey = arguments(input).await?;
            let Some(name) = PasskeyName::new(&renamed.name) else {
                invalid!(name => INVALID_NAME);
            };
            passkeys::rename(user, id, &name).await?;

            Ok(json!({ "message": lang::get!("Passkey renamed."), "passkey": id, "name": name.as_str() }))
        })
    }
}
