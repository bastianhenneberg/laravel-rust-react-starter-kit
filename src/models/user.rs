use std::collections::HashMap;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use laravel::auth::{Access, Authenticatable, RememberToken, policy};
use laravel::hash::PasswordHash;
use laravel::lang;
use laravel::mail::Address;
use laravel::model::{Changes, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::prelude::{Enum, Newtype};
use laravel::time::Timestamp;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::{AuthenticationUser, EmailAddress, Locale as AuthenticationLocale, SignUp};
use laravel_rust_localization::{Detector, Locale, PrefersLocale};
use laravel_rust_permissions::{HasPermissions, HolderTables, RoleManager, may_change};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::actions::{first_password, users};
use crate::modules::Module;
use crate::permissions::{MANAGE_ROLES, MANAGE_USERS};

/// An account.
///
/// Deleted as a model, it takes its API tokens and the OAuth clients acting for it along, in its `deleting` hook;
/// deleted by query, which runs no hook, the code doing it deletes them itself, as a test checks.
#[model(hooks)]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    /// A new address the user asked for, which counts only once a link sent there confirms it.
    #[serde(skip)]
    pub pending_email: Option<String>,
    #[default]
    pub is_active: bool,
    #[default]
    #[serde(skip)]
    pub is_super_admin: bool,
    pub locale: Option<StoredLocale>,
    /// The language the browser asked for at sign-up, or that of the administrator who made the account, if the app
    /// offers it: what mail speaks while the user chose none.
    #[serde(skip)]
    pub mail_locale: Option<StoredLocale>,
    #[default]
    pub appearance: Appearance,
    #[serde(skip)]
    pub last_module: Option<String>,
    #[serde(serialize_with = "crate::avatar::serialize_url")]
    pub avatar: Option<String>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// When its password, second factor or sessions were last ended by a change, or it was switched off or on: its MCP
    /// tokens and OAuth grants from before no longer work. Written by `listeners` and `actions::users`, in every build.
    #[default]
    #[serde(skip)]
    pub credentials_changed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A language as an account keeps it: written only from one the app offers. An installation may offer fewer later,
/// so reading it asks again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct StoredLocale(String);

impl StoredLocale {
    /// `tag`, when the app offers that language: one with a file in `lang/`, or what the settings narrow them to.
    pub fn offered(tag: &str) -> laravel::Result<Option<Self>> {
        let Ok(locale) = Locale::parse(tag) else {
            return Ok(None);
        };

        Ok(offered_locales()?.contains(&locale).then(|| Self(locale.tag())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `tag` as the column would hold it, offered or not: for tests, which also store what an installation no longer
    /// offers.
    #[cfg(feature = "testing")]
    pub fn stored(tag: &str) -> Self {
        Self(tag.to_owned())
    }
}

impl PrefersLocale for StoredLocale {
    fn preferred_locale(&self) -> Option<Locale> {
        Locale::parse(&self.0).ok()
    }
}

/// Mail to the user speaks the language they chose, or else the one their account was made in: the first of them that
/// the app still offers.
impl PrefersLocale for User {
    fn preferred_locale(&self) -> Option<Locale> {
        let offered = offered_locales().unwrap_or_default();

        [&self.locale, &self.mail_locale]
            .into_iter()
            .flatten()
            .filter_map(StoredLocale::preferred_locale)
            .find(|locale| offered.contains(locale))
    }
}

/// The languages the app offers, also for code that can't wait, such as [`PrefersLocale`] and a tool's schema.
pub fn offered_locales() -> laravel::Result<Vec<Locale>> {
    // Built at startup, the detector is there at the first poll.
    match pin!(laravel::resolve::<Detector>()).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(detector) => Ok(detector?.supported().to_vec()),
        Poll::Pending => Err(laravel::Error::msg("the language detector is not there yet")),
    }
}

/// The language of the authentication package's mails for `locale`: German for every German, English otherwise.
fn authentication_locale(locale: &Locale) -> AuthenticationLocale {
    if locale.language() == "de" {
        AuthenticationLocale::German
    } else {
        AuthenticationLocale::English
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    Light,
    Dark,
    System,
}

impl Appearance {
    /// Every appearance, as the MCP tool offers them.
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];
}

/// Where an account stands between signing up and being used, from whether its address is confirmed and whether it
/// is switched on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountState {
    /// Switched off by an administrator before its first password was chosen. Switching it on sends a new link.
    SwitchedOffBeforeFirstPassword,
    /// Switched on by an administrator, waiting for its first password, chosen through the link.
    AwaitingPassword,
    /// Confirmed, and switched off by an administrator.
    SwitchedOff,
    Active,
}

impl User {
    pub fn account_state(&self) -> AccountState {
        match (self.email_verified_at.is_some(), self.is_active) {
            (false, false) => AccountState::SwitchedOffBeforeFirstPassword,
            (false, true) => AccountState::AwaitingPassword,
            (true, false) => AccountState::SwitchedOff,
            (true, true) => AccountState::Active,
        }
    }

    /// The module the user worked in last, unless no module carries that name any more.
    pub fn last_used_module(&self) -> Option<&'static Module> {
        self.last_module.as_deref().and_then(Module::named)
    }
}

impl Hooks for User {
    /// The first password confirms the address in the same write: only a link sent there replaces the unusable one,
    /// as no check of a password accepts it. The log keeps one change of the account.
    fn updating(&mut self, changes: &Changes<Self>) -> impl Future<Output = laravel::Result<()>> + Send {
        if changes.has(User::password)
            && first_password::is_unusable(changes.old(User::password))
            && self.email_verified_at.is_none()
            && self.is_active
        {
            self.email_verified_at = Some(laravel::now().into());
        }

        std::future::ready(Ok(()))
    }

    // Before the row goes, while the tokens still find their holder by name for the log.
    #[cfg(feature = "mcp")]
    async fn deleting(&self) -> laravel::Result<()> {
        Box::pin(self.forget_token_holder()).await?;

        Ok(())
    }
}

impl From<&User> for Address {
    fn from(user: &User) -> Self {
        Address::new(&user.email).with_name(&user.name)
    }
}

/// What the authentication package asks of an account. Service accounts are no users, so none of them signs in here.
impl AuthenticationUser for User {
    fn email(&self) -> &str {
        &self.email
    }

    fn name(&self) -> &str {
        &self.name
    }

    /// A deactivated account, including one switched off before its first password.
    fn may_sign_in(&self) -> bool {
        self.is_active
    }

    fn awaits_first_password(&self) -> bool {
        self.account_state() == AccountState::AwaitingPassword
    }

    async fn manages_accounts(&self) -> laravel::Result<bool> {
        Ok(self.is_super_admin || self.has_permission(&MANAGE_USERS).await?)
    }

    /// Only the super admin changes how everyone signs in.
    fn may_change_sign_in_settings(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_super_admin))
    }

    /// With the right to manage users, and only an account the policy lets `self` change: a manager of users never
    /// weakens a super admin or someone who holds more than they do.
    async fn may_manage(&self, other: &Self) -> laravel::Result<bool> {
        Ok(self.manages_accounts().await? && UserPolicy::changing(self, other).await?.allowed())
    }

    /// An account that never said speaks the installation's language, as `in_locale_of` gives it.
    fn mail_locale(&self) -> AuthenticationLocale {
        self.chosen_mail_locale()
            .unwrap_or_else(|| match laravel::config().app.locale.parse() {
                Ok(locale) => authentication_locale(&locale),
                Err(_) => AuthenticationLocale::English,
            })
    }

    /// While the account never said, the mail with a link to sign in speaks the language of the page that asked for it.
    fn chosen_mail_locale(&self) -> Option<AuthenticationLocale> {
        self.preferred_locale().as_ref().map(authentication_locale)
    }

    async fn find_by_email(email: &EmailAddress) -> laravel::Result<Option<Self>> {
        User::query().filter(User::email.eq(email.as_str())).first().await
    }

    async fn find_by_id(id: i64) -> laravel::Result<Option<Self>> {
        User::find(id).await
    }

    fn hidden_accounts(&self) -> Option<laravel::db::Builder> {
        hidden_from(self)
    }

    /// In the order every other change takes: accounts first, their sessions after.
    async fn hold_everyone() -> laravel::Result<()> {
        users::hold_all().await
    }

    /// Only asked for the accounts the reader may see: the package leaves out the hidden ones first.
    async fn emails_of(ids: &[i64]) -> laravel::Result<HashMap<i64, String>> {
        let users = User::query().filter(User::id.is_in(ids.to_vec())).get().await?;

        Ok(users.into_iter().map(|user| (user.id, user.email)).collect())
    }

    /// A confirmed sign-up: switched on, its address proven, in the language its browser asked for.
    async fn register(sign_up: SignUp) -> laravel::Result<Self> {
        let mail_locale = StoredLocale::offered(sign_up.locale.code())?;

        create!(User {
            name: sign_up.name,
            email: sign_up.email.as_str(),
            email_verified_at: laravel::now(),
            is_active: true,
            mail_locale,
            password: sign_up.password,
        })
        .await
    }
}

