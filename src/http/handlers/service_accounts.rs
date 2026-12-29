pub mod mcp_tokens;
#[cfg(feature = "oauth")]
pub mod oauth_client_secrets;
#[cfg(feature = "oauth")]
pub mod oauth_clients;

use laravel::db;
use laravel::inertia;
use laravel::lang;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::security::Confirmation;
use laravel_rust_mcp_access::{ListedAction, ListedToken, McpHolder, McpSettings, OfferedArea, offered_to};
#[cfg(feature = "oauth")]
use laravel_rust_oauth::Client;
use laravel_rust_permissions::{Access, Catalog, HasPermissions, Role, held_beyond, may_change};
use laravel_rust_support::text;
use laravel_rust_wayfinder::Page;
use serde::Serialize;
use serde_json::json;
use ts_rs::TS;

use crate::actions::DELETION_ATTEMPTS;
use crate::actions::service_accounts::{
    self, Change, ChangedServiceAccount, NewServiceAccount, ServiceAccountFilter, ServiceAccountSort,
    ServiceAccountStatus,
};
use crate::actions::through::{Browser, Through};
use crate::http::handlers::profile::mcp_tokens::Lifetime;
use crate::http::handlers::users;
use crate::http::listing::{Direction, Pages};
use crate::http::toast::Toast;
use crate::mcp::Area;
use crate::models::{SERVICE_ACCOUNT_TABLES, ServiceAccount, ServiceAccountPolicy, User};
use crate::permissions;

/// The service accounts, one page of them.
#[derive(Page)]
#[page("service-accounts/Index")]
struct Index {
    accounts: Vec<ListedAccount>,
    pages: Pages,
    query: NarrowedAccounts,
    statuses: &'static [ServiceAccountStatus],
    create: String,
}

#[laravel_rust_wayfinder::typescript]
#[derive(Serialize)]
struct ListedAccount {
    name: String,
    description: Option<String>,
    is_active: bool,
    may_act_as_super_admin: bool,
    roles: Vec<String>,
    tokens: u64,
    last_used_at: Option<Timestamp>,
    href: String,
}

/// How the list is narrowed and sorted, as the URL says.
#[derive(Serialize, TS)]
struct NarrowedAccounts {
    search: Option<String>,
    status: Option<ServiceAccountStatus>,
    sort: ServiceAccountSort,
    direction: Direction,
}

/// The form for a new service account, or one that exists.
#[derive(Page)]
#[page("service-accounts/Form")]
struct Form {
    account: Option<EditedAccount>,
    access: Access,
    /// Whether the one looking is a super admin, who alone lets an account act as one.
    super_admin: bool,
    /// What giving access asks for first.
    confirmation: Confirmation,
    /// The clients of an account that exists, in a build with OAuth.
    #[cfg(feature = "oauth")]
    #[page(omit_if_none)]
    clients: Option<AccountClients>,
    action: String,
    back: String,
}

/// A service account as the form edits one.
#[derive(Serialize, TS)]
struct EditedAccount {
    name: String,
    description: Option<String>,
    is_active: bool,
    may_act_as_super_admin: bool,
    mcp: AccountTokens,
    /// The log of what the account did and what was done to it, for whoever manages MCP.
    mcp_log: Option<String>,
    destroy: String,
    /// It holds something the administrator looking at it lacks, who so may only look.
    locked: bool,
    /// What that is, by the names people read.
    lacking: Vec<String>,
}

/// The account's tokens, and what making one for it needs, in the shape of a profile's token section.
#[derive(Serialize, TS)]
struct AccountTokens {
    tokens: Vec<ListedToken>,
    /// Always none: an account's log is the administration's.
    actions: Vec<ListedAction>,
    areas: Vec<OfferedArea>,
    #[ts(as = "Vec<u16>")]
    lifetimes: &'static [Lifetime],
    enabled: bool,
    /// Only someone who may use MCP themselves makes a token, which would be a way around that right otherwise.
    may_issue: bool,
    action: String,
}

