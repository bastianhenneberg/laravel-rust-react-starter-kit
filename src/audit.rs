//! The audit log here: what it watches, who may read it, and who acts through MCP.
//!
//! Whoever holds `audit.view` reads it, super admins always. The other super admins' entries stay out of sight of
//! those the user list hides them from, and a token reads nothing of an area it doesn't reach.

#[cfg(feature = "mcp")]
use std::sync::Arc;

use laravel::lang;
#[cfg(feature = "mcp")]
use laravel_rust_audit::mcp::{AuditHolder, CalledBy, Kind};
use laravel_rust_audit::{
    Action, AuditServiceProvider, AuditTerm, AuditViewer, Auditable, Audited, SecretNames, Subject, audit,
};
use laravel_rust_localization::{Locale, PrefersLocale, in_locale_of};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{AreaState, McpArea, Tool};
use laravel_rust_permissions::{HasPermissions, PermissionGroup};
use laravel_rust_support::{Text, text};
use serde::Serialize;

use crate::features::Theme;
#[cfg(feature = "mcp")]
use crate::mcp::{Actor, Area};
#[cfg(feature = "notes")]
use crate::models::Note;
#[cfg(feature = "mcp")]
use crate::models::ServiceAccount;
use crate::models::{User, sees_super_admins};
use crate::modules::Module;
use crate::permissions::{self, VIEW_AUDIT};

mod packages;

/// A module was switched on or off for the whole installation.
pub const MODULE_SWITCHED: Action = Action::new("modules.switched");
/// The installation's color scheme was changed.
pub const THEME_CHOSEN: Action = Action::new("theme.chosen");
/// The developer tools were shown or hidden for the super admins.
pub const DEVTOOLS_SWITCHED: Action = Action::new("devtools.switched");
/// The monitor's recording was switched on or off for every server.
#[cfg(feature = "monitor")]
pub const MONITORING_SWITCHED: Action = Action::new("monitoring.switched");
/// The monitor stopped watching a sign of life, such as of a task the schedule no longer has.
#[cfg(feature = "monitor")]
pub const HEARTBEAT_FORGOTTEN: Action = Action::new("monitoring.heartbeat_forgotten");
/// MCP as a whole or one of its areas was switched.
#[cfg(feature = "mcp")]
pub const MCP_SWITCHED: Action = Action::new("mcp_access.switched");
/// An account was issued a token for MCP clients.
#[cfg(feature = "mcp")]
pub const TOKEN_ISSUED: Action = Action::new("mcp_tokens.issued");
/// Tokens of an account were revoked.
#[cfg(feature = "mcp")]
pub const TOKENS_REVOKED: Action = Action::new("mcp_tokens.revoked");
/// An agent was connected to an account in the browser, or a service account's client got its first token.
#[cfg(feature = "oauth")]
pub const AGENT_CONNECTED: Action = Action::new("mcp_agents.connected");
/// An agent lost the access an account gave it.
#[cfg(feature = "oauth")]
pub const AGENT_DISCONNECTED: Action = Action::new("mcp_agents.disconnected");
/// A service account got a client that gets tokens with its secret.
#[cfg(feature = "oauth")]
pub const CLIENT_CREATED: Action = Action::new("oauth_clients.created");
/// A service account's client got a new secret.
#[cfg(feature = "oauth")]
pub const CLIENT_SECRET_ROTATED: Action = Action::new("oauth_clients.secret_rotated");
/// A service account's client was deleted.
#[cfg(feature = "oauth")]
pub const CLIENT_DELETED: Action = Action::new("oauth_clients.deleted");
/// The installation's sign-in settings were changed.
pub const SIGN_IN_SETTINGS_CHANGED: Action = Action::new("sign_in.settings_changed");
/// A manager or the console reset the second factor of an account whose owner lost it.
pub const SECOND_FACTOR_RESET: Action = Action::new("sign_in.second_factor_reset");
/// The console ended the sessions of an account, or of every account, or an account signed out everywhere else and
/// ended its agents' access too.
pub const SESSIONS_ENDED: Action = Action::new("sign_in.sessions_ended");
/// A manager mailed an account the link to its first password.
pub const FIRST_PASSWORD_LINK_SENT: Action = Action::new("sign_in.first_password_link_sent");
/// The console showed the link to an account's first password.
pub const FIRST_PASSWORD_LINK_SHOWN: Action = Action::new("sign_in.first_password_link_shown");

/// An administrator ran into the address of an account hidden from them, while creating or changing an account.
pub const HIDDEN_ADDRESS_TRIED: Action = Action::new("users.hidden_address_tried");

