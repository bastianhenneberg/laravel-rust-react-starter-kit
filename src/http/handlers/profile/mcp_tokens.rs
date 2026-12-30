use laravel::db;
use laravel::hash::Password;
use laravel::lang;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use laravel_rust_api_tokens::{ApiToken, HOLDER_CHANGED, NewAccessToken};
use laravel_rust_mcp_access::{
    AREA_CLOSED, Access, ListedAction, ListedToken, McpArea, McpSettings, NewToken, OfferedArea, offered_to,
};
use laravel_rust_permissions::HasPermissions;
use laravel_rust_support::text;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::actions::{current_password, mcp, users};
use crate::http::flash::Flash;
use crate::http::toast::Toast;
use crate::mcp::Area;
use crate::models::User;
use crate::permissions::USE_MCP;
use crate::support::printable::Printable;

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct NewMcpToken {
    #[validate(required, max_length(255), Printable)]
    pub name: String,
    #[validate(invalid = "Choose a lifetime the application allows.")]
    pub expires_in_days: Lifetime,
    // Required: left out, a token would quietly be allowed to write.
    pub access: Access,
    #[validate(distinct, max_items(10))]
    pub areas: Option<Vec<String>>,
    pub current_password: Option<Password>,
}

impl NewMcpToken {
    /// The token to issue, without the password that confirmed it. An area this installation doesn't declare is as
    /// closed to the holder as one they may not reach.
    pub fn token(self) -> laravel::Result<NewToken<Area>> {
        let Some(areas) = self
            .areas
            .unwrap_or_default()
            .iter()
            .map(|name| Area::named(name))
            .collect()
        else {
            invalid!(areas => lang::get!(AREA_CLOSED));
        };

        Ok(NewToken {
            name: self.name,
            access: self.access,
            areas,
            expires_in_days: Some(self.expires_in_days.days()),
        })
    }
}

/// How many days a new token may work: only what the form offers, not any number up to the package's limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(try_from = "u16", into = "u16")]
pub enum Lifetime {
    Month,
    Quarter,
    Year,
}

impl Lifetime {
    /// The lifetimes the form offers, the first chosen at the start.
    pub const OFFERED: [Self; 3] = [Self::Quarter, Self::Month, Self::Year];

    pub const fn days(self) -> u16 {
        match self {
            Self::Month => 30,
            Self::Quarter => 90,
            Self::Year => 365,
        }
    }
}

impl TryFrom<u16> for Lifetime {
    type Error = String;

    fn try_from(days: u16) -> Result<Self, Self::Error> {
        Self::OFFERED
            .into_iter()
            .find(|lifetime| lifetime.days() == days)
            .ok_or_else(|| format!("{days} days is no lifetime the form offers"))
    }
}

impl From<Lifetime> for u16 {
    fn from(lifetime: Lifetime) -> Self {
        lifetime.days()
    }
}

/// The new token, shown once on the page the redirect leads to, with the command that connects Claude Code.
#[derive(Serialize)]
pub struct Shown {
    name: String,
    command: String,
    plain: String,
}

// The token and the command, which carries it, stay out of any log.
impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shown")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

// A token opens the account to whatever holds it, so a stranger at an open screen must not get one.
pub async fn store(
    Authenticated(me): Authenticated<User>,
    input: ValidRequest<NewMcpToken>,
) -> laravel::Result<Redirect> {
    let (input, request) = input.into_parts();
    current_password::confirm(
        &me,
        input.current_password.as_ref(),
        &request,
        text!("Confirm with your password."),
    )
    .await?;
    let token = input.token()?;
    let issued = db::transaction(async |_| {
        // Switched off while this waited: the token would work once the account is switched on again.
        let held = users::hold(&me).await?;
        laravel::abort_unless(held.is_active, 403)?;
        // A new password since the request read the account: the token would come after it and work.
        if held.credentials_changed_at > me.credentials_changed_at {
            invalid!(name => lang::get!(HOLDER_CHANGED));
        }
        laravel_rust_mcp_access::issue(&held, token).await
    })
    .await?;
    show_once(issued)?;

    Ok(Redirect::back())
}

/// Flashes the new token, to be shown once on the page the redirect leads to, with its toast.
pub fn show_once(issued: NewAccessToken) -> laravel::Result<()> {
    let plain = issued.plain_text_token.expose().to_owned();
    Flash::McpToken(Shown {
        name: issued.token.name,
        command: format!(
            r#"claude mcp add --transport http {} {} --header "Authorization: Bearer {plain}""#,
            laravel::config().app.name.slug(),
            laravel::url::to("/mcp"),
        ),
        plain,
    })
    .flash()?;
    Toast::success(text!("Token created.")).flash()
}

// Someone else's token is none of your business, nor whether it exists.
pub async fn destroy(Authenticated(me): Authenticated<User>, token: ApiToken) -> laravel::Result<Redirect> {
    laravel::abort_unless(token.is_held_by(&me), 404)?;

    token.revoke().await?;

    Toast::success(text!("Token revoked.")).flash()?;

    Ok(Redirect::back())
}

/// The profile's tokens, what they did last, and what making one needs.
#[derive(Debug, Serialize, TS)]
pub struct OwnTokens {
    tokens: Vec<ListedToken>,
    /// What the user's tokens did last, newest first.
    actions: Vec<ListedAction>,
    areas: Vec<OfferedArea>,
    #[ts(as = "Vec<u16>")]
    lifetimes: &'static [Lifetime],
    enabled: bool,
    action: String,
}

/// How many of their own last actions a user sees on their profile; the whole log is the administration's.
const OWN_ACTIONS: u64 = 50;

/// The profile's section for MCP tokens, for those who may use MCP.
pub async fn section(me: &User) -> laravel::Result<Option<OwnTokens>> {
    if !me.has_permission(&USE_MCP).await? {
        return Ok(None);
    }

    // An agent's token is bound to the endpoint and lives an hour; the agent shows on the page of connected agents.
    let tokens = ListedToken::all::<Area>(me.listed_tokens().await?, |token| route!(destroy, token)).await?;

    Ok(Some(OwnTokens {
        tokens,
        actions: mcp::own_actions(me, OWN_ACTIONS)
            .await?
            .into_iter()
            .map(ListedAction::own)
            .collect(),
        areas: offered_to(me).await?,
        lifetimes: &Lifetime::OFFERED,
        enabled: McpSettings::current().await?.is_enabled(),
        action: route!(store)?,
    }))
}
