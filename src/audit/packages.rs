//! What the packages change in their own tables, written down from the events they dispatch: roles and what an account
//! holds, the switches for MCP, tokens issued and revoked, agents connected and disconnected, the sign-in settings and
//! what a manager or the console does to someone else's sign-in, and the signs of life the monitor no longer watches.
//! Each listener runs inside the package's transaction, so the entry is kept or undone with the change, and names
//! whoever made it, through a token too.

use std::collections::BTreeSet;

use laravel::event::{Event, listener};
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::USER;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::events::{TokenIssued, TokensRevoked};
use laravel_rust_audit::{Action, Subject, audit};
use laravel_rust_authentication::Methods;
use laravel_rust_authentication::events::{
    FirstPasswordLinkSent, FirstPasswordLinkShown, Sessions, SessionsEnded, SettingsChanged, TwoFactorReset,
};
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::events::McpSettingsChanged;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{McpArea, WRITE};
#[cfg(feature = "monitor")]
use laravel_rust_monitor::events::HeartbeatForgotten;
#[cfg(feature = "monitor")]
use laravel_rust_monitor::heartbeat::HeartbeatKind;
#[cfg(feature = "oauth")]
use laravel_rust_oauth::events::{
    AccessGranted, ClientDeleted, ClientRegistered, ClientSecretRotated, GrantRevoked, RevokedBecause,
};
use laravel_rust_permissions::events::{
    AccessChanged, DirectPermissionsChanged, RoleCreated, RoleDeleted, RoleUpdated, RolesChanged,
};
use laravel_rust_permissions::{HolderTables, Permission};
use laravel_rust_support::text;

use serde_json::json;

#[cfg(feature = "monitor")]
use super::HEARTBEAT_FORGOTTEN;
#[cfg(feature = "oauth")]
use super::{AGENT_CONNECTED, AGENT_DISCONNECTED, CLIENT_CREATED, CLIENT_DELETED, CLIENT_SECRET_ROTATED};
use super::{
    FIRST_PASSWORD_LINK_SENT, FIRST_PASSWORD_LINK_SHOWN, SECOND_FACTOR_RESET, SESSIONS_ENDED, SIGN_IN_SETTINGS_CHANGED,
    SOCIAL, in_installation_language,
};
#[cfg(feature = "mcp")]
use super::{MCP_SWITCHED, TOKEN_ISSUED, TOKENS_REVOKED};
#[cfg(feature = "mcp")]
use crate::mcp::Area;
use crate::models::User;
#[cfg(feature = "mcp")]
use crate::models::{SERVICE_ACCOUNT, SERVICE_ACCOUNT_TABLES, ServiceAccount};

#[listener(at_dispatch)]
pub async fn role_created(event: Event<RoleCreated>) -> laravel::Result<()> {
    audit(Action::CREATED)
        .on(role(event.role_id, &event.role.name))
        .changed("name", None::<&str>, &event.role.name)
        .changed("permissions", None::<Vec<&str>>, names(&event.role.permissions))
        .await
}

#[listener(at_dispatch)]
pub async fn role_updated(event: Event<RoleUpdated>) -> laravel::Result<()> {
    let (before, after) = (&event.before, &event.after);
    let mut entry = audit(Action::UPDATED).on(role(event.role_id, &after.name));
    if before.name != after.name {
        entry = entry.changed("name", &before.name, &after.name);
    }
    if before.permissions != after.permissions {
        entry = entry.changed("permissions", names(&before.permissions), names(&after.permissions));
    }

    entry.await
}

#[listener(at_dispatch)]
pub async fn role_deleted(event: Event<RoleDeleted>) -> laravel::Result<()> {
    audit(Action::DELETED)
        .on(role(event.role_id, &event.role.name))
        .changed("name", &event.role.name, None::<&str>)
        .changed("permissions", names(&event.role.permissions), None::<Vec<&str>>)
        .await
}

#[listener(at_dispatch)]
pub async fn roles_changed(event: Event<RolesChanged>) -> laravel::Result<()> {
    audit(Action::UPDATED)
        .on(holder_of(event.holder, event.holder_id).await?)
        .changed("roles", &event.before, &event.after)
        .await
}

#[listener(at_dispatch)]
pub async fn direct_permissions_changed(event: Event<DirectPermissionsChanged>) -> laravel::Result<()> {
    audit(Action::UPDATED)
        .on(holder_of(event.holder, event.holder_id).await?)
        .changed("direct_permissions", names(&event.before), names(&event.after))
        .await
}

