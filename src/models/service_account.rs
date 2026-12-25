use laravel::auth::{Access, policy};
use laravel::lang;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel_rust_permissions::{HasPermissions, HolderTables, may_change};

use crate::models::User;

/// What tokens and log entries call a service account's kind of holder.
pub const SERVICE_ACCOUNT: &str = "service_account";

/// Where service accounts keep their roles and permissions, beside users' own tables.
pub const SERVICE_ACCOUNT_TABLES: HolderTables = HolderTables {
    roles: "service_account_roles",
    permissions: "service_account_permissions",
    key: "service_account_id",
};

/// An account that works only through MCP tokens, such as an import or a monitor: no password, no sign-in in the
/// browser, not among the users. It holds roles and permissions as a user does.
#[model]
pub struct ServiceAccount {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    #[default]
    pub is_active: bool,
    /// Only a super admin sets it. Even then a token acts as a super admin only when its `super_admin` area was
    /// ticked, as a user's token does.
    #[default]
    pub may_act_as_super_admin: bool,
    /// Who set it up, while their account exists.
    pub created_by: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl HasPermissions for ServiceAccount {
    fn holder_tables(&self) -> HolderTables {
        SERVICE_ACCOUNT_TABLES
    }

    fn permission_holder_id(&self) -> i64 {
        self.id
    }

    // So that only a super admin changes an account that may act as one, as for users.
    fn is_super_admin(&self) -> bool {
        self.may_act_as_super_admin
    }
}

#[factory(ServiceAccount)]
pub struct ServiceAccountFactory;

impl ServiceAccountFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ServiceAccount> {
        create!(ServiceAccount {
            name: format!("{} import", fake.unique().name()),
        })
    }

    #[must_use]
    pub fn inactive(self) -> Self {
        self.state(|account, _| account.is_active(false))
    }

    #[must_use]
    pub fn acting_as_super_admin(self) -> Self {
        self.state(|account, _| account.may_act_as_super_admin(true))
    }
}

#[derive(Debug)]
pub struct ServiceAccountPolicy;

#[policy]
impl ServiceAccountPolicy {
    /// One that may act as a super admin is kept from anyone who isn't one, as super admins are: they neither
    /// reach it nor learn that it exists.
    pub fn view(me: &User, account: &ServiceAccount) -> Access {
        Self::viewing(me, account)
    }
}

impl ServiceAccountPolicy {
    pub fn viewing(me: &impl HasPermissions, account: &ServiceAccount) -> Access {
        if hidden(me, account) {
            Access::deny_as_not_found()
        } else {
            Access::allow()
        }
    }

    /// Whether `me` may rename, switch off, give or take access, issue tokens for or delete `account`: only if it holds
    /// nothing `me` lacks, as for users, so a weaker administrator can't take over a stronger account through its
    /// tokens. Shared by the pages and the MCP tools, whoever acts, and decided on the account's held row
    /// ([`hold`](crate::actions::service_accounts::hold)).
    pub async fn changing(me: &impl HasPermissions, account: &ServiceAccount) -> laravel::Result<Access> {
        if hidden(me, account) {
            return Ok(Access::deny_as_not_found());
        }

        Ok(if may_change(me, account).await? {
            Access::allow()
        } else {
            Access::deny(lang::get!(
                "This account holds permissions you don't. Only someone holding at least the same may change it."
            ))
        })
    }
}

fn hidden(me: &impl HasPermissions, account: &ServiceAccount) -> bool {
    account.may_act_as_super_admin && !me.is_super_admin()
}
