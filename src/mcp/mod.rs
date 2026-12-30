//! What MCP clients may do here: the areas a token may be limited to, who reaches them, and the tools in each.

mod actor;
#[cfg(feature = "oauth")]
mod agents;
mod identities;
#[cfg(feature = "notes")]
mod notes;
mod overview;
#[cfg(feature = "passkeys")]
mod passkeys;
mod profile;
mod roles;
mod service_accounts;
mod super_admin;
mod users;

use std::sync::Arc;

use laravel::axum::body::Body;
use laravel::axum::http::request::Parts;
use laravel::config::Config;
#[cfg(not(feature = "oauth"))]
use laravel::config::app::App;
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::Request;
use laravel::lang;
use laravel::time::Timestamp;
use laravel_rust_api_tokens::{Ability, ApiToken, HasApiTokens, USER};
use laravel_rust_audit::AuditViewer;
use laravel_rust_devtools::DevtoolsServiceProvider;
use laravel_rust_localization::{in_locale_of, number};
use laravel_rust_mcp_access::{
    Access, Called, Effect, McpAccessServiceProvider, McpArea, McpHolder, McpRequest, Notice, Reach, SwitchedOn, Tool,
    access_of,
};
use laravel_rust_permissions::HasPermissions;
use laravel_rust_support::text;
use serde_json::{Map, Value};

pub use self::actor::{Acting, Actor};
use crate::actions::mcp::Oversight;
use crate::models::{SERVICE_ACCOUNT, ServiceAccount, User, hidden_from};
use crate::permissions::{MANAGE_MCP, MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use laravel_rust_authentication::security_log::Reader;
use laravel_rust_authentication::two_factor;

/// The parts of the application a token may be limited to, each an API token ability of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Profile,
    Users,
    Roles,
    ServiceAccounts,
    /// Shows everyone's tokens and what they did, so a token for everyday work doesn't reach it unless ticked.
    Mcp,
    /// Changes the whole installation, so a token for everyday work doesn't reach it unless ticked.
    SuperAdmin,
    /// Shows who changed what, everyone's changes, so a token for everyday work doesn't reach it unless ticked. It
    /// leaves out what belongs to an area the token doesn't reach, but not the accounts and their tokens: they are who
    /// changed what, so a token without `users` or `mcp` still reads their entries.
    Audit,
    /// The example module's notes, while the module is switched on.
    #[cfg(feature = "notes")]
    Notes,
    /// Makes, suspends and deletes tenants, so a token for everyday work doesn't reach it unless ticked; only a person
    /// who looks after the tenants does, as only one may call its tools.
    #[cfg(feature = "tenancy")]
    Tenants,
}

impl McpArea for Area {
    const ALL: &'static [Self] = &[
        Area::Profile,
        Area::Users,
        Area::Roles,
        Area::ServiceAccounts,
        Area::Mcp,
        Area::SuperAdmin,
        Area::Audit,
        #[cfg(feature = "notes")]
        Area::Notes,
        #[cfg(feature = "tenancy")]
        Area::Tenants,
    ];

    fn ability(self) -> Ability {
        const PROFILE: Ability = Ability::new("profile", text!("Profile")).preselected();
        const USERS: Ability = Ability::new("users", text!("Users")).preselected();
        const ROLES: Ability = Ability::new("roles", text!("Roles")).preselected();
        const SERVICE_ACCOUNTS: Ability = Ability::new("service_accounts", text!("Service accounts")).preselected();
        const MCP: Ability = Ability::new("mcp", text!("MCP overview"));
        const SUPER_ADMIN: Ability = Ability::new("super_admin", text!("Super admin"));
        const AUDIT: Ability = Ability::new("audit", text!("Audit log"));
        #[cfg(feature = "notes")]
        const NOTES: Ability = Ability::new("notes", text!("Notes")).preselected();
        #[cfg(feature = "tenancy")]
        const TENANTS: Ability = Ability::new("tenants", text!("Tenants"));

        match self {
            Area::Profile => PROFILE,
            Area::Users => USERS,
            Area::Roles => ROLES,
            Area::ServiceAccounts => SERVICE_ACCOUNTS,
            Area::Mcp => MCP,
            Area::SuperAdmin => SUPER_ADMIN,
            Area::Audit => AUDIT,
            #[cfg(feature = "notes")]
            Area::Notes => NOTES,
            #[cfg(feature = "tenancy")]
            Area::Tenants => TENANTS,
        }
    }
}

