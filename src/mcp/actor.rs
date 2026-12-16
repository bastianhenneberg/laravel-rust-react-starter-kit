use laravel::auth::Access;
use laravel::feature;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{Ability, HasApiTokens};
use laravel_rust_mcp_access::{McpHolder, Notice, Reach};
use laravel_rust_permissions::{HasPermissions, HolderTables};

use super::Area;
use crate::models::{ServiceAccount, ServiceAccountPolicy, User, UserPolicy};

/// Whom a token acts as: a user, or a service account. The tools check what it may do through the same rules as
/// the pages, which take any holder of permissions.
#[derive(Clone, Debug)]
pub enum Actor {
    User(Box<User>),
    Service(ServiceAccount),
}

impl Actor {
    /// The user, for what only a user has, such as a profile or an inbox. A service account is refused.
    pub fn user(&self) -> laravel::Result<&User> {
        match self {
            Actor::User(user) => Ok(user),
            Actor::Service(_) => Err(laravel::abort(403)),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Actor::User(user) => &user.name,
            Actor::Service(account) => &account.name,
        }
    }

    /// Whether `me` may change it, such as end its tokens, by the rules of its kind.
    pub async fn changeable_by(&self, me: &impl HasPermissions) -> laravel::Result<Access> {
        match self {
            Actor::User(user) => UserPolicy::changing(me, user).await,
            Actor::Service(account) => ServiceAccountPolicy::changing(me, account).await,
        }
    }
}

/// An [`Actor`] as one call may act, which [`acting`](super::acting) narrows by the token: it answers whether it is a
/// super admin for this call, and leaves the loaded account as it is, so nothing narrowed is ever saved.
#[derive(Clone, Copy, Debug)]
pub struct Acting<'a> {
    pub(super) actor: &'a Actor,
    pub(super) as_super_admin: bool,
}

impl Acting<'_> {
    /// Who acts, for who they are, such as their id. Whether they are a super admin, ask this instead.
    pub fn holder(&self) -> &Actor {
        self.actor
    }
}

impl HasPermissions for Acting<'_> {
    fn holder_tables(&self) -> HolderTables {
        self.actor.holder_tables()
    }

    fn permission_holder_id(&self) -> i64 {
        self.actor.permission_holder_id()
    }

    fn is_super_admin(&self) -> bool {
        self.as_super_admin
    }
}

impl HasPermissions for Actor {
    fn holder_tables(&self) -> HolderTables {
        match self {
            Actor::User(user) => user.holder_tables(),
            Actor::Service(account) => account.holder_tables(),
        }
    }

    fn permission_holder_id(&self) -> i64 {
        match self {
            Actor::User(user) => user.permission_holder_id(),
            Actor::Service(account) => account.permission_holder_id(),
        }
    }

    fn is_super_admin(&self) -> bool {
        match self {
            Actor::User(user) => HasPermissions::is_super_admin(&**user),
            Actor::Service(account) => HasPermissions::is_super_admin(account),
        }
    }
}

impl HasApiTokens for Actor {
    type Key = i64;

    async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        // Asked only once a token works: from here on the request reads the switches, the API tokens' own among them,
        // all with one query. Earlier, a request without a valid token would store their defaults.
        feature::all().await?;

        if let Some(user) = User::find_token_holder(kind, id).await? {
            return Ok(Some(Actor::User(Box::new(user))));
        }

        Ok(ServiceAccount::find_token_holder(kind, id).await?.map(Actor::Service))
    }

    fn holder_kind(&self) -> &'static str {
        match self {
            Actor::User(user) => user.holder_kind(),
            Actor::Service(account) => account.holder_kind(),
        }
    }

    fn token_holder_id(&self) -> i64 {
        match self {
            Actor::User(user) => user.token_holder_id(),
            Actor::Service(account) => account.token_holder_id(),
        }
    }

    async fn may_use_tokens(&self) -> laravel::Result<bool> {
        match self {
            Actor::User(user) => user.may_use_tokens().await,
            Actor::Service(account) => account.may_use_tokens().await,
        }
    }

    async fn tokens_valid_since(&self) -> laravel::Result<Option<Timestamp>> {
        match self {
            Actor::User(user) => user.tokens_valid_since().await,
            Actor::Service(account) => account.tokens_valid_since().await,
        }
    }

    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        match self {
            Actor::User(user) => user.may_grant(ability).await,
            Actor::Service(account) => account.may_grant(ability).await,
        }
    }
}

impl McpHolder for Actor {
    type Area = Area;

    fn holder_name(&self) -> String {
        match self {
            Actor::User(user) => user.holder_name(),
            Actor::Service(account) => account.holder_name(),
        }
    }

    async fn may_use_mcp(&self) -> laravel::Result<bool> {
        match self {
            Actor::User(user) => user.may_use_mcp().await,
            Actor::Service(account) => account.may_use_mcp().await,
        }
    }

    async fn may_reach(&self, area: Area, reach: Reach<'_>) -> laravel::Result<bool> {
        match self {
            Actor::User(user) => user.may_reach(area, reach).await,
            Actor::Service(account) => account.may_reach(area, reach).await,
        }
    }

    async fn speaking<T>(&self, work: impl Future<Output = T> + Send) -> T {
        match self {
            Actor::User(user) => user.speaking(work).await,
            Actor::Service(account) => account.speaking(work).await,
        }
    }

    fn translate(&self, notice: Notice) -> String {
        match self {
            Actor::User(user) => user.translate(notice),
            Actor::Service(account) => account.translate(notice),
        }
    }

    fn translate_errors(&self, errors: InvalidInput) -> InvalidInput {
        match self {
            Actor::User(user) => user.translate_errors(errors),
            Actor::Service(account) => account.translate_errors(errors),
        }
    }
}
