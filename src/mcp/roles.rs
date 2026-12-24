//! Roles and the permissions they grant, as the role pages manage them.

use laravel::lang;
use laravel::validation::Validate;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_permissions::{Catalog, Role, RoleInput};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Actor, Area, acting, object, translated};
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
        lang::get!("mcp.tools.permissions_list")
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
                                "label": translated(permission.label()),
                            })
                        })
                        .collect();

                    json!({ "label": translated(group.label()), "permissions": permissions })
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
        lang::get!("mcp.tools.roles_list")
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
        lang::get!("mcp.tools.roles_get")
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
        lang::get!("mcp.tools.roles_create")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changes_schema(false))
    }

    fn call<'a>(&'a self, user: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = &acting(user, request);
            let role = Role::create_as(user, arguments::<RoleInput>(input).await?).await?;

            Ok(json!({ "message": lang::get!("mcp.roles.created"), "role": described(&role).await? }))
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
        lang::get!("mcp.tools.roles_update")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changes_schema(true))
    }

    fn call<'a>(&'a self, user: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = &acting(user, request);
            let mut role = chosen(&input).await?;
            roles::update_by_token(user, &mut role, input).await?;

            Ok(json!({ "message": lang::get!("mcp.roles.saved"), "role": described(&role).await? }))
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
        lang::get!("mcp.tools.roles_delete")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(role_schema())
    }

    fn call<'a>(&'a self, user: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let user = &acting(user, request);
            roles::delete_by_token(user, chosen(&input).await?).await?;

            Ok(json!({ "message": lang::get!("mcp.roles.deleted") }))
        })
    }
}