/// What a token or an agent may be given: the areas, and to change things in them.
pub fn abilities() -> impl Iterator<Item = Ability> {
    laravel_rust_mcp_access::abilities::<Area>()
}

/// The notes are there for who holds their right, while their module is switched on, as in the browser.
#[cfg(feature = "notes")]
async fn may_keep_notes(holder: &impl HasPermissions) -> laravel::Result<bool> {
    Ok(crate::modules::notes::MODULE.is_enabled().await?
        && holder.has_permission(&crate::permissions::MANAGE_NOTES).await?)
}

/// `actor` as the token may act. Without the opt-in area `super_admin`, a super admin works as an administrator
/// would: other super admins stay out of sight and reach, and nothing is theirs to grant beyond what they hold. An
/// everyday token so carries no super powers, nor does a service account's, nor an agent, which comes without a token.
fn acting<'a>(actor: &'a Actor, request: &McpRequest) -> Acting<'a> {
    Acting {
        actor,
        as_super_admin: actor.is_super_admin()
            && request
                .token()
                .is_some_and(|token| token.can(Area::SuperAdmin.ability())),
    }
}

/// The HTTP request of an MCP call, for what notes where a change came from, such as the sign-in log.
async fn http_request(request: &McpRequest) -> laravel::Result<Request> {
    let parts = request.extract::<Parts>().await?;

    Ok(Request::from_http(laravel::axum::http::Request::from_parts(
        parts,
        Body::empty(),
    )))
}

/// A tool's arguments as clients see them, and that it takes no others. Written out rather than derived from the input
/// type: the input also reads fields a token may send but only the browser sets, such as roles, which the action
/// refuses.
fn object(schema: Value) -> Map<String, Value> {
    match schema {
        Value::Object(mut map) => {
            map.insert("additionalProperties".to_owned(), Value::Bool(false));
            map
        }
        _ => Map::new(),
    }
}

// The service accounts' tables come with MCP: a build without it creates none and leaves existing ones alone.
laravel::db::migrations!(fn migrations = "database/migrations/mcp");

/// The MCP endpoint with the application's tools, and the service accounts' tables.
///
/// The developer tools' switch is among the tools only where the developer tools run, which only the final
/// configuration tells, so this provider builds the package's from it.
#[derive(Debug)]
pub struct McpProvider;

impl McpProvider {
    fn package(config: &Config) -> McpAccessServiceProvider<Actor> {
        let package =
            McpAccessServiceProvider::new(tools(DevtoolsServiceProvider::runs_with(config))).administered_by(Oversight);
        // The application's own OAuth server, an issuer under each host it trusts as the endpoint does.
        #[cfg(feature = "oauth")]
        let package = package.authorized_here();
        #[cfg(not(feature = "oauth"))]
        let package = package.authorized_by(config.section::<App>().url.trim_end_matches('/'));
        // Each tenant's hosts as well: the tenancy package turned every other host away before this.
        #[cfg(feature = "tenancy")]
        let package = package.trust_hosts(["*"]);
        // The kit itself lets no agent in; the tests need one to see what it would reach.
        #[cfg(feature = "testing")]
        let package = package.entrance::<crate::testing::Agents>();

        package
    }
}

impl ServiceProvider for McpProvider {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        Self::package(app.config()).register(app);
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        Self::package(&laravel::config()).boot(app).await
    }
}

