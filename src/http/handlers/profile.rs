pub mod appearance;
pub mod avatar;
pub mod email_confirmation;
pub mod locale;
#[cfg(feature = "mcp")]
pub mod mcp_tokens;
pub mod pending_email;

use laravel::auth::Auth;
#[cfg(feature = "oauth")]
use laravel::feature;
use laravel::inertia;
use laravel::lang;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel_rust_authentication::security::{self, Confirmation};
use laravel_rust_authentication::{Sudo, sessions};
use laravel_rust_support::{Text, text};
use laravel_rust_wayfinder::Page;
use serde::Serialize;
use ts_rs::TS;

use crate::actions::email_change::{self, Requested};
use crate::actions::profile::ChangedProfile;
use crate::actions::through::{Browser, Through};
use crate::actions::users::{self, DeletedAccount};
use crate::http::toast::Toast;
use crate::models::{Appearance, User};

/// What goes with one's own account, which depends on the build.
pub const DELETE_HINT: Text = if cfg!(feature = "oauth") {
    text!("Your account, your tokens, connected agents and sign-ins are gone for good. The logs keep your name.")
} else if cfg!(feature = "mcp") {
    text!("Your account, your tokens and sign-ins are gone for good. The logs keep your name.")
} else {
    text!("Your account and your sign-ins are gone for good. The logs keep your name.")
};

/// The signed-in user's own settings.
#[derive(Page)]
#[page("profile/Edit")]
struct Edit {
    profile: Profile,
    /// The page of the password, the second factor and the devices.
    security: String,
    /// What changing the address asks for first.
    confirmation: Confirmation,
    /// What goes with the account when it is deleted, which depends on the features of the build.
    delete_hint: String,
    /// Only for those who may use MCP.
    #[cfg(feature = "mcp")]
    #[page(omit_if_none)]
    mcp: Option<mcp_tokens::OwnTokens>,
    /// The page of the agents connected in the browser, for those who may use MCP while the OAuth server is on.
    #[cfg(feature = "oauth")]
    #[page(omit_if_none)]
    agents: Option<String>,
}

/// What the signed-in user may change about themselves.
#[derive(Serialize, TS)]
struct Profile {
    name: String,
    email: String,
    /// The address waiting to be confirmed, while one is.
    pending_email: Option<String>,
    #[ts(as = "Option<String>")]
    locale: Option<crate::models::StoredLocale>,
    appearance: Appearance,
    avatar: Option<String>,
}

pub async fn edit(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<inertia::Page> {
    let confirmation = Confirmation::of(&user, &session).await?;
    #[cfg(feature = "mcp")]
    let mcp = mcp_tokens::section(&user).await?;
    #[cfg(feature = "oauth")]
    let agents = agents(mcp.is_some()).await?;

    Ok(Edit {
        profile: Profile {
            avatar: user.avatar.as_deref().map(crate::avatar::url).transpose()?,
            name: user.name,
            email: user.email,
            pending_email: user.pending_email,
            locale: user.locale,
            appearance: user.appearance,
        },
        security: laravel::url::route(security::show::<User>, ())?,
        confirmation,
        delete_hint: lang::get!(DELETE_HINT.english()),
        #[cfg(feature = "mcp")]
        mcp,
        #[cfg(feature = "oauth")]
        agents,
    }
    .render())
}

/// The page of the agents connected in the browser, for who may use MCP while the OAuth server is on.
#[cfg(feature = "oauth")]
async fn agents(may_use_mcp: bool) -> laravel::Result<Option<String>> {
    if !may_use_mcp || !feature::active(laravel_rust_oauth::authorization_server).await? {
        return Ok(None);
    }

    Ok(Some(laravel::url::route(laravel_rust_oauth::connections::index, ())?))
}

/// Deletes the account of whoever is signed in and signs them out: the browser forgets the pages of the account.
pub async fn destroy(
    session: Browser,
    auth: Auth<User>,
    Valid(input): Valid<DeletedAccount>,
) -> laravel::Result<Redirect> {
    users::delete_own(Through::browser(&session), input).await?;
    auth.logout().await?;
    laravel::inertia::clear_history()?;

    Toast::success(text!("Your account is deleted.")).flash()?;

    Ok(Redirect::to(laravel::url::route(sessions::create, ())?))
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    input: ValidRequest<ChangedProfile>,
) -> laravel::Result<Redirect> {
    let (input, request) = input.into_parts();
    let me = user.clone();
    let sudo = Sudo::current(&session, &me);
    let name = input.name.present().unwrap_or(&me.name);
    let email = input.email.present().unwrap_or(&me.email);
    let requested = email_change::request(&mut user, name, email, sudo.as_ref(), &request).await?;

    Toast::success(match requested {
        Requested::Pending => text!("Saved. Please confirm the new address through the link we sent there."),
        Requested::Unchanged | Requested::Changed => text!("Profile saved."),
    })
    .flash()?;

    Ok(Redirect::back())
}