/// The actions the application writes itself, next to the package's own.
pub const ACTIONS: &[Action] = &[
    MODULE_SWITCHED,
    HIDDEN_ADDRESS_TRIED,
    THEME_CHOSEN,
    DEVTOOLS_SWITCHED,
    #[cfg(feature = "monitor")]
    MONITORING_SWITCHED,
    #[cfg(feature = "monitor")]
    HEARTBEAT_FORGOTTEN,
    #[cfg(feature = "mcp")]
    MCP_SWITCHED,
    #[cfg(feature = "mcp")]
    TOKEN_ISSUED,
    #[cfg(feature = "mcp")]
    TOKENS_REVOKED,
    #[cfg(feature = "oauth")]
    AGENT_CONNECTED,
    #[cfg(feature = "oauth")]
    AGENT_DISCONNECTED,
    #[cfg(feature = "oauth")]
    CLIENT_CREATED,
    #[cfg(feature = "oauth")]
    CLIENT_SECRET_ROTATED,
    #[cfg(feature = "oauth")]
    CLIENT_DELETED,
    SIGN_IN_SETTINGS_CHANGED,
    SECOND_FACTOR_RESET,
    SESSIONS_ENDED,
    FIRST_PASSWORD_LINK_SENT,
    FIRST_PASSWORD_LINK_SHOWN,
];

pub fn provider() -> AuditServiceProvider<User> {
    let provider = AuditServiceProvider::<User>::new().audit::<User>();
    #[cfg(feature = "mcp")]
    let provider = provider.audit::<ServiceAccount>();
    #[cfg(feature = "notes")]
    let provider = provider.audit::<Note>();

    #[cfg(feature = "tenancy")]
    let provider = provider.actions(&crate::tenancy::actions());

    provider
        .actions(ACTIONS)
        // How many sessions ended is a number, not a session's secret.
        .secret_names(SecretNames::default().except(["ended_sessions"]))
}

// Columns that change on every sign-in, such as the remembered device or the language the browser asked for, stay out:
// they would bury the changes someone made. The second factor lives in the authentication package's own table.
impl Auditable for User {
    fn audit_label(&self) -> String {
        self.name.clone()
    }

    fn audited() -> Audited<Self> {
        Audited::columns()
            .column(User::name)
            .column(User::email)
            .column(User::email_verified_at)
            .column(User::pending_email)
            .column(User::is_active)
            .column(User::is_super_admin)
            .column(User::locale)
            .column(User::appearance)
            .column(User::avatar)
            .masked(User::password)
    }
}

#[cfg(feature = "notes")]
impl Auditable for Note {
    fn audit_label(&self) -> String {
        self.title.clone()
    }

    fn audited() -> Audited<Self> {
        Audited::columns()
            .column(Note::title)
            .column(Note::body)
            .column(Note::created_by)
    }
}

#[cfg(feature = "mcp")]
impl Auditable for ServiceAccount {
    fn audit_label(&self) -> String {
        self.name.clone()
    }

    fn audited() -> Audited<Self> {
        Audited::columns()
            .column(ServiceAccount::name)
            .column(ServiceAccount::description)
            .column(ServiceAccount::is_active)
            .column(ServiceAccount::may_act_as_super_admin)
            .column(ServiceAccount::created_by)
    }
}

impl AuditViewer for User {
    async fn may_read_audit(&self) -> laravel::Result<bool> {
        Ok(self.is_active && self.has_permission(&VIEW_AUDIT).await?)
    }

    /// The other super admins, for a reader the user list hides them from, by the same rule: everyone but a super
    /// admin.
    async fn hidden_in_audit(&self) -> laravel::Result<Vec<Subject>> {
        if sees_super_admins(self) {
            return Ok(Vec::new());
        }

        other_super_admins(self).await
    }

    fn translate(&self, term: AuditTerm<'_>) -> String {
        translate(term)
    }
}

/// A service account reads nothing: the log names people, and only a person holds `audit.view` here.
#[cfg(feature = "mcp")]
impl AuditHolder for Actor {
    type Viewer = User;

    fn audit_viewer(&self) -> Option<&User> {
        match self {
            Actor::User(user) => Some(user),
            Actor::Service(_) => None,
        }
    }

    /// The other super admins, for a super admin whose token lacks the area `super_admin`, as the user list hides
    /// them there. Whom the person doesn't see the log leaves out anyway.
    async fn hidden_through(&self, called_by: CalledBy<'_>) -> laravel::Result<Vec<Subject>> {
        match self {
            Actor::User(user) if sees_super_admins(user.as_ref()) && !reaches(called_by, Area::SuperAdmin) => {
                other_super_admins(user).await
            }
            Actor::User(_) | Actor::Service(_) => Ok(Vec::new()),
        }
    }