/// The application's tools, and, where they run, the developer tools' switch.
pub(crate) fn tools(devtools: bool) -> Vec<Arc<dyn Tool<Actor>>> {
    let mut tools: Vec<Arc<dyn Tool<Actor>>> = vec![
        Arc::new(profile::Get),
        Arc::new(profile::Rename),
        Arc::new(profile::ChooseLocale),
        Arc::new(profile::ChooseAppearance),
        Arc::new(profile::RemoveAvatar),
        Arc::new(profile::ResendEmailLink),
        Arc::new(profile::DiscardEmailChange),
        Arc::new(profile::SecurityStatus),
        #[cfg(feature = "passkeys")]
        Arc::new(passkeys::List),
        #[cfg(feature = "passkeys")]
        Arc::new(passkeys::Rename),
        Arc::new(identities::List),
        Arc::new(identities::Unlink),
        Arc::new(profile::DevicesList),
        Arc::new(profile::SecurityLogList),
        #[cfg(feature = "oauth")]
        Arc::new(agents::List),
        #[cfg(feature = "oauth")]
        Arc::new(agents::Disconnect),
        Arc::new(users::List),
        Arc::new(users::Get),
        Arc::new(users::Create),
        Arc::new(users::Update),
        Arc::new(users::Delete),
        Arc::new(users::RemoveAvatar),
        Arc::new(users::SendPasswordLink),
        Arc::new(users::SecurityLogAll),
        Arc::new(roles::List),
        Arc::new(roles::Get),
        Arc::new(roles::ListPermissions),
        Arc::new(roles::Create),
        Arc::new(roles::Update),
        Arc::new(roles::Delete),
        Arc::new(service_accounts::List),
        Arc::new(service_accounts::Get),
        Arc::new(service_accounts::Create),
        Arc::new(service_accounts::Update),
        Arc::new(service_accounts::Delete),
        #[cfg(feature = "oauth")]
        Arc::new(service_accounts::DeleteClient),
        Arc::new(overview::TokensList),
        Arc::new(overview::ActionsList),
        Arc::new(super_admin::ModulesList),
        Arc::new(super_admin::ModulesSwitch),
        Arc::new(super_admin::ThemeGet),
        Arc::new(super_admin::ThemeSet),
        Arc::new(super_admin::AuthenticationGet),
        Arc::new(super_admin::AuthenticationUpdate),
        Arc::new(super_admin::TestMailSend),
        Arc::new(super_admin::McpSettingsGet),
        #[cfg(feature = "monitor")]
        Central::tool(Arc::new(super_admin::MonitoringGet)),
        #[cfg(feature = "monitor")]
        Central::tool(Arc::new(super_admin::MonitoringSwitch)),
        #[cfg(feature = "notes")]
        Arc::new(notes::List),
        #[cfg(feature = "notes")]
        Arc::new(notes::Get),
        #[cfg(feature = "notes")]
        Arc::new(notes::Create),
        #[cfg(feature = "notes")]
        Arc::new(notes::Update),
        #[cfg(feature = "notes")]
        Arc::new(notes::Delete),
    ];
    #[cfg(feature = "monitor")]
    tools.extend(
        laravel_rust_monitor::mcp::tools::<Actor>(Area::SuperAdmin)
            .into_iter()
            .map(Central::tool),
    );
    #[cfg(feature = "tenancy")]
    tools.extend(laravel_rust_multi_tenant::mcp::tools::<Actor>(Area::Tenants));
    tools.extend(crate::audit::tools());
    if devtools {
        tools.extend([
            Central::tool(Arc::new(super_admin::DevtoolsGet)),
            Central::tool(Arc::new(super_admin::DevtoolsSwitch)),
        ]);
    }

    // Every tool names the token and its holder as who acts, for the audit log.
    laravel_rust_audit::mcp::attributed(tools)
}

/// A tool of the whole installation, there only at the application's own hosts: at a tenant's host it is missing
/// from the list, and a call answers as for a tool that doesn't exist.
struct Central(Arc<dyn Tool<Actor>>);

impl Central {
    fn tool(tool: Arc<dyn Tool<Actor>>) -> Arc<dyn Tool<Actor>> {
        Arc::new(Self(tool))
    }
}

