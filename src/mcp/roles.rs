//! Roles and the permissions they grant, as the role pages manage them.

use laravel::lang;
use laravel::validation::Validate;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_permissions::{Catalog, Role, RoleInput};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Actor, Area, acting, object};
use crate::actions::roles;
use crate::permissions;

/// Which role a tool works on.
#[derive(Deserialize, Validate)]
struct Chosen {
    #[validate(required)]
    role: Option<i64>,
}

async fn chosen(input: &Value) -> laravel::Result<Role> {
    let chosen: Chosen = arguments(input.clone()).await?;

    Role::query()
        .find(chosen.role.unwrap_or_default())
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn granted(role: &Role) -> laravel::Result<Vec<&'static str>> {
    Ok(permissions::names(&role.permissions().await?))
}

async fn described(role: &Role) -> laravel::Result<Value> {
    Ok(json!({
        "id": role.id,
        "name": role.name,
        "is_system": role.is_system,
        "permissions": granted(role).await?,
    }))
}

fn changes_schema(role: bool) -> Value {
    let mut schema = json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "maxLength": 255 },
            "permissions": {
                "type": "array",
                "items": { "type": "string" },
                "uniqueItems": true,
                "description": "The names of the permissions it grants; [] for none.",
            },
        },
        "required": ["name", "permissions"],
    });
    if role {
        schema["properties"]["role"] = json!({ "type": "integer" });
        schema["properties"]["permissions"]["description"] =
            json!("Left out, the role keeps what it grants; [] takes it all.");
        schema["required"] = json!(["role", "name"]);
    }

    schema
}

fn role_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "role": { "type": "integer" } },
        "required": ["role"],
    })
}

pub struct ListPermissions;

impl Tool<Actor> for ListPermissions {
    fn name(&self) -> &'static str {
        "permissions_list"
    }

    fn area(&self) -> Area {
        Area::Roles
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Every permission there is, by group, with the name roles use.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, _: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let catalog = laravel::resolve::<Catalog>().await?;
            let groups: Vec<Value> = catalog
                .groups()
                .iter()
                .map(|group| {
                    let permissions: Vec<Value> = group
                        .permissions()
                        .iter()
                        .map(|permission| {
                            json!({
                                "name": permission.name(),
                                "label": lang::get!(permission.label().english()),
                            })
                        })
                        .collect();

                    json!({ "label": lang::get!(group.label().english()), "permissions": permissions })
                })
                .collect();

            Ok(json!({ "groups": groups }))
        })
    }
}

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "roles_list"
    }

    fn area(&self) -> Area {
        Area::Roles
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Lists every role with its ID; a system role grants every permission and is locked.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({ "type": "object", "properties": {} }))
    }

    fn call<'a>(&'a self, _: &'a Actor, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let roles: Vec<Value> = Role::query()
                .order_by(Role::name)
                .get()
                .await?
                .into_iter()
                .map(|role| json!({ "id": role.id, "name": role.name, "is_system": role.is_system }))
                .collect();

            Ok(json!({ "roles": roles }))
        })
    }
}

pub struct Get;

impl Tool<Actor> for Get {
    fn name(&self) -> &'static str {
        "roles_get"
    }

    fn area(&self) -> Area {
        Area::Roles
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("One role with the names of the permissions it grants.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(role_schema())
    }

    fn call<'a>(&'a self, _: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { described(&chosen(&input).await?).await })
    }
}

pub struct Create;

impl Tool<Actor> for Create {
    fn name(&self) -> &'static str {
        "roles_create"
    }

    fn area(&self) -> Area {
        Area::Roles
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Creates a role with a unique name and the permissions it grants (names from permissions_list).")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changes_schema(false))
    }

    fn call<'a>(&'a self, user: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = &acting(user, request);
            let role = Role::create_as(user, arguments::<RoleInput>(input).await?).await?;

            Ok(json!({ "message": lang::get!("Role created."), "role": described(&role).await? }))
        })
    }
}

pub struct Update;

impl Tool<Actor> for Update {
    fn name(&self) -> &'static str {
        "roles_update"
    }

    fn area(&self) -> Area {
        Area::Roles
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Renames a role and replaces its permissions with exactly these. You grant and take away only permissions \
             you hold yourself. You cannot take your own right to manage roles or users this way. While people hold \
             the role, you don't change it; that happens only in the browser."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changes_schema(true))
    }

    fn call<'a>(&'a self, user: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = &acting(user, request);
            let mut role = chosen(&input).await?;
            roles::update_by_token(user, &mut role, input).await?;

            Ok(json!({ "message": lang::get!("Role saved."), "role": described(&role).await? }))
        })
    }
}

pub struct Delete;

impl Tool<Actor> for Delete {
    fn name(&self) -> &'static str {
        "roles_delete"
    }

    fn area(&self) -> Area {
        Area::Roles
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Deletes a role; its holders lose what it granted. Only when you hold everything it grants yourself and \
             no person holds it. A system role stays."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(role_schema())
    }

    fn call<'a>(&'a self, user: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = &acting(user, request);
            roles::delete_by_token(user, chosen(&input).await?).await?;

            Ok(json!({ "message": lang::get!("Role deleted.") }))
        })
    }
}