/// The account's clients, which get tokens with their secret and without a browser.
#[cfg(feature = "oauth")]
#[derive(Serialize, TS)]
struct AccountClients {
    clients: Vec<ListedClient>,
    /// Where a new one is made, for who may make one: as for a token, only who may use MCP themselves.
    create: Option<String>,
}

#[cfg(feature = "oauth")]
#[laravel_rust_wayfinder::typescript]
#[derive(Serialize)]
struct ListedClient {
    name: String,
    client_id: String,
    created_at: Timestamp,
    /// Where it gets a new secret, for who may make one.
    rotate: Option<String>,
    /// Where it is deleted, for who may change the account.
    destroy: Option<String>,
}

pub async fn index(
    Authenticated(me): Authenticated<User>,
    Query(filter): Query<ServiceAccountFilter>,
) -> laravel::Result<inertia::Page> {
    let (pages, found) = Pages::of(service_accounts::page(&me, &filter).await?)?;
    let ids: Vec<i64> = found.iter().map(|account| account.id).collect();
    let mut roles = Role::of_holders(SERVICE_ACCOUNT_TABLES, &ids).await?;
    let used = laravel_rust_api_tokens::token_use_of(&found).await?;
    let (sort, direction) = filter.sorting();

    let mut accounts = Vec::new();
    for (account, used) in found.into_iter().zip(used) {
        accounts.push(ListedAccount {
            roles: roles
                .remove(&account.id)
                .unwrap_or_default()
                .into_iter()
                .map(|role| role.name)
                .collect(),
            href: route!(edit, &account)?,
            tokens: used.count,
            last_used_at: used.last_used_at,
            name: account.name,
            description: account.description,
            is_active: account.is_active,
            may_act_as_super_admin: account.may_act_as_super_admin,
        });
    }

    Ok(Index {
        accounts,
        pages,
        query: NarrowedAccounts {
            search: filter.search,
            status: filter.status,
            sort,
            direction,
        },
        statuses: &ServiceAccountStatus::ALL,
        create: route!(create)?,
    }
    .render())
}

pub async fn create(
    Authenticated(me): Authenticated<User>,
    session: Session,
    catalog: Inject<Catalog>,
) -> laravel::Result<inertia::Page> {
    let access = Access::of(None::<&ServiceAccount>, &catalog).await?;

    Ok(Form {
        account: None,
        access,
        super_admin: me.is_super_admin,
        confirmation: Confirmation::of(&me, &session).await?,
        #[cfg(feature = "oauth")]
        clients: None,
        action: route!(store)?,
        back: route!(index)?,
    }
    .render())
}

pub async fn store(session: Browser, Valid(input): Valid<NewServiceAccount>) -> laravel::Result<Redirect> {
    let me: &User = &session;
    let through = Through::browser(&session);
    let account = Box::pin(db::transaction(async |_| {
        let account = service_accounts::create(me, through, Some(me.id), input).await?;
        service_accounts::record(me, &account, Change::Created, saved(&account).await?).await?;

        Ok(account)
    }))
    .await?;

    Toast::success(service_accounts::created_notice(me, &account).await?).flash()?;

    Ok(redirect!(edit, &account))
}

pub async fn edit(
    Authenticated(me): Authenticated<User>,
    session: Session,
    account: ServiceAccount,
    catalog: Inject<Catalog>,
) -> laravel::Result<inertia::Page> {
    me.authorize(ServiceAccountPolicy::view, &account).await?;

    let access = Access::of(Some(&account), &catalog).await?;
    let locked = !may_change(&me, &account).await?;
    // Only who may use MCP themselves makes a token or a client for it, which would be a way around that right.
    let may_make = !locked && me.may_use_mcp().await?;
    let edited = EditedAccount {
        lacking: held_beyond(&me, &account)
            .await?
            .into_iter()
            .map(|permission| lang::get!(permission.label().english()))
            .collect(),
        mcp: token_section(&account, locked, may_make).await?,
        mcp_log: users::mcp_log(&me, &account).await?,
        destroy: route!(destroy, &account)?,
        locked,
        name: account.name.clone(),
        description: account.description.clone(),
        is_active: account.is_active,
        may_act_as_super_admin: account.may_act_as_super_admin,
    };

    Ok(Form {
        account: Some(edited),
        access,
        super_admin: me.is_super_admin,
        confirmation: Confirmation::of(&me, &session).await?,
        #[cfg(feature = "oauth")]
        clients: Some(client_section(&account, locked, may_make).await?),
        action: route!(update, &account)?,
        back: route!(index)?,
    }
    .render())
}

