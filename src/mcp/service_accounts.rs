//! Service accounts, as their pages manage them. Their tokens stay in the browser, as everyone's do, and
//! so do new secrets of their clients: a token deletes a client, but makes none.

use laravel::validation::{Validate, invalid};
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_localization::trans;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use laravel_rust_oauth::Client;
use laravel_rust_permissions::{HasPermissions, Role};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Acting, Actor, Area, acting, areas_of, is_read_only, object};
use crate::actions::service_accounts::{
    self, Change, ChangedServiceAccount, NewServiceAccount, ServiceAccountFilter, ServiceAccountStatus,
};
use crate::actions::through::Through;
use crate::models::{SERVICE_ACCOUNT_TABLES, ServiceAccount, ServiceAccountPolicy};
use crate::permissions;
use crate::support::printable::Printable;

/// Which service account a tool works on.
#[derive(Deserialize, Validate)]
struct Chosen {
    #[validate(required)]
    service_account: Option<i64>,
}

/// The account the tool works on, if `me` may [see](ServiceAccountPolicy::viewing) it.
async fn found(me: &Acting<'_>, input: &Value) -> laravel::Result<ServiceAccount> {
    let chosen: Chosen = arguments(input.clone()).await?;
    let account = ServiceAccount::query()
        .find(chosen.service_account.unwrap_or_default())
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ServiceAccountPolicy::viewing(me, &account).authorize()?;

    Ok(account)
}

/// As [`found`], if `me` may also [change](ServiceAccountPolicy::changing) it, before its changes are read.
async fn chosen(me: &Acting<'_>, input: &Value) -> laravel::Result<ServiceAccount> {
    let account = found(me, input).await?;
    ServiceAccountPolicy::changing(me, &account).await?.authorize()?;

    Ok(account)
}

fn listed(account: &ServiceAccount, roles: Vec<Role>) -> Value {
    json!({
        "id": account.id,
        "name": account.name,
        "description": account.description,
        "is_active": account.is_active,
        "may_act_as_super_admin": account.may_act_as_super_admin,
        "roles": roles
            .into_iter()
            .map(|role| json!({ "id": role.id, "name": role.name }))
            .collect::<Vec<_>>(),
    })
}

async fn described(account: &ServiceAccount) -> laravel::Result<Value> {
    let mut described = listed(account, account.roles().await?);
    described["direct_permissions"] = json!(permissions::names(&account.direct_permissions().await?));
    described["permissions"] = json!(permissions::names(&account.permissions().await?));
    described["tokens"] = account
        .tokens()
        .await?
        .iter()
        .map(|token| {
            json!({
                "id": token.id,
                "name": token.name,
                "areas": areas_of(token),
                "read_only": is_read_only(token),
                "last_used_at": token.last_used_at,
                "expires_at": token.expires_at,
            })
        })
        .collect();
    described["oauth_clients"] = Client::acting_for_holder(account)
        .await?
        .iter()
        .map(|client| json!({ "client_id": client.client_id, "name": client.name, "created_at": client.created_at }))
        .collect();

    Ok(described)
}

fn account_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "service_account": { "type": "integer" } },
        "required": ["service_account"],
    })
}

fn changes_schema(existing: bool) -> Value {
    let mut schema = json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "maxLength": 255 },
            "description": { "type": ["string", "null"], "maxLength": 1000 },
            "is_active": { "type": "boolean" },
            "may_act_as_super_admin": { "type": "boolean" },
            "roles": { "type": ["array", "null"], "items": { "type": "integer" }, "uniqueItems": true, "maxItems": 50 },
            "permissions": { "type": ["array", "null"], "items": { "type": "string" }, "uniqueItems": true },
        },
        "required": ["name"],
    });
    if existing {
        schema["properties"]["service_account"] = json!({ "type": "integer" });
        schema["required"] = json!(["service_account", "name"]);
    }

    schema
}