/// Roles and direct permissions set together: one entry, with what of the two changed, as the two events above write.
#[listener(at_dispatch)]
pub async fn access_changed(event: Event<AccessChanged>) -> laravel::Result<()> {
    let mut entry = audit(Action::UPDATED).on(holder_of(event.holder, event.holder_id).await?);
    if event.roles_before != event.roles_after {
        entry = entry.changed("roles", &event.roles_before, &event.roles_after);
    }
    if event.permissions_before != event.permissions_after {
        entry = entry.changed(
            "direct_permissions",
            names(&event.permissions_before),
            names(&event.permissions_after),
        );
    }

    entry.await
}

#[cfg(feature = "mcp")]
#[listener(at_dispatch)]
pub async fn mcp_settings_changed(event: Event<McpSettingsChanged>) -> laravel::Result<()> {
    let (before, after) = (&event.before, &event.after);
    let mut entry =
        audit(MCP_SWITCHED).on(Subject::named("feature", "mcp").labeled(in_installation_language(text!("MCP")).await));
    if before.is_enabled() != after.is_enabled() {
        entry = entry.changed("active", before.is_enabled(), after.is_enabled());
    }
    for &area in Area::ALL {
        let (was, now) = (before.state(area), after.state(area));
        if was != now {
            entry = entry.changed(&format!("area_{}", area.name()), was, now);
        }
    }

    entry.await
}

#[cfg(feature = "monitor")]
#[listener(at_dispatch)]
pub async fn heartbeat_forgotten(event: Event<HeartbeatForgotten>) -> laravel::Result<()> {
    audit(HEARTBEAT_FORGOTTEN)
        .on(Subject::named("monitor_heartbeat", event.heartbeat_id.to_string()).labeled(&event.name))
        .changed("kind", event.kind, None::<HeartbeatKind>)
        .changed("name", &event.name, None::<&str>)
        .await
}

/// The fields and the context say `mcp_access`, not `token`: the log takes every name with `token` in it for a secret
/// and removes its value, yet a token's name, areas and expiry are what the entry is for. Whether it may change is kept
/// as `yes` or `no`, which read as an answer, where the log would show a switch's on or off.
///
/// An agent's token, bound to the endpoint, is replaced every hour: the agent is written down once, when it connects.
#[cfg(feature = "mcp")]
#[listener(at_dispatch)]
pub async fn token_issued(event: Event<TokenIssued>) -> laravel::Result<()> {
    if event.resource.is_some() {
        return Ok(());
    }
    let (areas, may_write) = areas_of(&event.abilities);

    audit(TOKEN_ISSUED)
        .on(token_holder(&event.holder_type, event.holder_id).await?)
        .changed("mcp_access", None::<&str>, &event.name)
        .changed("mcp_access_areas", None::<Vec<&str>>, areas)
        .changed("mcp_access_may_write", None::<&str>, may_write)
        .changed("mcp_access_expires_at", None::<&str>, event.expires_at)
        .with("mcp_access_id", event.token_id)
        .await
}

#[cfg(feature = "mcp")]
#[listener(at_dispatch)]
pub async fn tokens_revoked(event: Event<TokensRevoked>) -> laravel::Result<()> {
    let own: Vec<_> = event.tokens.iter().filter(|token| token.resource.is_none()).collect();
    if own.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = own.iter().map(|token| token.name.as_str()).collect();
    let ids: Vec<i64> = own.iter().map(|token| token.id).collect();

    audit(TOKENS_REVOKED)
        .on(token_holder(&event.holder_type, event.holder_id).await?)
        .changed("mcp_access", names, None::<Vec<&str>>)
        .with("mcp_access_ids", ids)
        .await
}

/// Fields say `mcp_agent`, not `token`, for the same reason as [`token_issued`]'s.
#[cfg(feature = "oauth")]
#[listener(at_dispatch)]
pub async fn agent_connected(event: Event<AccessGranted>) -> laravel::Result<()> {
    let (areas, may_write) = areas_of(&event.scopes);

    audit(AGENT_CONNECTED)
        .on(token_holder(&event.holder_type, event.holder_id).await?)
        .changed("mcp_agent", None::<&str>, &event.client_name)
        .changed("mcp_agent_areas", None::<Vec<&str>>, areas)
        .changed("mcp_agent_may_write", None::<&str>, may_write)
        .changed("mcp_agent_ends_at", None::<&str>, event.expires_at)
        .with("mcp_agent_id", event.grant_id)
        .await
}

