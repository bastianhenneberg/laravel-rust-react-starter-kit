//! The accounts of this installation, as the user pages manage them.

use laravel::auth::Passwords;
use laravel::lang;
use laravel::validation::{Sometimes, Validate, invalid};
use laravel_rust_authentication::passwords::FirstPasswordLink;
use laravel_rust_authentication::security_log::{Whose, visible};
use laravel_rust_authentication::two_factor;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_permissions::{HasPermissions, HolderTables, Role};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Acting, Actor, Area, acting, http_request, log_reader, object};
use crate::actions::through::Through;
use crate::actions::users::{self, ChangedUser, NewUser, UserFilter};
use crate::avatar;
use crate::models::{AccountState, User, UserPolicy};
use crate::permissions;
use crate::support::printable::Printable;

/// Which account a tool works on.
#[derive(Deserialize, Validate)]
struct Chosen {
    #[validate(required)]
    user: Option<i64>,
}

/// The account the arguments name, if `me` may see it: a super admin is not found by anyone else.
async fn found(me: &Acting<'_>, input: &Value) -> laravel::Result<User> {
    let chosen: Chosen = arguments(input.clone()).await?;
    let user = User::query()
        .find(chosen.user.unwrap_or_default())
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    UserPolicy::viewing(me, &user).authorize()?;

    Ok(user)
}

/// As [`found`], if `me` may also [change](UserPolicy::changing) it. Seen but not to be changed, it holds something
/// `me` lacks, which the agent hears on the field that named it.
async fn chosen(me: &Acting<'_>, input: &Value) -> laravel::Result<User> {
    let user = found(me, input).await?;
    if !UserPolicy::changing(me, &user).await?.allowed() {
        invalid!(user => lang::get!("This account holds permissions you don't. Only someone holding at least the same \
            may change it."));
    }

    Ok(user)
}

/// Facts about an account, as the list shows them; whether it's a super admin only for a super admin.
fn listed(me: &Acting<'_>, user: &User, roles: Vec<Role>, two_factor: bool) -> Value {
    let mut listed = json!({
        "id": user.id,
        "name": user.name,
        "email": user.email,
        "is_active": user.is_active,
        "verified": user.email_verified_at.is_some(),
        "awaiting_password": user.account_state() == AccountState::AwaitingPassword,
        "two_factor": two_factor,
        "roles": roles
            .into_iter()
            .map(|role| json!({ "id": role.id, "name": role.name }))
            .collect::<Vec<_>>(),
    });
    if me.is_super_admin() {
        listed["is_super_admin"] = json!(user.is_super_admin);
    }

    listed
}

async fn described(me: &Acting<'_>, user: &User) -> laravel::Result<Value> {
    let two_factor = two_factor::has_second_factor(user.id).await?;
    let mut described = listed(me, user, user.roles().await?, two_factor);
    described["has_avatar"] = json!(user.avatar.is_some());
    described["direct_permissions"] = json!(permissions::names(&user.direct_permissions().await?));
    described["permissions"] = json!(permissions::names(&user.permissions().await?));

    Ok(described)
}

fn user_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "user": { "type": "integer" } },
        "required": ["user"],
    })
}

fn new_account_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "maxLength": 255 },
            "email": { "type": "string", "format": "email", "maxLength": 255 },
        },
        "required": ["name", "email"],
    })
}

fn changed_account_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "user": { "type": "integer" },
            "name": { "type": "string", "maxLength": 255 },
            "is_active": { "type": "boolean" },
        },
        "required": ["user"],
    })
}

/// A new account as a token sends it. Roles or permissions it sends anyway reach the action, which refuses them: only
/// the browser gives them.
#[laravel::input]
struct NewAccount {
    #[validate(required, max_length(255), Printable)]
    name: String,
    #[validate(required, email, max_length(255), Printable)]
    email: String,
    roles: Option<Vec<i64>>,
    permissions: Option<Vec<String>>,
}

/// What a token changes about an existing account. An address, roles or permissions it sends anyway reach the action,
/// which refuses them.
#[laravel::input]
struct ChangedAccount {
    /// Left out, the name stays as it is.
    #[validate(required, max_length(255), Printable)]
    name: Sometimes<String>,
    email: Option<String>,
    /// Left out, the account stays switched on or off as it is.
    is_active: Sometimes<bool>,
    roles: Sometimes<Option<Vec<i64>>>,
    permissions: Sometimes<Option<Vec<String>>>,
}

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "users_list"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Users a page at a time (25 per page) by name, with ID, status and roles. Only a super admin sees super \
             admins."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": { "page": { "type": "integer", "minimum": 1 } },
        }))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let wanted: Page = arguments(input).await?;
            let filter = UserFilter {
                page: Some(wanted.page.unwrap_or(1)),
                ..UserFilter::default()
            };
            let found = users::page(me, &filter).await?;
            let ids: Vec<i64> = found.items().iter().map(|user| user.id).collect();
            let mut roles = Role::of_holders(HolderTables::USERS, &ids).await?;
            let two_factor = two_factor::second_factor_since(&ids).await?;
            let listed: Vec<Value> = found
                .items()
                .iter()
                .map(|user| {
                    let roles = roles.remove(&user.id).unwrap_or_default();
                    listed(me, user, roles, two_factor.contains_key(&user.id))
                })
                .collect();

            Ok(json!({ "users": listed, "page": found.current_page(), "last_page": found.last_page() }))
        })
    }
}

/// Which page of the list to read.
#[derive(Deserialize, Validate)]
struct Page {
    #[validate(min_value(1))]
    page: Option<u64>,
}

