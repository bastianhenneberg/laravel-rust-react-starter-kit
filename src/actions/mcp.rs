//! Everyone's MCP tokens and the log of what they did, as the administration sees them.

use std::collections::HashMap;

use laravel::db;
use laravel::lang;
use laravel::prelude::*;
use laravel_rust_api_tokens::USER;
use laravel_rust_authentication::{Sudo, sudo};
use laravel_rust_mcp_access::{
    Asking, Described, Holder, HolderIds, McpAction, McpAdministration, Origin, Revoked, Visible,
};
use laravel_rust_permissions::{HasPermissions, HolderTables, read_permissions_of};
use serde_json::json;

use crate::http::handlers::{service_accounts, users};
use crate::mcp::Actor;
use crate::models::{SERVICE_ACCOUNT, SERVICE_ACCOUNT_TABLES, ServiceAccount, User, sees_super_admins};
use crate::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS};

/// The super admins and the service accounts that may act as one, as [`hidden_from`] gives them.
#[derive(Clone, Debug, Default)]
pub struct Hidden {
    users: Vec<i64>,
    accounts: Vec<i64>,
}

impl Hidden {
    pub fn contains(&self, holder: &Holder) -> bool {
        match holder.kind.as_str() {
            USER => self.users.contains(&holder.id),
            SERVICE_ACCOUNT => self.accounts.contains(&holder.id),
            _ => false,
        }
    }
}

/// Whom nobody but a super admin learns of, nor of their tokens and actions: the super admins, and the service accounts
/// that may act as one, as super admins stay out of administrators' sight.
///
/// A service account acting as a super admin still never learns of the super admins themselves.
pub async fn hidden_from(me: &impl HasPermissions) -> laravel::Result<Hidden> {
    if sees_super_admins(me) {
        return Ok(Hidden::default());
    }
    let hidden = hidden().await?;
    if me.is_super_admin() {
        return Ok(Hidden {
            accounts: Vec::new(),
            ..hidden
        });
    }

    Ok(hidden)
}

/// [`hidden_from`] for everyone but a super admin, one query however many parts of a page ask.
#[laravel::once]
async fn hidden() -> laravel::Result<Hidden> {
    let kind = |kind: &str| [db::expr(kind.to_owned()).alias("kind")];
    let rows: Vec<(i64, String)> = db::union_all([
        super_admins().add_select(kind(USER)),
        acting_as_super_admin().add_select(kind(SERVICE_ACCOUNT)),
    ])
    .get()
    .await?;
    let mut hidden = Hidden::default();
    for (id, kind) in rows {
        if kind == USER {
            hidden.users.push(id);
        } else {
            hidden.accounts.push(id);
        }
    }

    Ok(hidden)
}

/// [`hidden_from`], asked only when one of `actions` was made in the browser and so names who made it.
pub async fn hidden_among(me: &impl HasPermissions, actions: &[McpAction]) -> laravel::Result<Hidden> {
    if actions
        .iter()
        .any(|action| matches!(action.origin(), Origin::Browser { .. }))
    {
        hidden_from(me).await
    } else {
        Ok(Hidden::default())
    }
}

/// Who made a change in the browser, as the reader may learn of them: by name, or as a super admin to anyone they are
/// [`Hidden`] from.
pub fn made_by(by: &Holder, name: &str, hidden: &Hidden) -> String {
    if hidden.contains(by) {
        lang::get!("Super admin")
    } else {
        name.to_owned()
    }
}

/// As the sign-in settings do: whoever takes over an open session can't open what a super admin closed.
fn confirmed_first(admin: &User, request: &Request) -> laravel::Result<Option<Response>> {
    if Sudo::current(request.session()?, admin).is_some() {
        return Ok(None);
    }

    sudo::required(request).map(Some)
}

/// Whose tokens and log entries `me` may learn of: everyone's but [`hidden_from`]'s, left out within the lists' own
/// query.
pub fn visible_to(me: &impl HasPermissions) -> Visible {
    if sees_super_admins(me) {
        return Visible::Everyone;
    }
    if me.is_super_admin() {
        return Visible::Except(vec![HolderIds::new(USER, super_admins())]);
    }

    Visible::Except(vec![
        HolderIds::new(USER, super_admins()),
        HolderIds::new(SERVICE_ACCOUNT, acting_as_super_admin()),
    ])
}

// Whom [`hidden_from`] names, as subqueries.

fn super_admins() -> db::Builder {
    User::query()
        .filter(User::is_super_admin.eq(true))
        .select_column(User::id)
}

fn acting_as_super_admin() -> db::Builder {
    ServiceAccount::query()
        .filter(ServiceAccount::may_act_as_super_admin.eq(true))
        .select_column(ServiceAccount::id)
}

/// The last entries of `me`'s own tokens, for their profile.
pub async fn own_actions(me: &User, limit: u64) -> laravel::Result<Vec<McpAction>> {
    McpAction::query()
        .filter(McpAction::holder_type.eq(USER))
        .filter(McpAction::holder_id.eq(me.id))
        .order_by(McpAction::created_at.desc())
        .order_by(McpAction::id.desc())
        .limit(limit)
        .get()
        .await
}

