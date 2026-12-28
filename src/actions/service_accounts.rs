//! Service accounts: set up, changed and deleted the same way by their pages and their MCP tools.

use std::collections::BTreeSet;

use laravel::db;
use laravel::lang;
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_mcp_access::{McpHolder, McpSettings, offered_to, record_from_browser};
#[cfg(feature = "oauth")]
use laravel_rust_oauth::Client;
use laravel_rust_permissions::{HasPermissions, Permission, Role, ensure_may_grant, is_same_holder};
use laravel_rust_support::{Text, text};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::actions::through::Through;
use crate::actions::users::{chosen_permissions, chosen_roles, ensure_may_grant_sent, sync_sent};
use crate::http::listing::Direction;
use crate::mcp::Area;
use crate::models::{ServiceAccount, ServiceAccountPolicy, User};
use crate::support::printable::{Printable, PrintableLines};

/// Service accounts on one page of the list.
pub const PER_PAGE: u64 = 25;

/// A new service account with what it may do.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct NewServiceAccount {
    #[validate(required, max_length(255), Printable)]
    pub name: String,
    #[validate(max_length(1000), PrintableLines)]
    pub description: Option<String>,
    /// Left out, the new account works right away, as the form's switch starts on.
    pub is_active: Sometimes<bool>,
    /// Only a super admin may set it.
    #[serde(default)]
    pub may_act_as_super_admin: bool,
    #[validate(bail, distinct, max_items(50))]
    pub roles: Option<Vec<i64>>,
    #[validate(distinct)]
    pub permissions: Option<Vec<String>>,
}

/// What changes about a service account.
#[laravel::input]
#[validate(authorize(ServiceAccountPolicy::view, route("service_account")))]
#[derive(Debug)]
pub struct ChangedServiceAccount {
    #[validate(required, max_length(255), Printable)]
    pub name: String,
    /// Left out, it stays as it is; sent empty, it goes.
    #[validate(max_length(1000), PrintableLines)]
    pub description: Sometimes<Option<String>>,
    /// Left out, the account stays switched on or off as it is.
    pub is_active: Sometimes<bool>,
    /// Left out, it stays as it is; only a super admin may change it.
    pub may_act_as_super_admin: Sometimes<bool>,
    /// Left out, the roles stay as they are; sent empty or as `null`, none are left.
    #[validate(bail, distinct, max_items(50))]
    pub roles: Sometimes<Option<Vec<i64>>>,
    /// Left out, the direct permissions stay as they are; sent empty or as `null`, none are left.
    #[validate(distinct)]
    pub permissions: Sometimes<Option<Vec<String>>>,
}

/// How a service account stands, as the list filters by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum ServiceAccountStatus {
    Active,
    Inactive,
}

impl ServiceAccountStatus {
    pub const ALL: [ServiceAccountStatus; 2] = [ServiceAccountStatus::Active, ServiceAccountStatus::Inactive];
}

/// What the list sorts by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum ServiceAccountSort {
    #[default]
    Name,
    Created,
}

#[laravel::query]
#[derive(Debug, Default)]
pub struct ServiceAccountFilter {
    #[validate(max_length(255), Printable)]
    pub search: Option<String>,
    pub status: Option<ServiceAccountStatus>,
    pub sort: Option<ServiceAccountSort>,
    pub direction: Option<Direction>,
    #[validate(min_value(1))]
    pub page: Option<u64>,
}

impl ServiceAccountFilter {
    /// The sorting asked for, by default by name.
    pub fn sorting(&self) -> (ServiceAccountSort, Direction) {
        let sort = self.sort.unwrap_or_default();
        let natural = match sort {
            ServiceAccountSort::Name => Direction::Asc,
            ServiceAccountSort::Created => Direction::Desc,
        };

        (sort, self.direction.unwrap_or(natural))
    }
}

/// One page of the service accounts `me` may [see](ServiceAccountPolicy::viewing), narrowed and sorted as `filter`
/// says.
pub async fn page(
    me: &impl HasPermissions,
    filter: &ServiceAccountFilter,
) -> laravel::Result<Paginator<ServiceAccount>> {
    let mut query = ServiceAccount::query();
    if !me.is_super_admin() {
        query = query.filter(ServiceAccount::may_act_as_super_admin.eq(false));
    }
    if let Some(term) = filter.search.as_deref().map(str::trim).filter(|term| !term.is_empty()) {
        query = query.filter(ServiceAccount::name.contains(term) | ServiceAccount::description.contains(term));
    }
    if let Some(status) = filter.status {
        query = query.filter(ServiceAccount::is_active.eq(status == ServiceAccountStatus::Active));
    }

    let (sort, direction) = filter.sorting();
    query = match sort {
        ServiceAccountSort::Name => query.order_by(direction.order(ServiceAccount::name)),
        ServiceAccountSort::Created => query.order_by(direction.order(ServiceAccount::created_at)),
    };

    query
        .order_by(direction.order(ServiceAccount::id))
        .paginate(PER_PAGE)
        .page(filter.page)
        .await
}