impl HasPermissions for User {
    fn permission_holder_id(&self) -> i64 {
        self.id
    }

    fn is_super_admin(&self) -> bool {
        self.is_super_admin
    }
}

impl RoleManager for User {
    async fn may_manage_roles(&self) -> laravel::Result<bool> {
        self.has_permission(&MANAGE_ROLES).await
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    #[must_use]
    pub fn inactive(self) -> Self {
        self.state(|user, _| user.is_active(false))
    }

    #[must_use]
    pub fn super_admin(self) -> Self {
        self.state(|user, _| user.is_super_admin(true))
    }

    #[must_use]
    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}

#[derive(Debug)]
pub struct UserPolicy;

#[policy]
impl UserPolicy {
    /// Administrators must not take over the account of whoever runs the installation,
    /// nor learn that it exists.
    pub fn view(me: &User, user: &User) -> Access {
        Self::viewing(me, user)
    }

    /// As [`view`](Self::view), and only an account that holds nothing `me` lacks: a weaker administrator must
    /// not deactivate or strip a stronger one.
    pub async fn update(me: &User, user: &User) -> laravel::Result<Access> {
        Self::changing(me, user).await
    }
}

/// The rules themselves, for whoever acts: a user in the browser, or a user or service account through MCP.
impl UserPolicy {
    pub fn viewing(me: &impl HasPermissions, user: &User) -> Access {
        if hidden(me, user) {
            Access::deny_as_not_found()
        } else {
            Access::allow()
        }
    }