#[cfg(feature = "oauth")]
#[listener(at_dispatch)]
pub async fn agent_disconnected(event: Event<GrantRevoked>) -> laravel::Result<()> {
    let because = match event.reason {
        RevokedBecause::ClientAsked => "client_asked",
        RevokedBecause::TokenRevoked => "token_revoked",
        RevokedBecause::RefreshTokenReused | RevokedBecause::CodeReused => "reused",
        RevokedBecause::ClientRemoved => "client_removed",
        RevokedBecause::SecretRotated => "secret_rotated",
        RevokedBecause::HolderDeleted => "holder_deleted",
        RevokedBecause::CredentialsChanged => "credentials_changed",
        _ => "revoked",
    };

    audit(AGENT_DISCONNECTED)
        .on(token_holder(&event.holder_type, event.holder_id).await?)
        .changed("mcp_agent", &event.client_name, None::<&str>)
        .changed("mcp_agent_ended_because", None::<&str>, because)
        .with("mcp_agent_id", event.grant_id)
        .await
}

/// A client acting for an account, on the account; a public client, which acts for nobody, isn't an account's.
#[cfg(feature = "oauth")]
#[listener(at_dispatch)]
pub async fn client_created(event: Event<ClientRegistered>) -> laravel::Result<()> {
    let (Some(kind), Some(id)) = (&event.holder_type, event.holder_id) else {
        return Ok(());
    };

    audit(CLIENT_CREATED)
        .on(token_holder(kind, id).await?)
        .changed("oauth_client", None::<&str>, &event.name)
        .with("oauth_client_id", &event.client_id)
        .await
}

#[cfg(feature = "oauth")]
#[listener(at_dispatch)]
pub async fn client_secret_rotated(event: Event<ClientSecretRotated>) -> laravel::Result<()> {
    let (Some(kind), Some(id)) = (&event.holder_type, event.holder_id) else {
        return Ok(());
    };

    audit(CLIENT_SECRET_ROTATED)
        .on(token_holder(kind, id).await?)
        .with("oauth_client_id", &event.client_id)
        .await
}

#[cfg(feature = "oauth")]
#[listener(at_dispatch)]
pub async fn client_deleted(event: Event<ClientDeleted>) -> laravel::Result<()> {
    let (Some(kind), Some(id)) = (&event.holder_type, event.holder_id) else {
        return Ok(());
    };

    audit(CLIENT_DELETED)
        .on(token_holder(kind, id).await?)
        .changed("oauth_client", &event.name, None::<&str>)
        .with("oauth_client_id", &event.client_id)
        .await
}

/// The sign-in settings that changed, each under the name the settings page gives it, its choices by their names.
/// Resetting a password by mail is `reset_by_mail`: the log takes every name with `passw` in it for a secret and would
/// keep no value.
#[listener(at_dispatch)]
pub async fn sign_in_settings_changed(event: Event<SettingsChanged>) -> laravel::Result<()> {
    let (before, after) = (&event.before, &event.after);
    let settings = [
        (
            "registration",
            json!(before.registration()),
            json!(after.registration()),
        ),
        (
            "email_verification",
            json!(before.email_verification()),
            json!(after.email_verification()),
        ),
        (
            "reset_by_mail",
            json!(before.password_reset()),
            json!(after.password_reset()),
        ),
        ("two_factor", json!(before.two_factor()), json!(after.two_factor())),
        (
            "managers_need_second_factor",
            json!(before.managers_need_second_factor()),
            json!(after.managers_need_second_factor()),
        ),
        ("magic_link", json!(before.magic_link()), json!(after.magic_link())),
        (
            "magic_link_minutes",
            json!(before.magic_link_minutes()),
            json!(after.magic_link_minutes()),
        ),
        (
            "new_device_mail",
            json!(before.new_device_mail()),
            json!(after.new_device_mail()),
        ),
        ("passkeys", json!(before.passkeys()), json!(after.passkeys())),
    ];

    let mut entry = audit(SIGN_IN_SETTINGS_CHANGED).on(sign_in().await?);
    for (setting, was, now) in settings {
        if was != now {
            entry = entry.changed(setting, was, now);
        }
    }
    let providers: BTreeSet<&str> = [before, after]
        .into_iter()
        .flat_map(Methods::social_logins)
        .map(|(provider, _)| provider)
        .collect();
    for provider in providers {
        let (was, now) = (before.social_login(provider), after.social_login(provider));
        if was != now {
            entry = entry.changed(&format!("{SOCIAL}{provider}"), was, now);
        }
    }

    entry.await
}