    /// What belongs to an area the call doesn't reach. Accounts belong to none: the log is about who changed what,
    /// and leaving out an account leaves out all it did too.
    fn hidden_kinds_through(&self, called_by: CalledBy<'_>) -> Vec<Kind> {
        kinds_of_areas()
            .into_iter()
            .filter(|(_, area)| !reaches(called_by, *area))
            .map(|(kind, _)| kind)
            .collect()
    }

    fn describe(&self, term: AuditTerm<'_>) -> String {
        translate(term)
    }
}

/// Whether the call may show what belongs to `area`: a token given it does. An agent holds no abilities and sees as
/// little as a token without the area.
#[cfg(feature = "mcp")]
fn reaches(called_by: CalledBy<'_>, area: Area) -> bool {
    match called_by {
        CalledBy::Token(token) => token.can(area.ability()),
        CalledBy::Agent(_) => false,
    }
}

/// The kinds of the log's subjects that belong to an area of their own, with that area.
#[cfg(feature = "mcp")]
fn kinds_of_areas() -> Vec<(Kind, Area)> {
    vec![
        (Kind::named("role"), Area::Roles),
        (Kind::of::<ServiceAccount>(), Area::ServiceAccounts),
        #[cfg(feature = "notes")]
        (Kind::of::<Note>(), Area::Notes),
        #[cfg(feature = "tenancy")]
        (Kind::named("tenant"), Area::Tenants),
        (Kind::named("module"), Area::SuperAdmin),
        (Kind::named("feature"), Area::SuperAdmin),
        (Kind::named("monitor_heartbeat"), Area::SuperAdmin),
    ]
}

async fn other_super_admins(me: &User) -> laravel::Result<Vec<Subject>> {
    let others = User::query()
        .filter(User::is_super_admin.eq(true) & User::id.ne(me.id))
        .get()
        .await?;

    Ok(others.iter().map(Subject::of).collect())
}

fn translate(term: AuditTerm<'_>) -> String {
    match term {
        AuditTerm::Value { kind, field, value } => match value_text(kind, field, value) {
            Some(text) => lang::get!(text),
            None => term.translated(),
        },
        // Named alike and meaning something else, so the name can't be the key of the text.
        AuditTerm::Field {
            kind: "feature",
            field: "active",
        } => lang::get!("Status"),
        AuditTerm::Field {
            kind: "note",
            field: "created_by",
        } => lang::get!("Written by"),
        AuditTerm::Field {
            kind: "tenant",
            field: "notes",
        } => lang::get!("Notes module"),
        AuditTerm::Field {
            kind: "user",
            field: "email",
        } => lang::get!("Email address"),
        AuditTerm::Field { kind: "feature", field } if let Some(provider) = field.strip_prefix(SOCIAL) => {
            lang::get!("Sign-in with :provider", provider = provider_name(provider))
        }
        _ => term.translated(),
    }
}

/// What the log calls the setting of each provider people may sign in with, before the provider's own name.
pub(crate) const SOCIAL: &str = "social_";

/// What people call `provider`; one the application added keeps the name it was added under.
fn provider_name(provider: &str) -> &str {
    match provider {
        "google" => "Google",
        "github" => "GitHub",
        "microsoft" => "Microsoft",
        _ => provider,
    }
}

/// The English of a value an entry stores by its name, such as a permission, a theme or the choice of a setting.
/// Stored as names, they read in each reader's language, and as the words are today.
fn value_text(kind: &str, field: &str, value: &str) -> Option<&'static str> {
    match field {
        "theme" => serde_json::from_value::<Theme>(serde_json::Value::from(value))
            .ok()
            .map(Theme::label),
        "permissions" | "direct_permissions" => permissions::declared()
            .groups()
            .iter()
            .flat_map(PermissionGroup::permissions)
            .find(|permission| permission.name() == value)
            .map(|permission| permission.label().english()),
        #[cfg(feature = "mcp")]
        "mcp_access_areas" | "mcp_agent_areas" => Area::ALL
            .iter()
            .find(|area| area.name() == value)
            .map(|area| area.ability().label().english()),
        #[cfg(feature = "mcp")]
        area if area.starts_with("area_") => serde_json::from_value::<AreaState>(serde_json::Value::from(value))
            .ok()
            .and_then(area_state_label),
        _ => choice_text(kind, field, value),
    }
}