/// Sets up the account for `me`, who may hand out only what they hold, all or nothing, and only a super admin lets
/// it act as one. `created_by` is the user who set it up, if a user did.
pub async fn create(
    me: &impl HasPermissions,
    through: Through<'_>,
    created_by: Option<i64>,
    input: NewServiceAccount,
) -> laravel::Result<ServiceAccount> {
    ensure_name_free(&input.name, None).await?;
    if input.may_act_as_super_admin && !me.is_super_admin() {
        invalid!(may_act_as_super_admin => lang::get!("Only a super admin can change this."));
    }
    let roles = chosen_roles(input.roles).await?;
    let permissions = chosen_permissions(input.permissions).await?;
    // Refused before the password, so access beyond one's own costs no bcrypt, and checked once more under the lock.
    ensure_may_grant(me, &roles, &permissions).await?;
    if input.may_act_as_super_admin || !roles.is_empty() || !permissions.is_empty() {
        through.confirm_access_change()?;
    }

    Box::pin(db::transaction(async |_| {
        ensure_may_grant(me, &roles, &permissions).await?;

        let account = create!(ServiceAccount {
            name: input.name,
            description: input.description.filter(|text| !text.trim().is_empty()),
            is_active: input.is_active.present().copied().unwrap_or(true),
            may_act_as_super_admin: input.may_act_as_super_admin,
            created_by,
        })
        .await?;

        account.sync_access(&roles, &permissions).await?;

        Ok(account)
    }))
    .await
    .or_else(name_taken_meanwhile)
}

/// What `me` reads once `account` is set up: to make a token next only where the account's page offers one.
pub async fn created_notice(me: &impl McpHolder<Area = Area>, account: &ServiceAccount) -> laravel::Result<Text> {
    let token_offered =
        McpSettings::current().await?.is_enabled() && me.may_use_mcp().await? && !offered_to(account).await?.is_empty();

    Ok(if token_offered {
        text!("Service account created. Now create a token.")
    } else {
        text!("Service account created.")
    })
}

/// Saves `changes` to `account` for `me`, in the transaction that [holds](hold) it.
pub async fn update(
    me: &impl HasPermissions,
    through: Through<'_>,
    account: &mut ServiceAccount,
    changes: ChangedServiceAccount,
) -> laravel::Result<()> {
    let is_active = changes.is_active.present().copied().unwrap_or(account.is_active);
    // Switched off by its own token, nothing could switch it on but a person.
    if is_same_holder(me, account) && !is_active {
        invalid!(is_active => lang::get!("You cannot deactivate yourself."));
    }
    ensure_name_free(&changes.name, Some(account.id)).await?;
    let may_act_as_super_admin = changes
        .may_act_as_super_admin
        .present()
        .copied()
        .unwrap_or(account.may_act_as_super_admin);
    if may_act_as_super_admin != account.may_act_as_super_admin && !me.is_super_admin() {
        invalid!(may_act_as_super_admin => lang::get!("Only a super admin can change this."));
    }
    let roles = match changes.roles {
        Sometimes::Present(ids) => Some(chosen_roles(ids).await?),
        Sometimes::Missing => None,
    };
    let permissions = match changes.permissions {
        Sometimes::Present(names) => Some(chosen_permissions(names).await?),
        Sometimes::Missing => None,
    };
    let description = match changes.description {
        Sometimes::Present(description) => description.filter(|text| !text.trim().is_empty()),
        Sometimes::Missing => account.description.clone(),
    };
    // Refused before the password, so access beyond one's own costs no bcrypt; the roles and the holder stay held.
    ensure_may_grant_sent(me, account, roles.as_deref(), permissions.as_deref()).await?;
    if may_act_as_super_admin != account.may_act_as_super_admin
        || changes_access(account, roles.as_deref(), permissions.as_deref()).await?
    {
        through.confirm_access_change()?;
    }

    update!(account {
        name: changes.name,
        description,
        is_active,
        may_act_as_super_admin,
    })
    .await
    .or_else(name_taken_meanwhile)?;

    sync_sent(account, roles.as_deref(), permissions.as_deref()).await
}

/// Deletes the account, in the transaction that [holds](hold) it.
///
/// Its tokens and the OAuth clients acting for it go along, which no foreign key takes; its roles and permissions go
/// with it, and the log keeps its name.
pub async fn delete(account: ServiceAccount) -> laravel::Result<()> {
    account.forget_token_holder().await?;
    account.delete().await?;

    Ok(())
}