/// What went of the account's second factor, and how many of its sessions ended with it. The recovery codes go with
/// the app, and aren't named: the log would take `recovery_codes` for a secret.
#[listener(at_dispatch)]
pub async fn second_factor_reset(event: Event<TwoFactorReset>) -> laravel::Result<()> {
    let mut entry = audit(SECOND_FACTOR_RESET).on(account(event.user_id).await?);
    if event.authenticator_app {
        entry = entry.changed("authenticator_app", true, false);
    }
    if !event.passkeys.is_empty() {
        entry = entry.changed("passkeys", &event.passkeys, None::<Vec<&str>>);
    }

    entry.with("ended_sessions", event.sessions_ended).await
}

/// Sessions ended from the console, or by the account with its agents' access: on the account, or on the sign-in for
/// every account.
#[listener(at_dispatch)]
pub async fn sessions_ended(event: Event<SessionsEnded>) -> laravel::Result<()> {
    let subject = match event.of {
        Sessions::Account(id) => account(id).await?,
        _ => sign_in().await?,
    };

    audit(SESSIONS_ENDED)
        .on(subject)
        .with("ended_sessions", event.ended)
        .await
}

/// A link to choose a first password, mailed to an account that waits for it; the link itself stays out.
#[listener(at_dispatch)]
pub async fn first_password_link_sent(event: Event<FirstPasswordLinkSent>) -> laravel::Result<()> {
    audit(FIRST_PASSWORD_LINK_SENT).on(account(event.user_id).await?).await
}

/// A link to choose a first password, shown at the console instead of mailed; the link itself stays out.
#[listener(at_dispatch)]
pub async fn first_password_link_shown(event: Event<FirstPasswordLinkShown>) -> laravel::Result<()> {
    audit(FIRST_PASSWORD_LINK_SHOWN).on(account(event.user_id).await?).await
}

/// The sign-in of the whole installation, named in its language.
async fn sign_in() -> laravel::Result<Subject> {
    Ok(Subject::named("feature", "authentication").labeled(in_installation_language(text!("Sign-in")).await))
}

async fn account(id: i64) -> laravel::Result<Subject> {
    Ok(Subject::of(&User::find_or_fail(id).await?))
}

/// The areas among `abilities`, and whether they may change things, as `yes` or `no`.
#[cfg(feature = "mcp")]
fn areas_of(abilities: &[String]) -> (Vec<&'static str>, &'static str) {
    let areas = Area::ALL
        .iter()
        .filter(|area| abilities.iter().any(|held| held == area.ability().name()))
        .map(|area| area.name())
        .collect();
    let may_write = if abilities.iter().any(|held| held == WRITE.name()) {
        "yes"
    } else {
        "no"
    };

    (areas, may_write)
}

fn role(id: i64, name: &str) -> Subject {
    Subject::named("role", id.to_string()).labeled(name)
}

/// The permissions by their names, which the log says in the reader's words when it shows the entry.
fn names(permissions: &[Permission]) -> Vec<&'static str> {
    permissions.iter().map(Permission::name).collect()
}

/// The account that holds roles or permissions in `tables`.
async fn holder_of(tables: HolderTables, id: i64) -> laravel::Result<Subject> {
    if tables == HolderTables::USERS {
        return Ok(Subject::of(&User::find_or_fail(id).await?));
    }
    #[cfg(feature = "mcp")]
    if tables == SERVICE_ACCOUNT_TABLES {
        return Ok(Subject::of(&ServiceAccount::find_or_fail(id).await?));
    }

    Err(laravel::abort_with(
        500,
        format!("the audit log knows no holder of roles in `{}`", tables.roles),
    ))
}

/// The account that holds the tokens, or its key alone when the account is deleted with them.
///
/// Read once per request: deleting an account ends each of its clients and agents with an event of its own, all on the
/// same holder.
#[cfg(feature = "mcp")]
async fn token_holder(kind: &str, id: i64) -> laravel::Result<Subject> {
    laravel::once_for((kind.to_owned(), id), async |(kind, id)| {
        let found = match kind.as_str() {
            USER => User::query().find(id).await?.map(|user| Subject::of(&user)),
            SERVICE_ACCOUNT => ServiceAccount::query()
                .find(id)
                .await?
                .map(|account| Subject::of(&account)),
            other => {
                return Err(laravel::abort_with(
                    500,
                    format!("the audit log knows no holder of tokens `{other}`"),
                ));
            }
        };

        Ok(found.unwrap_or_else(|| Subject::named(&kind, id.to_string())))
    })
    .await
}
