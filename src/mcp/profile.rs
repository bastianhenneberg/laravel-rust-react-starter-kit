//! The user's own profile, as far as it changes without a password.

use laravel::validation::invalid;
use laravel_rust_authentication::passkeys::{self, INVALID_NAME, PasskeyName};
use laravel_rust_authentication::security_log::{Whose, visible};
use laravel_rust_authentication::{devices, two_factor};
use laravel_rust_localization::{Locale, Scope, trans};
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_permissions::HasPermissions;
use serde_json::{Map, Value, json};

use super::{Actor, Area, acting, log_reader, object};
use crate::actions::email_change;
use crate::actions::profile::{self, ChosenAppearance, ChosenLocale};
use crate::avatar;
use crate::models::{Appearance, User};
use crate::permissions;
use crate::support::printable::Printable;

pub struct Get;

impl Tool<Actor> for Get {
    fn name(&self) -> &'static str {
        "profile_get"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_get")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            Ok(json!({
                "name": user.name,
                "email": user.email,
                "locale": user.locale,
                "appearance": user.appearance,
                "permissions": permissions::names(&user.permissions().await?),
            }))
        })
    }
}

/// The name, which is all of the profile a token changes.
#[laravel::input]
struct Renamed {
    #[validate(required, max_length(255), Printable)]
    name: String,
}

pub struct Rename;

impl Tool<Actor> for Rename {
    fn name(&self) -> &'static str {
        "profile_update"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_update")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "name": { "type": "string", "maxLength": 255 } },
            "required": ["name"],
        }))
    }

    // The address stays: changing it needs the password, which only the browser asks for...
    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let renamed: Renamed = arguments(input).await?;
            let user = profile::rename(user.clone(), &renamed.name).await?;

            Ok(json!({ "message": trans("app.profile.saved"), "name": user.name }))
        })
    }
}

pub struct ChooseLocale;

impl Tool<Actor> for ChooseLocale {
    fn name(&self) -> &'static str {
        "profile_locale_update"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_locale_update")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "locale": { "type": ["string", "null"], "enum": offered_locales() } },
        }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let chosen: ChosenLocale = arguments(input).await?;
            let user = profile::change_locale(user.clone(), chosen.locale.as_deref()).await?;

            Ok(json!({ "message": trans("app.profile.locale_saved"), "locale": user.locale }))
        })
    }
}

/// The locales the application offers, and `null` to leave the choice to the browser.
fn offered_locales() -> Vec<Value> {
    let offered = Scope::current()
        .and_then(|scope| scope.supported().map(<[Locale]>::to_vec))
        .unwrap_or_default();

    offered
        .iter()
        .map(|locale| Value::from(locale.tag()))
        .chain([Value::Null])
        .collect()
}

pub struct ChooseAppearance;

impl Tool<Actor> for ChooseAppearance {
    fn name(&self) -> &'static str {
        "profile_appearance_update"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_appearance_update")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "appearance": { "type": "string", "enum": Appearance::ALL } },
            "required": ["appearance"],
        }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let chosen: ChosenAppearance = arguments(input).await?;
            let user = profile::change_appearance(user.clone(), chosen.appearance).await?;

            Ok(json!({ "message": trans("app.profile.appearance_saved"), "appearance": user.appearance }))
        })
    }
}

pub struct RemoveAvatar;

impl Tool<Actor> for RemoveAvatar {
    fn name(&self) -> &'static str {
        "profile_avatar_remove"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_avatar_remove")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            avatar::remove(&mut actor.user()?.clone()).await?;

            Ok(json!({ "message": trans("app.profile.avatar_removed") }))
        })
    }
}

pub struct ResendEmailLink;

impl Tool<Actor> for ResendEmailLink {
    fn name(&self) -> &'static str {
        "profile_email_resend"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_email_resend")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            email_change::resend(actor.user()?).await?;

            Ok(json!({ "message": trans("app.email_change.link_sent") }))
        })
    }
}

pub struct DiscardEmailChange;

impl Tool<Actor> for DiscardEmailChange {
    fn name(&self) -> &'static str {
        "profile_email_discard"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.profile_email_discard")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            email_change::discard(&mut actor.user()?.clone()).await?;

            Ok(json!({ "message": trans("app.email_change.discarded") }))
        })
    }
}

/// Which page of a log to read.
#[laravel::input]
struct LogPage {
    #[validate(min_value(1))]
    page: Option<u64>,
}

fn log_page_schema() -> Map<String, Value> {
    object(json!({
        "type": "object",
        "properties": { "page": { "type": "integer", "minimum": 1 } },
    }))
}

pub struct SecurityStatus;

impl Tool<Actor> for SecurityStatus {
    fn name(&self) -> &'static str {
        "security_status"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.security_status")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    // Read only: setting up, switching off and new codes need the owner with sudo in the browser...
    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let devices = serde_json::to_value(devices::list(user).await?)?;
            let count = |list: &str| devices[list].as_array().map_or(0, Vec::len);

            Ok(json!({
                "two_factor": two_factor::status_of(user).await?,
                "passkeys": passkeys::of(user).await?.len(),
                "devices": { "signed_in": count("sessions"), "remembered": count("remembered") },
            }))
        })
    }
}

pub struct DevicesList;

impl Tool<Actor> for DevicesList {
    fn name(&self) -> &'static str {
        "devices_list"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.devices_list")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    // Ending one stays in the browser with sudo, so that whoever stole a token can't throw the owner out...
    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(serde_json::to_value(devices::list(actor.user()?).await?)?) })
    }
}

pub struct SecurityLogList;

impl Tool<Actor> for SecurityLogList {
    fn name(&self) -> &'static str {
        "security_log_list"
    }

    fn area(&self) -> Area {
        Area::Profile
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.security_log_list")
    }

    fn input_schema(&self) -> Map<String, Value> {
        log_page_schema()
    }

    fn call<'a>(&'a self, actor: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            actor.user()?;
            let wanted: LogPage = arguments(input).await?;
            let reader = log_reader(&acting(actor, request)).await?;
            let entries = visible::<User>(&reader, Whose::Own, Some(wanted.page.unwrap_or(1))).await?;

            Ok(json!({ "entries": entries.items(), "page": entries.current_page(), "last_page": entries.last_page() }))
        })
    }
}

pub struct PasskeysList;

impl Tool<Actor> for PasskeysList {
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
        trans("mcp.tools.passkeys_list")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    // Adding one needs the browser on this site, which is what keeps a passkey from a fake page; removing one needs
    // sudo there, so a stolen token never weakens the account...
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

pub struct PasskeysRename;

impl Tool<Actor> for PasskeysRename {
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
        trans("mcp.tools.passkeys_rename")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "passkey": { "type": "integer" },
                // At most 100 characters once trimmed, which a schema can't say...
                "name": { "type": "string", "minLength": 1 },
            },
            "required": ["passkey", "name"],
        }))
    }

    // A passkey of another account is not found before the name is checked, so an error tells nothing about it...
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

            Ok(json!({ "message": trans("auth.passkeys.renamed"), "passkey": id, "name": name.as_str() }))
        })
    }
}