pub async fn update(session: Browser, account: ServiceAccount, request: Request) -> laravel::Result<Redirect> {
    let me: &User = &session;
    me.authorize(ServiceAccountPolicy::view, &account).await?;
    let through = Through::browser(&session);
    Box::pin(db::transaction(async |_| {
        let mut account = service_accounts::hold(me, &account).await?;
        let input: ChangedServiceAccount = request.validate().await?;
        service_accounts::update(me, through, &mut account, input).await?;
        service_accounts::record(me, &account, Change::Updated, saved(&account).await?).await
    }))
    .await?;

    Toast::success(text!("Service account saved.")).flash()?;

    Ok(redirect!(index))
}

/// What the log keeps of a save: the account as it stands afterwards, also where the request left a list out.
async fn saved(account: &ServiceAccount) -> laravel::Result<serde_json::Value> {
    Ok(json!({
        "name": account.name,
        "is_active": account.is_active,
        "may_act_as_super_admin": account.may_act_as_super_admin,
        "roles": account.roles().await?.iter().map(|role| role.id).collect::<Vec<_>>(),
        "permissions": permissions::names(&account.direct_permissions().await?),
    }))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, account: ServiceAccount) -> laravel::Result<Redirect> {
    me.authorize(ServiceAccountPolicy::view, &account).await?;

    Box::pin(db::transaction_with_attempts(DELETION_ATTEMPTS, async |_| {
        let account = service_accounts::hold(&me, &account).await?;
        service_accounts::delete(account.clone()).await?;
        // Logged last, as every other change of the account is and as the MCP tool does: the log waits for nothing
        // after it, so an entry names only a deletion that went through.
        service_accounts::record(&me, &account, Change::Deleted, json!({ "name": account.name })).await
    }))
    .await?;

    Toast::success(text!("Service account deleted.")).flash()?;

    Ok(redirect!(index))
}

/// The tokens of `account`, with nothing to revoke when `locked` for whoever looks, and nothing to make unless they
/// `may_make` one.
async fn token_section(account: &ServiceAccount, locked: bool, may_make: bool) -> laravel::Result<AccountTokens> {
    let tokens = ListedToken::all::<Area>(account.tokens().await?, |token| {
        route!(mcp_tokens::destroy, account, token)
    })
    .await?
    .into_iter()
    .map(|listed| if locked { listed.locked() } else { listed })
    .collect();

    Ok(AccountTokens {
        tokens,
        actions: Vec::new(),
        areas: offered_to(account).await?,
        lifetimes: &Lifetime::OFFERED,
        enabled: McpSettings::current().await?.is_enabled(),
        may_issue: may_make,
        action: route!(mcp_tokens::store, account)?,
    })
}

/// The clients of `account`, with nothing to delete when `locked` for whoever looks, and no secret to make unless
/// they `may_make` one.
#[cfg(feature = "oauth")]
async fn client_section(account: &ServiceAccount, locked: bool, may_make: bool) -> laravel::Result<AccountClients> {
    let mut clients = Vec::new();
    for client in Client::acting_for_holder(account).await? {
        clients.push(ListedClient {
            rotate: may_make
                .then(|| route!(oauth_client_secrets::update, account, &client))
                .transpose()?,
            destroy: (!locked)
                .then(|| route!(oauth_clients::destroy, account, &client))
                .transpose()?,
            name: client.name,
            client_id: client.client_id,
            created_at: client.created_at,
        });
    }

    Ok(AccountClients {
        clients,
        create: may_make.then(|| route!(oauth_clients::store, account)).transpose()?,
    })
}
