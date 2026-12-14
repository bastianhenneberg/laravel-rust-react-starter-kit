use laravel::db;
use laravel::event::{Event, listener};
use laravel::mail;
use laravel::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::events::{PasswordChanged, Sessions, SessionsEnded, SettingLoosened, TwoFactorReset};
use laravel_rust_authentication::{Loosening, settings};
use laravel_rust_localization::in_locale_of;

use crate::actions::super_admin;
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

/// Sessions ended from the console, of one account or of all, end their tokens and grants with them.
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

/// A password chosen through a link proves the mailbox, so an account that waited for its first one is confirmed.
#[listener(at_dispatch)]
pub async fn confirm_the_address_with_the_first_password(event: Event<PasswordChanged>) -> laravel::Result<()> {
    if event.by_link {
        let now = laravel::now();
        let confirmed = db::query!(
            "UPDATE users SET email_verified_at = {now}, updated_at = {now}
                WHERE id = {event.user_id} AND email_verified_at IS NULL AND is_active
                RETURNING *"
        )
        .select_as::<User>()
        .await?;
        for user in &confirmed {
            // The update chose only an account whose address wasn't confirmed...
            let before = User {
                email_verified_at: None,
                ..user.clone()
            };
            laravel_rust_audit::audit_updated(&before, user).await?;
        }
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

fn opened(what: Loosening) -> &'static str {
    match what {
        Loosening::SecondFactorNoLongerRequired => "mail.setting_opened.second_factor_no_longer_required",
        Loosening::SecondFactorOff => "mail.setting_opened.second_factor_off",
        Loosening::ManagersNoLongerNeedSecondFactor => "mail.setting_opened.managers_no_longer_need_second_factor",
        Loosening::MagicLinkForEveryone => "mail.setting_opened.magic_link_for_everyone",
        Loosening::MagicLinkLongerThanRecommended => "mail.setting_opened.magic_link_longer_than_recommended",
        Loosening::RegistrationOpened => "mail.setting_opened.registration_opened",
        Loosening::NewDeviceMailOff => "mail.setting_opened.new_device_mail_off",
        Loosening::PasswordResetOn => "mail.setting_opened.password_reset_on",
        _ => "mail.setting_opened.something",
    }
}