/// The English of one of the few values a column has.
fn choice_text(kind: &str, field: &str, value: &str) -> Option<&'static str> {
    Some(match (kind, field, value) {
        ("feature", "two_factor", "off") => "Nobody can set one up",
        ("feature", "two_factor", "optional") => "Everyone may set one up",
        ("feature", "two_factor", "required") => "Everyone must set one up",
        ("feature", "magic_link", "off") => "Nobody",
        ("feature", "magic_link", "with_second_factor") => "Accounts with a second factor",
        ("feature", "magic_link", "everyone") => "Every account",
        ("feature", setting, "off") if setting.starts_with(SOCIAL) => "Nobody",
        ("feature", setting, "with_second_factor") if setting.starts_with(SOCIAL) => {
            "The second factor is still asked for"
        }
        ("feature", setting, "trusted") if setting.starts_with(SOCIAL) => "Trusted: the second factor isn't asked for",
        (_, "mcp_access_may_write" | "mcp_agent_may_write", "yes") => "Yes",
        (_, "mcp_access_may_write" | "mcp_agent_may_write", "no") => "No",
        (_, "mcp_agent_ended_because", "revoked") => "disconnected by hand",
        (_, "mcp_agent_ended_because", "client_asked") => "the agent asked for it",
        (_, "mcp_agent_ended_because", "token_revoked") => "its token was revoked",
        (_, "mcp_agent_ended_because", "reused") => "a code or refresh token came twice",
        (_, "mcp_agent_ended_because", "client_removed") => "the client was removed",
        (_, "mcp_agent_ended_because", "secret_rotated") => "the client got a new secret",
        (_, "mcp_agent_ended_because", "holder_deleted") => "the account was deleted",
        (_, "mcp_agent_ended_because", "credentials_changed") => "the password or sign-in changed since",
        ("monitor_heartbeat", "kind", "scheduler") => "Scheduler",
        ("monitor_heartbeat", "kind", "queue") => "Queue",
        ("monitor_heartbeat", "kind", "task") => "Scheduled task",
        ("tenant", "status", "active") => "Active",
        ("tenant", "status", "suspended") => "Suspended",
        ("tenant", "status", "provisioning") => "Being made",
        ("tenant", "status", "deleting") => "Being deleted",
        // A module of a tenant.
        ("tenant", _, "on") => "On",
        ("tenant", _, "off") => "Off",
        _ => return None,
    })
}

#[cfg(feature = "mcp")]
/// The label of a state this app names; a state a later version of the package adds shows as it was stored.
fn area_state_label(state: AreaState) -> Option<&'static str> {
    match state {
        AreaState::On => Some("On"),
        AreaState::ReadOnly => Some("Read only"),
        AreaState::Off => Some("Off"),
        _ => None,
    }
}

/// Writes that whoever acts ran into the address of an account hidden from them: which account it was stays out, as
/// the log's readers may not see it either.
pub async fn hidden_address_tried() -> laravel::Result<()> {
    audit(HIDDEN_ADDRESS_TRIED)
        .on(Subject::named("address", "hidden").labeled(in_installation_language(text!("hidden account")).await))
        .await
}

/// Writes that `module` was switched on or off, named in the installation's language.
pub async fn module_switched(module: &Module, enabled: bool) -> laravel::Result<()> {
    let title = in_installation_language(module.title).await;
    audit(MODULE_SWITCHED)
        .on(Subject::named("module", module.name).labeled(title))
        .changed("enabled", !enabled, enabled)
        .await
}

/// Writes that the setting stored as `feature` went from `was` to `now`, under `field`, named by its `title` in the
/// installation's language.
pub async fn setting_changed(
    action: Action,
    feature: &str,
    title: Text,
    field: &str,
    was: impl Serialize,
    now: impl Serialize,
) -> laravel::Result<()> {
    audit(action)
        .on(Subject::named("feature", feature).labeled(in_installation_language(title).await))
        .changed(field, was, now)
        .await
}

/// `text` in the installation's language: an entry keeps the name a record had then, the same for every reader,
/// whatever language the one who changed it spoke.
async fn in_installation_language(text: Text) -> String {
    in_locale_of(&Installation, async { lang::get!(text.english()) }).await
}

/// Prefers no language, so what is written on its behalf comes in the installation's own.
struct Installation;

impl PrefersLocale for Installation {
    fn preferred_locale(&self) -> Option<Locale> {
        None
    }
}

/// The log's tools for MCP clients, in their own area.
#[cfg(feature = "mcp")]
pub fn tools() -> Vec<Arc<dyn Tool<Actor>>> {
    laravel_rust_audit::mcp::tools::<Actor>(Area::Audit)
}