    pub async fn changing(me: &impl HasPermissions, user: &User) -> laravel::Result<Access> {
        if hidden(me, user) {
            return Ok(Access::deny_as_not_found());
        }

        Ok(if may_change(me, user).await? {
            Access::allow()
        } else {
            Access::deny(lang::get!(
                "This account holds permissions you don't. Only someone holding at least the same may change it."
            ))
        })
    }
}

fn hidden(me: &impl HasPermissions, user: &User) -> bool {
    user.is_super_admin && !sees_super_admins(me)
}

/// Whether `me` sees and changes the accounts of the super admins: only a super admin who is a person. A service
/// account never touches them, not even one that may act as a super admin.
pub fn sees_super_admins(me: &impl HasPermissions) -> bool {
    me.is_super_admin() && me.holder_tables() == HolderTables::USERS
}

/// The accounts hidden from `me`: the super admins, for everyone who doesn't see them, as in the user list, the
/// sign-in log and through MCP.
pub fn hidden_from(me: &impl HasPermissions) -> Option<laravel::db::Builder> {
    (!sees_super_admins(me)).then(|| {
        laravel::db::table("users")
            .select(["id"])
            .filter(laravel::db::col("is_super_admin").eq(true))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // A new appearance stops this match from compiling until it is listed in `ALL` too.
    #[test]
    fn every_appearance_is_offered() {
        let offered = |appearance| match appearance {
            Appearance::Light | Appearance::Dark | Appearance::System => Appearance::ALL.contains(&appearance),
        };

        assert!(
            [Appearance::Light, Appearance::Dark, Appearance::System]
                .into_iter()
                .all(offered)
        );
    }
}