/// The users and service accounts behind these holders that are still there, in a query for each kind.
pub async fn actors_of(holders: impl IntoIterator<Item = Holder>) -> laravel::Result<HashMap<Holder, Actor>> {
    let mut users = Vec::new();
    let mut accounts = Vec::new();
    for holder in holders {
        match holder.kind.as_str() {
            USER => users.push(holder.id),
            SERVICE_ACCOUNT => accounts.push(holder.id),
            _ => {}
        }
    }

    let mut found = HashMap::new();
    if !users.is_empty() {
        for user in User::query().filter(User::id.is_in(users)).get().await? {
            found.insert(Holder::of(&user)?, Actor::User(Box::new(user)));
        }
    }
    if !accounts.is_empty() {
        for account in ServiceAccount::query()
            .filter(ServiceAccount::id.is_in(accounts))
            .get()
            .await?
        {
            found.insert(Holder::of(&account)?, Actor::Service(account));
        }
    }

    Ok(found)
}

/// What the MCP pages of the administration show whom.
///
/// Everyone's tokens but those [`hidden_from`] the person looking, each account linked where they manage its kind, and
/// revocable where they may change the account.
#[derive(Debug)]
pub struct Oversight;

impl McpAdministration for Oversight {
    type Admin = User;

    async fn may_oversee(&self, admin: &User) -> laravel::Result<bool> {
        admin.has_permission(&MANAGE_MCP).await
    }

    fn may_switch(&self, admin: &User) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(admin.is_super_admin))
    }

    fn confirm_opening(
        &self,
        admin: &User,
        request: &Request,
    ) -> impl Future<Output = laravel::Result<Option<Response>>> + Send {
        std::future::ready(confirmed_first(admin, request))
    }

    // The kinds `describe` finds.
    fn holder_kinds(&self) -> Option<Vec<&'static str>> {
        Some(vec![USER, SERVICE_ACCOUNT])
    }

    fn visible(&self, admin: &User) -> impl Future<Output = laravel::Result<Visible>> + Send {
        std::future::ready(Ok(visible_to(admin)))
    }

    async fn describe(
        &self,
        admin: &User,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> laravel::Result<HashMap<Holder, Described>> {
        // A super admin, and a service account that may act as one, stay out of sight of anyone who isn't one.
        let mut found = actors_of(holders).await?;
        found.retain(|_, owner| admin.is_super_admin || !owner.is_super_admin());
        // Whether each may be revoked asks what it holds, so all of them are read at once.
        if asking == Asking::Revoking {
            for (tables, kind) in [(HolderTables::USERS, USER), (SERVICE_ACCOUNT_TABLES, SERVICE_ACCOUNT)] {
                let ids: Vec<i64> = found
                    .keys()
                    .filter(|holder| holder.kind == kind)
                    .map(|holder| holder.id)
                    .collect();
                if !ids.is_empty() {
                    read_permissions_of(tables, &ids).await?;
                }
            }
        }

        let mut described = HashMap::new();
        for (holder, owner) in found {
            let shown = Described {
                name: owner.name().to_owned(),
                href: account_href(admin, &owner).await?,
                may_revoke: asking == Asking::Revoking && owner.changeable_by(admin).await?.allowed(),
            };
            described.insert(holder, shown);
        }

        Ok(described)
    }

    // Only whoever manages its kind of account anyway learns the name of one holding no token: otherwise counting
    // through the ids would list every account's name to someone who only manages MCP.
    async fn may_name_without_tokens(&self, admin: &User, holder: &Holder) -> laravel::Result<bool> {
        let managing = match holder.kind.as_str() {
            USER => MANAGE_USERS,
            SERVICE_ACCOUNT => MANAGE_SERVICE_ACCOUNTS,
            _ => return Ok(false),
        };

        admin.has_permission(&managing).await
    }

    fn kind_label(&self, kind: &str) -> Option<String> {
        (kind == SERVICE_ACCOUNT).then(|| lang::get!("Service account"))
    }

    async fn made_by(&self, admin: &User, holders: Vec<Holder>) -> laravel::Result<HashMap<Holder, String>> {
        let hidden = hidden_from(admin).await?;

        Ok(holders
            .into_iter()
            .filter(|by| hidden.contains(by))
            .map(|by| (by, lang::get!("Super admin")))
            .collect())
    }

    // A service account works only through its tokens, so its log tells when someone ended them.
    async fn revoked(&self, admin: &User, holder: &Holder, revoked: Revoked) -> laravel::Result<()> {
        if holder.kind != SERVICE_ACCOUNT {
            return Ok(());
        }
        let Some(account) = ServiceAccount::find(holder.id).await? else {
            return Ok(());
        };
        let arguments = match revoked {
            Revoked::Token(name) => json!({ "name": name }),
            Revoked::All(count) => json!({ "count": count }),
            _ => json!({}),
        };

        super::service_accounts::record(
            admin,
            &account,
            super::service_accounts::Change::TokenDeleted,
            arguments,
        )
        .await
    }
}

/// Where `me` sees the account behind a token or an action, if they manage accounts of its kind.
async fn account_href(me: &User, holder: &Actor) -> laravel::Result<Option<String>> {
    Ok(match holder {
        Actor::User(user) if me.has_permission(&MANAGE_USERS).await? => Some(route!(users::edit, &**user)?),
        Actor::Service(account) if me.has_permission(&MANAGE_SERVICE_ACCOUNTS).await? => {
            Some(route!(service_accounts::edit, account)?)
        }
        _ => None,
    })
}
