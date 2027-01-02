use laravel::db;
use laravel::event::{Event, listener};
use laravel::mail;
use laravel::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::events::{
    IdentityUnlinked, PasswordChanged, Sessions, SessionsEnded, SettingLoosened, TwoFactorReset,
};
use laravel_rust_authentication::{Loosening, settings};
use laravel_rust_localization::in_locale_of;
use laravel_rust_support::{Text, text};

use crate::actions::{super_admin, users};
use crate::mail::SignInSettingOpened;

use crate::models::User;

/// A new password, changed in the profile or chosen through a link, marks the account's credentials as changed.
///
/// Its MCP tokens and OAuth grants from before no longer work, as whoever knew the old one may have made one.
#[listener(at_dispatch)]
pub async fn note_a_new_password(event: Event<PasswordChanged>) -> laravel::Result<()> {
    credentials_changed(Some(event.user_id)).await
}

/// A second factor reset by whoever looks after accounts, whose owner lost it, ends what came before as a new password
/// does: the sessions go with it, and the tokens must too.
#[listener(at_dispatch)]
pub async fn note_a_reset_second_factor(event: Event<TwoFactorReset>) -> laravel::Result<()> {
    credentials_changed(Some(event.user_id)).await
}

/// An account at a provider unlinked ends what came before as a new password does: whoever took it over there signed in
/// with it, and may have let an agent in.
#[listener(at_dispatch)]
pub async fn note_an_unlinked_identity(event: Event<IdentityUnlinked>) -> laravel::Result<()> {
    credentials_changed(Some(event.user_id)).await
}

/// Sessions ended from the console, of one account or of all, or by an account that signed out everywhere else and
/// asked to end its agents' access too, end their tokens and grants with them.
#[listener(at_dispatch)]
pub async fn note_ended_sessions(event: Event<SessionsEnded>) -> laravel::Result<()> {
    let one = if let Sessions::Account(user_id) = event.of {
        Some(user_id)
    } else {
        None
    };
    credentials_changed(one).await
}

/// Sets `credentials_changed_at` of the account, or of every account, which `tokens_valid_since` reads on every token.
/// These listeners run in every build, with or without MCP: a later build with it still refuses what came before.
async fn credentials_changed(user_id: Option<i64>) -> laravel::Result<()> {
    // A change of one account holds it already, and the console holds all of them before it ends every session. This
    // holds them for whoever else tells of it: read before waiting for a token being made, the moment would come before
    // that token, which would then work on.
    if user_id.is_none() {
        users::hold_all().await?;
    }
    let now = laravel::now().timestamp();
    if let Some(id) = user_id {
        db::query!("UPDATE users SET credentials_changed_at = {now} WHERE id = {id}")
    } else {
        db::query!("UPDATE users SET credentials_changed_at = {now}")
    }
    .statement()
    .await?;

    Ok(())
}

/// A new password ends the MCP tokens the old one let in at once, and with them the agents' grants.
///
/// The check against `credentials_changed_at` would refuse them anyway; this tidies them away, so the profile lists
/// none.
#[cfg(feature = "mcp")]
#[listener(at_dispatch)]
pub async fn revoke_mcp_tokens_after_a_new_password(event: Event<PasswordChanged>) -> laravel::Result<()> {
    if let Some(user) = User::query().find(event.user_id).await? {
        user.revoke_tokens().await?;
    }

    Ok(())
}

/// A sign-in setting opened, such as managers no longer needing a second factor, goes by mail to every active super
/// admin, each in their language: the log notes it too, but nobody reads a log unasked.
#[listener(at_dispatch)]
pub async fn tell_the_super_admins_a_sign_in_setting_opened(event: Event<SettingLoosened>) -> laravel::Result<()> {
    let by = User::query().find(event.by).await?.map_or_default(|user| user.name);
    let settings = route!(settings::edit::<User>)?;
    let super_admins = super_admin::active().await?;
    for super_admin in &super_admins {
        in_locale_of(
            super_admin,
            mail::to(super_admin).queue(SignInSettingOpened {
                what: opened(event.what),
                by: by.clone(),
                settings: settings.clone(),
            }),
        )
        .await?;
    }

    Ok(())
}

fn opened(what: Loosening) -> Text {
    match what {
        Loosening::SecondFactorNoLongerRequired => text!("A second factor is no longer required of everyone."),
        Loosening::SecondFactorOff => {
            text!("Two-factor sign-in is switched off: nobody can set up a second factor any more.")
        }
        Loosening::ManagersNoLongerNeedSecondFactor => {
            text!("Super admins and user managers no longer need a second factor.")
        }
        Loosening::MagicLinkForEveryone => text!("Sign-in links now sign in accounts without a second factor, too."),
        Loosening::MagicLinkLongerThanRecommended => {
            text!("Sign-in links now work longer than the recommended 10 minutes.")
        }
        Loosening::RegistrationOpened => text!("Anyone may now register themselves."),
        Loosening::NewDeviceMailOff => text!("The email about a sign-in on a new device is off."),
        Loosening::PasswordResetOn => text!("A forgotten password can be reset by mail again."),
        Loosening::SocialLoginOn => text!("People may now sign in with their account at another provider."),
        Loosening::SocialLoginTrusted => {
            text!("A provider is trusted now: the second factor isn't asked for after signing in there.")
        }
        _ => text!("A setting protects less now."),
    }
}