/// Decides whether `me` may [change](ServiceAccountPolicy::changing) `account`, on its row held until the transaction
/// ends and read anew: an account deleted meanwhile answers `404`.
///
/// Every change of the account, of its tokens and of its OAuth clients starts its transaction with this, before it
/// reads its input, so all of them hold the account before anything else and take turns there. Neither tokens nor
/// clients have a foreign key to the account: without it, one made while the account goes would outlive it, and
/// removing a client, which holds the client before its token, would wait for the deletion, which holds the token
/// before the client, while it waits for the removal. The decision comes only here, on the row as it stands: the
/// permissions of each holder are read once per request, so a check before the lock would answer this one too.
pub async fn hold(me: &impl HasPermissions, account: &ServiceAccount) -> laravel::Result<ServiceAccount> {
    let held = ServiceAccount::query()
        .filter(ServiceAccount::id.eq(account.id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ServiceAccountPolicy::changing(me, &held).await?.authorize()?;

    Ok(held)
}

/// What was done to a service account in the browser, by the name its MCP log shows it under: the name of the tool that
/// does the same, so a log filtered by that tool finds both ways.
///
/// Changes only the browser makes have names of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    Updated,
    Deleted,
    TokenCreated,
    TokenDeleted,
    #[cfg(feature = "oauth")]
    ClientCreated,
    #[cfg(feature = "oauth")]
    ClientDeleted,
    #[cfg(feature = "oauth")]
    ClientSecretRotated,
}

impl Change {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Created => "service_accounts_create",
            Self::Updated => "service_accounts_update",
            Self::Deleted => "service_accounts_delete",
            Self::TokenCreated => "service_account_tokens_create",
            Self::TokenDeleted => "service_account_tokens_delete",
            #[cfg(feature = "oauth")]
            Self::ClientCreated => "service_account_clients_create",
            #[cfg(feature = "oauth")]
            Self::ClientDeleted => "service_account_clients_delete",
            #[cfg(feature = "oauth")]
            Self::ClientSecretRotated => "service_account_clients_rotate_secret",
        }
    }
}

/// Notes in the account's MCP log that `admin` made `change` in the browser. Call it in the transaction that makes the
/// change, so the log never names one that didn't happen.
pub async fn record(
    admin: &User,
    account: &ServiceAccount,
    change: Change,
    arguments: serde_json::Value,
) -> laravel::Result<()> {
    record_from_browser(admin, account, change.name(), arguments).await
}

/// `account`'s client `client_id` as it stands, read in the transaction that [holds](hold) the account.
///
/// One removed meanwhile answers `404`, so a second removal at the same moment neither succeeds nor is logged, and
/// someone else's client answers as one that doesn't exist.
#[cfg(feature = "oauth")]
pub async fn client_of(account: &ServiceAccount, client_id: &str) -> laravel::Result<Client> {
    let client = Client::query()
        .filter(Client::client_id.eq(client_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    laravel::abort_unless(client.is_acting_for(account), 404)?;

    Ok(client)
}

/// `account`'s token `id` as it stands, read in the transaction that [holds](hold) the account.
///
/// One revoked meanwhile answers `404`, so a second revocation at the same moment neither succeeds nor is logged, and
/// someone else's token answers as one that doesn't exist.
pub async fn token_of(account: &ServiceAccount, id: i64) -> laravel::Result<ApiToken> {
    let token = ApiToken::query()
        .filter(ApiToken::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    laravel::abort_unless(token.is_held_by(account), 404)?;

    Ok(token)
}

async fn ensure_name_free(name: &str, except: Option<i64>) -> laravel::Result<()> {
    let mut others = ServiceAccount::query().filter(ServiceAccount::name.eq(name));
    if let Some(id) = except {
        others = others.filter(ServiceAccount::id.ne(id));
    }

    if others.exists().await? {
        invalid!(name => lang::get!("A service account with this name already exists."));
    }

    Ok(())
}

/// Whether the roles or direct permissions chosen differ from what `holder` holds now; left out, they stay.
async fn changes_access(
    holder: &impl HasPermissions,
    roles: Option<&[Role]>,
    permissions: Option<&[Permission]>,
) -> laravel::Result<bool> {
    if let Some(roles) = roles {
        let mut chosen: Vec<i64> = roles.iter().map(|role| role.id).collect();
        let mut held: Vec<i64> = holder.roles().await?.iter().map(|role| role.id).collect();
        chosen.sort_unstable();
        held.sort_unstable();
        if chosen != held {
            return Ok(true);
        }
    }
    if let Some(permissions) = permissions {
        let chosen: BTreeSet<Permission> = permissions.iter().copied().collect();
        return Ok(chosen != holder.direct_permissions().await?);
    }

    Ok(false)
}

/// Two saves at once both find the name free; the unique index refuses the later one, which so gets the same answer
/// as when it had come second.
fn name_taken_meanwhile<T>(error: laravel::Error) -> laravel::Result<T> {
    if db::is_unique_violation(&error) {
        invalid!(name => lang::get!("A service account with this name already exists."));
    }

    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A new status stops this match from compiling until it is listed in `ALL` too.
    #[test]
    fn every_status_is_offered() {
        let offered = |status| match status {
            ServiceAccountStatus::Active | ServiceAccountStatus::Inactive => {
                ServiceAccountStatus::ALL.contains(&status)
            }
        };

        assert!(
            [ServiceAccountStatus::Active, ServiceAccountStatus::Inactive]
                .into_iter()
                .all(offered)
        );
    }
}