impl Tool<Actor> for Central {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn area(&self) -> Area {
        self.0.area()
    }

    fn effect(&self) -> Effect {
        self.0.effect()
    }

    fn description(&self, actor: &Actor) -> String {
        self.0.description(actor)
    }

    fn input_schema(&self) -> Map<String, Value> {
        self.0.input_schema()
    }

    fn call<'a>(&'a self, actor: &'a Actor, arguments: Value, request: &'a McpRequest) -> Called<'a> {
        self.0.call(actor, arguments, request)
    }

    fn is_switched_on(&self) -> SwitchedOn<'_> {
        Box::pin(async move { Ok(crate::installation::is_central().await? && self.0.is_switched_on().await?) })
    }
}

impl HasApiTokens for User {
    type Key = i64;

    async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }

        User::query().find(id).await
    }

    // Issuing holds the account first, as a new password and switching it off do: one waits for the other, so no token
    // issued at that moment outlives the change.
    async fn hold_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }

        User::query().filter(User::id.eq(id)).lock_for_update().first().await
    }

    fn token_holder_id(&self) -> i64 {
        self.id
    }

    // Without this, a deactivated account's tokens would pass every guard that asks only the token, and the token
    // endpoint would still hand it new ones.
    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    // Read on every request, whatever build wrote it: a token or OAuth grant from before a new password, a reset
    // second factor or sessions ended from the console no longer works.
    fn tokens_valid_since(&self) -> impl Future<Output = laravel::Result<Option<Timestamp>>> + Send {
        std::future::ready(Ok(self.credentials_changed_at))
    }

    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        laravel_rust_mcp_access::may_grant(self, ability).await
    }
}

impl User {
    /// The tokens the user issued themselves, as their profile and their account's page list them: an agent's hourly
    /// token is not one of them. One from before the credentials last changed works no more, so it shows as ended
    /// then, whichever build left it.
    pub async fn listed_tokens(&self) -> laravel::Result<Vec<ApiToken>> {
        let since = self.credentials_changed_at;

        Ok(self
            .tokens()
            .await?
            .into_iter()
            .filter(|token| token.resource.is_none())
            .map(|mut token| {
                if let Some(since) = since
                    && token.created_at < since
                    && since < token.expires_at
                {
                    token.expires_at = since;
                }
                token
            })
            .collect())
    }
}

impl McpHolder for User {
    type Area = Area;

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    // Whatever would keep the user out of the browser keeps their tokens out too, so MCP is no way around it.
    async fn may_use_mcp(&self) -> laravel::Result<bool> {
        Ok(self.is_active
            && self.has_permission(&USE_MCP).await?
            && (!two_factor::required_for(self).await? || two_factor::has_second_factor(self.id).await?))
    }

    // A token reaches what its holder reaches, no less: its areas already narrow it.
    async fn may_reach(&self, area: Area, _reach: Reach<'_>) -> laravel::Result<bool> {
        Ok(match area {
            Area::Profile => true,
            Area::Users => self.has_permission(&MANAGE_USERS).await?,
            Area::Roles => self.has_permission(&MANAGE_ROLES).await?,
            Area::ServiceAccounts => self.has_permission(&MANAGE_SERVICE_ACCOUNTS).await?,
            Area::Mcp => self.has_permission(&MANAGE_MCP).await?,
            Area::SuperAdmin => self.is_super_admin,
            Area::Audit => self.may_read_audit().await?,
            #[cfg(feature = "notes")]
            Area::Notes => may_keep_notes(self).await?,
            #[cfg(feature = "tenancy")]
            Area::Tenants => self.is_super_admin && crate::installation::is_central().await?,
        })
    }

    async fn speaking<T>(&self, work: impl Future<Output = T> + Send) -> T {
        match &self.locale {
            Some(chosen) => in_locale_of(chosen, work).await,
            None => work.await,
        }
    }

    fn translate(&self, notice: Notice) -> String {
        translate(notice)
    }
}

