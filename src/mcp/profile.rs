//! The user's own profile, as far as it changes without a password.

use laravel::lang;
use laravel_rust_authentication::security_log::{Whose, visible};
use laravel_rust_authentication::{devices, two_factor};
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_permissions::HasPermissions;
use serde_json::{Map, Value, json};

use super::{Actor, Area, acting, log_reader, object};
use crate::actions::email_change;
use crate::actions::profile::{self, ChosenAppearance, ChosenLocale};
use crate::avatar;
use crate::models::{Appearance, User, offered_locales};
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
        lang::get!("Your profile: name, email address, language, appearance and your permissions.")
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
        lang::get!("Changes your name. The email address changes only in the browser.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "name": { "type": "string", "maxLength": 255 } },
            "required": ["name"],
        }))
    }

    // The address stays: changing it needs the password, which only the browser asks for.
    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let renamed: Renamed = arguments(input).await?;
            let user = profile::rename(user.clone(), &renamed.name).await?;

            Ok(json!({ "message": lang::get!("Profile saved."), "name": user.name }))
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
        lang::get!("Changes your language: de, en, or empty for the browser's language.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "locale": { "type": ["string", "null"], "enum": offered_locale_tags() } },
        }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let chosen: ChosenLocale = arguments(input).await?;
            let user = profile::change_locale(user.clone(), chosen.locale.as_deref()).await?;

            Ok(json!({ "message": lang::get!("Language saved."), "locale": user.locale }))
        })
    }
}

/// The locales the application offers, and `null` to leave the choice to the browser.
fn offered_locale_tags() -> Vec<Value> {
    offered_locales()
        .unwrap_or_default()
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
        lang::get!("Changes your appearance: light, dark or system.")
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

            Ok(json!({ "message": lang::get!("Appearance saved."), "appearance": user.appearance }))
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
        lang::get!("Removes your profile picture. A new one is uploaded only in the browser.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            avatar::remove(&mut actor.user()?.clone()).await?;

            Ok(json!({ "message": lang::get!("Profile picture removed.") }))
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
        lang::get!("Sends the link for your new email address again, when it expired or got lost.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            email_change::resend(actor.user()?).await?;

            Ok(json!({ "message": lang::get!("A new link went to the new address.") }))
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
        lang::get!("Discards the new email address waiting for confirmation; the current one stays.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            email_change::discard(&mut actor.user()?.clone()).await?;

            Ok(json!({ "message": lang::get!("Change discarded. The current address stays.") }))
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
        lang::get!(if cfg!(feature = "passkeys") {
            "Where your sign-in stands: two-factor sign-in (on, waiting, off), recovery codes left, how many passkeys \
             you have and how many browsers are signed in or stay signed in. Read only: setting up, switching off and \
             new codes happen in the browser."
        } else {
            "Where your sign-in stands: two-factor sign-in (on, waiting, off), recovery codes left and how many \
             browsers are signed in or stay signed in. Read only: setting up, switching off and new codes happen in \
             the browser."
        })
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    // Read only: setting up, switching off and new codes need the owner with sudo in the browser.
    fn call<'a>(&'a self, actor: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = actor.user()?;
            let devices = serde_json::to_value(devices::list(user).await?)?;
            let count = |list: &str| devices[list].as_array().map_or(0, Vec::len);

            let status = json!({
                "two_factor": two_factor::status_of(user).await?,
                "devices": { "signed_in": count("sessions"), "remembered": count("remembered") },
            });
            #[cfg(feature = "passkeys")]
            let status = super::passkeys::counted_in(status, user).await?;

            Ok(status)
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
        lang::get!(
            "The browsers you're signed in to or stay signed in to, with browser, IP and when they were last used. \
             Signing them out happens only in the browser."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    // Ending one stays in the browser with sudo, so that whoever stole a token can't throw the owner out.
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
        lang::get!(
            "Your sign-in log, newest first, 25 a page: sign-ins, failed attempts, locks, and changes to how you sign \
             in."
        )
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