/// A page of the list, narrowed as on the page.
#[derive(Deserialize, Validate)]
struct Wanted {
    #[validate(max_length(255), Printable)]
    search: Option<String>,
    status: Option<ServiceAccountStatus>,
    #[validate(min_value(1))]
    page: Option<u64>,
}

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "service_accounts_list"
    }

    fn area(&self) -> Area {
        Area::ServiceAccounts
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.service_accounts_list")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "search": { "type": "string", "maxLength": 255 },
                "status": { "type": "string", "enum": ServiceAccountStatus::ALL },
                "page": { "type": "integer", "minimum": 1 },
            },
        }))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let wanted: Wanted = arguments(input).await?;
            let filter = ServiceAccountFilter {
                search: wanted.search,
                status: wanted.status,
                page: Some(wanted.page.unwrap_or(1)),
                ..ServiceAccountFilter::default()
            };
            let found = service_accounts::page(me, &filter).await?;
            let ids: Vec<i64> = found.items().iter().map(|account| account.id).collect();
            let mut roles = Role::of_holders(SERVICE_ACCOUNT_TABLES, &ids).await?;
            let listed: Vec<Value> = found
                .items()
                .iter()
                .map(|account| listed(account, roles.remove(&account.id).unwrap_or_default()))
                .collect();

            Ok(json!({ "service_accounts": listed, "page": found.current_page(), "last_page": found.last_page() }))
        })
    }
}

pub struct Get;

impl Tool<Actor> for Get {
    fn name(&self) -> &'static str {
        "service_accounts_get"
    }

    fn area(&self) -> Area {
        Area::ServiceAccounts
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.service_accounts_get")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(account_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { described(&found(&acting(me, request), &input).await?).await })
    }
}

pub struct Create;

impl Tool<Actor> for Create {
    fn name(&self) -> &'static str {
        Change::Created.name()
    }

    fn area(&self) -> Area {
        Area::ServiceAccounts
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.service_accounts_create")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changes_schema(false))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let created_by = match me.holder() {
                Actor::User(user) => Some(user.id),
                Actor::Service(_) => None,
            };
            let account = service_accounts::create(
                me,
                Through::token(request, me.holder()),
                created_by,
                arguments::<NewServiceAccount>(input).await?,
            )
            .await?;

            Ok(
                json!({ "message": trans("app.service_accounts.created"), "service_account": described(&account).await? }),
            )
        })
    }
}

pub struct Update;

impl Tool<Actor> for Update {
    fn name(&self) -> &'static str {
        Change::Updated.name()
    }

    fn area(&self) -> Area {
        Area::ServiceAccounts
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.service_accounts_update")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(changes_schema(true))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let mut account = chosen(me, &input).await?;
            let changes = arguments::<ChangedServiceAccount>(input).await?;
            service_accounts::update(me, Through::token(request, me.holder()), &mut account, changes).await?;

            Ok(json!({ "message": trans("app.service_accounts.saved"), "service_account": described(&account).await? }))
        })
    }
}

pub struct Delete;

impl Tool<Actor> for Delete {
    fn name(&self) -> &'static str {
        Change::Deleted.name()
    }

    fn area(&self) -> Area {
        Area::ServiceAccounts
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        trans("mcp.tools.service_accounts_delete")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(account_schema())
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let me = &acting(me, request);
            let account = chosen(me, &input).await?;
            // A token can't end the account it acts as: that would leave nobody to see why it stopped...
            if matches!(me.holder(), Actor::Service(acting) if acting.id == account.id) {
                invalid!(service_account => trans("validation.service_account_delete_self"));
            }
            service_accounts::delete(account).await?;

            Ok(json!({ "message": trans("app.service_accounts.deleted") }))
        })
    }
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
        trans("mcp.tools.service_account_clients_delete")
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
            let account = chosen(&acting(me, request), &input).await?;
            let chosen: ChosenClient = arguments(input).await?;
            let client = Client::query()
                .filter(Client::client_id.eq(chosen.client.unwrap_or_default()))
                .first()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            service_accounts::remove_client(&account, client).await?;

            Ok(json!({ "message": trans("app.oauth_clients.deleted") }))
        })
    }
}