impl HasApiTokens for ServiceAccount {
    type Key = i64;

    async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != SERVICE_ACCOUNT {
            return Ok(None);
        }

        ServiceAccount::query().find(id).await
    }

    // Held first, as switching it off holds it: no token is issued to an account switched off at that moment.
    async fn hold_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != SERVICE_ACCOUNT {
            return Ok(None);
        }

        ServiceAccount::query()
            .filter(ServiceAccount::id.eq(id))
            .lock_for_update()
            .first()
            .await
    }

    fn holder_kind(&self) -> &'static str {
        SERVICE_ACCOUNT
    }

    fn token_holder_id(&self) -> i64 {
        self.id
    }

    // Without this, a deactivated service account's tokens would pass every guard that asks only the token, and the
    // token endpoint would still hand it new ones.
    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    // No password, second factor or session, so nothing of its own changes: its tokens are ended by revoking them,
    // its OAuth clients by a new secret or by deleting them, and switching it off stops all of them at once.
    fn tokens_valid_since(&self) -> impl Future<Output = laravel::Result<Option<Timestamp>>> + Send {
        std::future::ready(Ok(None))
    }

    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        laravel_rust_mcp_access::may_grant(self, ability).await
    }
}

/// A service account has no language of its own: it speaks the request's, as it works through tokens only.
impl McpHolder for ServiceAccount {
    type Area = Area;

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    // No sign-in, so no second factor: switching it off is the way to stop it.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    // A service account has no profile of its own.
    // Nor does it read the audit log: the log names people, and only a person holds `audit.view`.
    // Nor does it look after the tenants: the console's tools answer only a person.
    async fn may_reach(&self, area: Area, _reach: Reach<'_>) -> laravel::Result<bool> {
        Ok(match area {
            Area::Profile | Area::Audit => false,
            #[cfg(feature = "tenancy")]
            Area::Tenants => false,
            Area::Users => self.has_permission(&MANAGE_USERS).await?,
            Area::Roles => self.has_permission(&MANAGE_ROLES).await?,
            Area::ServiceAccounts => self.has_permission(&MANAGE_SERVICE_ACCOUNTS).await?,
            Area::Mcp => self.has_permission(&MANAGE_MCP).await?,
            Area::SuperAdmin => self.may_act_as_super_admin,
            #[cfg(feature = "notes")]
            Area::Notes => may_keep_notes(self).await?,
        })
    }

    fn translate(&self, notice: Notice) -> String {
        translate(notice)
    }
}

/// The areas `token` has the abilities of, by name, as a tool tells of it.
fn areas_of(token: &ApiToken) -> Vec<&'static str> {
    Area::ALL
        .iter()
        .filter(|area| token.can(area.ability()))
        .map(|area| area.name())
        .collect()
}

/// Whether `token` may only read.
fn is_read_only(token: &ApiToken) -> bool {
    access_of(token) == Access::Read
}

fn translate(notice: Notice) -> String {
    match notice.count() {
        Some(count) => lang::choice!(
            count,
            "Too many attempts. Try again in :count second.",
            "Too many attempts. Try again in :count seconds.",
            count = number(count)
        ),
        None => lang::get!(&notice.english()),
    }
}

/// Who reads the sign-in log through this call: its account, if it is one, with what the token lets it see.
pub(super) async fn log_reader(me: &Acting<'_>) -> laravel::Result<Reader> {
    let account = match me.holder() {
        Actor::User(user) => Some(user.id),
        Actor::Service(_) => None,
    };
    let reader = if me.is_super_admin() || me.has_permission(&MANAGE_USERS).await? {
        Reader::manager(account)
    } else {
        // A service account has no entries of its own to read.
        account.map(Reader::account).ok_or_else(|| laravel::abort(404))?
    };

    // Who acted on one's own account stays unnamed too, where a super admin did.
    Ok(match hidden_from(me) {
        Some(hidden) => reader.hiding(hidden),
        None => reader,
    })
}