pub struct Get;

impl Tool<Actor> for Get {
    fn name(&self) -> &'static str {
        "users_get"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("A user with their roles, direct permissions and every permission they hold through them.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(user_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            described(me, &found(me, &input).await?).await
        })
    }
}

pub struct Create;

impl Tool<Actor> for Create {
    fn name(&self) -> &'static str {
        "users_create"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Creates a user without a password and without access: the person gets a link to choose their password. A \
             person gives roles and permissions in the browser. Needs working email."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(new_account_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let account = arguments::<NewAccount>(input).await?;
            let new = NewUser {
                name: account.name,
                email: account.email,
                roles: account.roles,
                permissions: account.permissions,
            };
            let through = Through::token(request, me.holder());
            let user = users::create(me, through, new).await?;
            // A service account looks after nobody's sign-in: a person sends the link.
            let message = match me.holder() {
                Actor::User(_) => {
                    let passwords = request.extract::<Passwords<User>>().await?;
                    users::send_password_link(through, &passwords, &user, &http_request(request).await?).await?;
                    lang::get!("User created. A link to choose a password went to the address.")
                }
                Actor::Service(_) => lang::get!(
                    "User created. A person who looks after users sends the link to the first password: in the \
                     browser or with their own token."
                ),
            };

            Ok(json!({ "message": message, "user": described(me, &user).await? }))
        })
    }
}

pub struct Update;

impl Tool<Actor> for Update {
    fn name(&self) -> &'static str {
        "users_update"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Changes the name and switches accounts off; what you leave out stays as it is. Switching back on, email \
             address, password, roles and permissions happen only in the browser, as does switching a super admin on \
             or off. Only accounts holding no permission you lack."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changed_account_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let mut user = chosen(me, &input).await?;
            let account = arguments::<ChangedAccount>(input).await?;
            let changes = ChangedUser {
                name: account.name,
                email: account.email.map_or(Sometimes::Missing, Sometimes::Present),
                is_active: account.is_active,
                roles: account.roles,
                roles_seen: Sometimes::Missing,
                permissions: account.permissions,
                permissions_seen: Sometimes::Missing,
            };
            // A token switches nobody on, so the account is never handed over through a link here, and never moved:
            // a token changes no address.
            let through = Through::token(request, me.holder());
            let _ = users::update(me, through, &mut user, changes, &http_request(request).await?).await?;

            Ok(json!({ "message": lang::get!("User saved."), "user": described(me, &user).await? }))
        })
    }
}

pub struct Delete;

impl Tool<Actor> for Delete {
    fn name(&self) -> &'static str {
        "users_delete"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Deletes an account with its tokens, connected agents and sign-ins; the logs keep its name. Not your own \
             account, and not a super admin."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(user_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let user = chosen(me, &input).await?;
            users::delete(me, Through::token(request, me.holder()), user).await?;

            Ok(json!({ "message": lang::get!("Account deleted.") }))
        })
    }
}

pub struct RemoveAvatar;

impl Tool<Actor> for RemoveAvatar {
    fn name(&self) -> &'static str {
        "users_avatar_remove"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Removes a user's profile picture.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(user_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            avatar::remove(&mut chosen(me, &input).await?).await?;

            Ok(json!({ "message": lang::get!("Profile picture removed.") }))
        })
    }
}

pub struct SendPasswordLink;

impl Tool<Actor> for SendPasswordLink {
    fn name(&self) -> &'static str {
        "users_password_link_send"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Sends a switched on account that still waits for its first password a new link. At most one in 15 \
             minutes. Only with the own token of a person who may look after the account."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(user_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let user = chosen(me, &input).await?;
            let passwords = request.extract::<Passwords<User>>().await?;
            let through = Through::token(request, me.holder());

            match users::send_password_link(through, &passwords, &user, &http_request(request).await?).await? {
                FirstPasswordLink::Sent => {
                    Ok(json!({ "message": lang::get!("A new link to choose a password went to the address.") }))
                }
                FirstPasswordLink::Wait { seconds } => {
                    invalid!(password_link => lang::get!("Just sent. Please try again in :seconds s.", seconds = seconds))
                }
                _ => invalid!(password_link => lang::get!("This account isn't waiting for a password.")),
            }
        })
    }
}

/// Which account's entries of the sign-in log to read, and which page.
#[laravel::input]
struct LogFilter {
    user: Option<i64>,
    #[validate(min_value(1))]
    page: Option<u64>,
}

pub struct SecurityLogAll;

impl Tool<Actor> for SecurityLogAll {
    fn name(&self) -> &'static str {
        "security_log_all"
    }

    fn area(&self) -> Area {
        Area::Users
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "The sign-in log of every account you see, newest first, 25 a page; with user, only that account's. Only \
             a super admin sees the entries of super admins."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "user": { "type": "integer" },
                "page": { "type": "integer", "minimum": 1 },
            },
        }))
    }

    // As the user list: an account `me` may not see is not found, and the super admins' entries stay hidden.
    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let whose = if input.get("user").is_some_and(|user| !user.is_null()) {
                Whose::Account(found(me, &input).await?.id)
            } else {
                Whose::Everyone
            };
            let wanted: LogFilter = arguments(input).await?;
            let entries = visible::<User>(&log_reader(me).await?, whose, Some(wanted.page.unwrap_or(1))).await?;

            Ok(json!({ "entries": entries.items(), "page": entries.current_page(), "last_page": entries.last_page() }))
        })
    }
}
