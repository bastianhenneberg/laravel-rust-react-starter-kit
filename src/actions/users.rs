use std::collections::BTreeSet;
use std::fmt;

use laravel::auth::Passwords;
use laravel::cache::{self, LockTimeout};
use laravel::console::Console;
use laravel::db;
use laravel::lang;
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, Sometimes, Validate, invalid};
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::passwords::FirstPasswordLink;
use laravel_rust_authentication::{Sudo, security_log};
use laravel_rust_localization::locale;
use laravel_rust_permissions::{
    Catalog, HasPermissions, HolderTables, KeptForSelf, Permission, Role, ensure_may_grant, ensure_may_grant_to,
    forget_permissions_of, is_same_holder,
};
use laravel_rust_support::{Text, text};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::actions::through::Through;
use crate::actions::{ENDING_ATTEMPTS, email_change, first_password, super_admin};
use crate::features::MailStatus;
use crate::http::listing::Direction;
use crate::models::{AccountState, StoredLocale, User, UserPolicy, sees_super_admins};
use crate::support::printable::Printable;
use crate::{audit, avatar};

/// A new account an administrator sets up. Its owner chooses the password through a link: no administrator knows it.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct NewUser {
    #[validate(required, max_length(255), Printable)]
    pub name: String,
    #[validate(required, email, max_length(255), Printable)]
    pub email: String,
    #[validate(bail, distinct, max_items(50))]
    pub roles: Option<Vec<i64>>,
    #[validate(distinct)]
    pub permissions: Option<Vec<String>>,
}

/// The first super admin of an installation, created at the console: as with [`NewUser`], they choose their password
/// through a link.
#[derive(Debug, Validate)]
pub struct FirstSuperAdmin {
    #[validate(required, max_length(255), Printable)]
    pub name: String,
    #[validate(required, email, max_length(255), Printable)]
    pub email: String,
}

/// What an administrator changes about an account. The form sends only what its user changed, so whatever someone
/// else changed while it was open stays as they left it.
#[laravel::input]
#[validate(authorize(UserPolicy::update, route("user")))]
#[derive(Debug)]
pub struct ChangedUser {
    /// Left out, the name stays as it is.
    #[validate(required, max_length(255), Printable)]
    pub name: Sometimes<String>,
    /// Left out, the address stays as it is.
    #[validate(required, email, max_length(255), Printable)]
    pub email: Sometimes<String>,
    /// Left out, the account stays switched on or off as it is.
    pub is_active: Sometimes<bool>,
    /// Left out, the roles stay as they are; sent empty or as `null`, none are left.
    #[validate(bail, distinct, max_items(50))]
    pub roles: Sometimes<Option<Vec<i64>>>,
    /// The roles the form showed: only those `roles` added or took away against them change. Left out, those the
    /// account holds as the request comes in count as shown, so `roles` replaces them.
    #[validate(bail, distinct, max_items(50))]
    pub roles_seen: Sometimes<Option<Vec<i64>>>,
    /// Left out, the direct permissions stay as they are; sent empty or as `null`, none are left.
    #[validate(distinct)]
    pub permissions: Sometimes<Option<Vec<String>>>,
    /// As `roles_seen`, for `permissions`.
    #[validate(distinct)]
    pub permissions_seen: Sometimes<Option<Vec<String>>>,
}

/// Users on one page of the list.
pub const PER_PAGE: u64 = 25;

/// What the user list sorts by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum UserSort {
    #[default]
    Name,
    Email,
}

/// Whether an account may sign in, as the list filters by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum UserStatus {
    Active,
    Inactive,
}

impl UserStatus {
    pub const ALL: [UserStatus; 2] = [UserStatus::Active, UserStatus::Inactive];
}

/// How the user list is narrowed and sorted, as the URL says.
#[laravel::query]
#[derive(Debug, Default)]
pub struct UserFilter {
    /// Part of a name or an address, in any case.
    #[validate(max_length(255), Printable)]
    pub search: Option<String>,
    pub status: Option<UserStatus>,
    pub role: Option<i64>,
    pub sort: Option<UserSort>,
    pub direction: Option<Direction>,
    #[validate(min_value(1))]
    pub page: Option<u64>,
}

impl UserFilter {
    pub fn sorting(&self) -> (UserSort, Direction) {
        (self.sort.unwrap_or_default(), self.direction.unwrap_or_default())
    }
}

/// One page of the accounts `me` sees, narrowed and sorted as `filter` says; only a [super admin who is a
/// person](sees_super_admins) sees the super admins.
pub async fn page(me: &impl HasPermissions, filter: &UserFilter) -> laravel::Result<Paginator<User>> {
    let mut query = User::query();
    if !sees_super_admins(me) {
        query = query.filter(User::is_super_admin.eq(false));
    }
    if let Some(term) = filter.search.as_deref().map(str::trim).filter(|term| !term.is_empty()) {
        query = query.filter(User::name.contains(term) | User::email.contains(term));
    }
    if let Some(status) = filter.status {
        query = query.filter(User::is_active.eq(status == UserStatus::Active));
    }
    if let Some(role) = filter.role {
        let tables = HolderTables::USERS;
        let holders = db::table(tables.roles)
            .select([tables.key])
            .filter(db::col("role_id").eq(role));
        query = query.filter(User::id.is_in(holders));
    }

    let (sort, direction) = filter.sorting();
    query = match sort {
        UserSort::Name => query.order_by(direction.order(User::name)),
        UserSort::Email => query.order_by(direction.order(User::email)),
    };

    query
        .order_by(direction.order(User::id))
        .paginate(PER_PAGE)
        .page(filter.page)
        .await
}

/// Creates the account with its access for `me`, who may hand out only what they hold, all or nothing.
///
/// It starts switched on without a password anyone knows; the link to choose one confirms its address. Through a token
/// it starts without access.
pub async fn create(me: &impl HasPermissions, through: Through<'_>, input: NewUser) -> laravel::Result<User> {
    if through.is_token() {
        ensure_left_out_for_tokens([
            ("roles", input.roles.is_some()),
            ("permissions", input.permissions.is_some()),
        ])?;
    }
    let email = input.email.to_lowercase();
    ensure_email_free_for(me, &email, None).await?;
    let roles = chosen_roles(input.roles).await?;
    let permissions = chosen_permissions(input.permissions).await?;
    // Once before saving, and once more in the transaction, which holds the rows of the roles until it ends.
    ensure_may_grant(me, &roles, &permissions).await?;
    // The link to the first password goes out only after the administrator confirmed who they are, and only if it
    // arrives.
    through.confirm_access_change()?;
    ensure_mail_works(
        "email",
        text!("Without working email the account can't be created: the link to choose a password wouldn't arrive."),
    )
    .await?;

    let user = Box::pin(db::transaction(async |_| {
        ensure_may_grant(me, &roles, &permissions).await?;

        let user = create_awaiting_first_password(input.name, email, false).await?;

        user.sync_access(&roles, &permissions).await?;

        Ok(user)
    }))
    .await
    .or_else(email_taken_meanwhile)?;

    Ok(user)
}

/// A switched on account whose owner chooses its password through a link, which also confirms its address. Until then
/// it speaks its creator's language.
async fn create_awaiting_first_password(name: String, email: String, is_super_admin: bool) -> laravel::Result<User> {
    create!(User {
        name,
        email,
        email_verified_at: None::<laravel::time::Timestamp>,
        is_active: true,
        is_super_admin,
        mail_locale: StoredLocale::offered(&locale().tag())?,
        password: first_password::unusable_password()?,
    })
    .await
}

/// The advisory lock under which `users:create` checks for a super admin and creates the first one.
///
/// Two runs at once wait for each other, and the second finds the first one's super admin.
pub const FIRST_SUPER_ADMIN_LOCK: i64 = 0x7573_6572_735f_6372;

/// Creates the installation's first super admin, switched on and waiting for their first password, while no active
/// super admin exists.
///
/// It takes the command's [`Console`], so only a console command reaches it: whoever runs it holds the server, as no
/// request and no token does. With an active super admin, every further account comes from the browser, with sudo and
/// their rights checked; the console then only lends the right with `super-admin`.
pub async fn create_first_super_admin(_console: &mut Console, input: FirstSuperAdmin) -> laravel::Result<User> {
    input.validate().await?;
    let email = input.email.to_lowercase();

    db::transaction(async |_| {
        db::query!("SELECT pg_advisory_xact_lock({FIRST_SUPER_ADMIN_LOCK})")
            .statement()
            .await?;
        ensure_no_super_admin().await?;
        ensure_email_free(&email).await?;

        create_awaiting_first_password(input.name, email, true).await
    })
    .await
    .or_else(email_taken_meanwhile)
}

/// Refuses while the installation has an active super admin.
///
/// While every one of them still awaits their first password nobody can sign in to the browser, so the refusal names
/// the command that makes them a new link.
pub async fn ensure_no_super_admin() -> laravel::Result<()> {
    let active = super_admin::active().await?;
    if let Some(waiting) = active.first()
        && active
            .iter()
            .all(|admin| admin.account_state() == AccountState::AwaitingPassword)
    {
        invalid!(super_admin => lang::get!("The super admin :email still awaits their first password: \
            `authentication:first-password-link :email` makes a new link.", email = waiting.email.as_str()));
    }
    if !active.is_empty() {
        invalid!(super_admin => lang::get!("There is a super admin already: create further accounts in the browser."));
    }

    Ok(())
}

/// What saving did beyond the changes themselves.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a moved account's old address learns of it only through `announce_move`"]
pub struct Saved {
    /// An account switched off before its first password was switched on again: its address gets a new link to choose
    /// one.
    pub handed_over: bool,
    /// The address the account had before, when it moved to another, for [`announce_move`].
    pub moved_from: Option<String>,
}

/// Saves `changes` to `user` for `me`, who may [update](UserPolicy::update) them.
///
/// Whether `me` may is decided once more on the account's row, held until the save is through:
/// someone made super admin meanwhile keeps their address.
///
/// Switching on an account that was switched off before its first password hands it to whoever reads its mailbox,
/// through a new link to choose that password: nobody sets someone else's password. A token changes
/// neither address nor access, switches nobody back on, as that gives their access back, and doesn't switch a super
/// admin on or off: only a person in the browser does.
///
/// A move goes into the account's security log under whoever confirmed it in the browser, in the transaction that saves
/// it: whoever took over a session of a manager can't move an account to their own mailbox, reset its password and sign
/// in unseen (OWASP ASVS 6.3.7), and a move the log can't record doesn't happen.
///
/// Switching an account off ends its access for good: switched on again, its owner signs in anew. Switching
/// it on ends it as well, for an account switched off some other way or before the app did so.
pub async fn update(
    me: &impl HasPermissions,
    through: Through<'_>,
    user: &mut User,
    changes: ChangedUser,
    request: &Request,
) -> laravel::Result<Saved> {
    let is_active = changes.is_active.present().copied().unwrap_or(user.is_active);
    let switching = is_active != user.is_active;
    let new_name = changes.name.present().filter(|name| **name != user.name).cloned();
    let new_email = changes
        .email
        .present()
        .map(|email| email.to_lowercase())
        .filter(|email| *email != user.email);
    if through.is_token() {
        ensure_left_out_for_tokens([
            ("email", new_email.is_some()),
            ("roles", !changes.roles.is_missing()),
            ("permissions", !changes.permissions.is_missing()),
        ])?;
        ensure_token_may_switch(user, is_active)?;
    }
    // Locking yourself out needs a second administrator to undo.
    if is_same_holder(me, user) && !is_active {
        invalid!(is_active => lang::get!("You cannot deactivate yourself."));
    }

    // The address leads to the password through a reset link: moving it is a change of access.
    let moved_from = new_email.as_ref().map(|_| user.email.clone());
    let moved_by = moved_from.as_ref().map(|_| sudo_to_move(through)).transpose()?;
    let handing_over = is_active && user.account_state() == AccountState::SwitchedOffBeforeFirstPassword;
    if handing_over {
        ensure_mail_works(
            "is_active",
            text!(
                "Without working email the account can't be activated: the link to choose a password wouldn't arrive."
            ),
        )
        .await?;
        through.confirm_access_change()?;
    }
    if let Some(email) = &new_email {
        ensure_email_free_for(me, email, Some(user.id)).await?;
    }
    let (sent, access) = SentAccess::of(
        (changes.roles, changes.roles_seen),
        (changes.permissions, changes.permissions_seen),
        user,
    )
    .await?;
    // As in `create`: refused before saving, and checked once more in the transaction that holds the roles' rows.
    ensure_may_grant_sent(me, user, access.roles.as_deref(), access.permissions.as_deref()).await?;
    if access.changes {
        through.confirm_access_change()?;
    }
    let kept = laravel::resolve::<KeptForSelf>().await?;

    *user = Box::pin(db::transaction_with_attempts(ENDING_ATTEMPTS, async |_| {
        let access = sent.held_and_applied(me, user, through, &access).await?;

        let kept_before = if is_same_holder(me, user) {
            kept.held_by(me).await?
        } else {
            Vec::new()
        };

        let is_last_active = !is_active && super_admin::is_last_active(user).await?;
        let mut held = hold_to_change(me, user).await?;
        if through.is_token() && switching {
            ensure_token_may_switch(&held, is_active)?;
        }
        // The save starts from the row as someone may have changed it since this request read the account, and changes
        // only what the request changed against what it read: the rest stays as it is now, the audit log names only
        // what this save changes, and whoever answers with the account shows it as it is saved.
        let is_active = if switching { is_active } else { held.is_active };
        let name = new_name.unwrap_or_else(|| held.name.clone());
        let switched = held.is_active != is_active;
        // The mark also refuses the tokens a build without MCP leaves, and a code an agent hasn't exchanged yet.
        let marked = switched.then(|| laravel::now().timestamp());
        let credentials_changed_at = marked.or(held.credentials_changed_at);
        if is_last_active {
            invalid!(is_active => lang::get!("This is the last active super admin. Make someone else super admin \
                first."));
        }

        // An address the administrator sets counts right away, and no link for an older wish may replace it.
        let (email, pending_email) = match new_email {
            Some(email) => (email, None),
            None => (held.email.clone(), held.pending_email.clone()),
        };
        update!(held {
            name,
            email,
            pending_email,
            is_active,
            credentials_changed_at,
        })
        .await?;
        if switched {
            end_access(&held).await?;
        }

        if access.changes {
            sync_sent(&held, access.roles.as_deref(), access.permissions.as_deref()).await?;
        }
        if let Some(sudo) = &moved_by {
            security_log::address_changed(&held, sudo, request).await?;
        }

        kept.ensure_still_held_by(me, &kept_before).await?;

        Ok(held)
    }))
    .await
    .or_else(email_taken_meanwhile)?;

    Ok(Saved {
        handed_over: handing_over,
        moved_from,
    })
}

/// The confirmation of whoever moves an account to another address, which a token can't give.
fn sudo_to_move(through: Through<'_>) -> laravel::Result<Sudo<'_, User>> {
    let Some(sudo) = through.sudo() else {
        invalid!(confirmation => lang::get!("Confirm your password first."));
    };

    Ok(sudo)
}

/// Ends whatever lets `user`, just switched off or on, in, in the transaction that saves it: sessions, remembered
/// browsers, open links, tokens and connected agents. Being switched off only suspends them, so all of it would work
/// again once the account is switched on.
async fn end_access(user: &User) -> laravel::Result<()> {
    laravel_rust_authentication::revoke_everything(user).await?;
    #[cfg(feature = "mcp")]
    user.revoke_tokens().await?;

    Ok(())
}

/// Refuses a token that switches a super admin on or off, or a switched off account on.
fn ensure_token_may_switch(user: &User, is_active: bool) -> laravel::Result<()> {
    if user.is_super_admin && is_active != user.is_active {
        invalid!(is_active => lang::get!("Only a person in the browser switches a super admin on or off."));
    }
    if is_active && !user.is_active {
        invalid!(is_active => lang::get!("Only a person in the browser switches an account back on."));
    }

    Ok(())
}

/// Tells the old address `from` that `user` signs in with another one now, and who moved it.
pub async fn announce_move(through: Through<'_>, user: &User, from: &str) -> laravel::Result<()> {
    let by = through.person().map(|person| person.name.clone());

    email_change::tell_old_address(user, from, by).await
}

/// Sends `user`, switched on and still waiting for its first password, a link to choose it: when the account was just
/// created or handed over, or the last link expired.
///
/// Only an administrator who may look after the account and confirmed who they are sends one, with sudo in the browser
/// or with their own token that may write among the users; one link of either kind goes out per account in 15 minutes.
pub async fn send_password_link(
    through: Through<'_>,
    passwords: &Passwords<User>,
    user: &User,
    request: &Request,
) -> laravel::Result<FirstPasswordLink> {
    if user.account_state() != AccountState::AwaitingPassword {
        invalid!(password_link => lang::get!("This account isn't waiting for a password."));
    }
    ensure_mail_works(
        "password_link",
        text!("Without working email the account can't be activated: the link to choose a password wouldn't arrive."),
    )
    .await?;
    let proof = through.manage_proof(user).await?;

    first_password::send_password_link(&proof, passwords, request).await
}

/// Deletes the account of someone else for `me`, who may [change](UserPolicy::update) it.
///
/// Its tokens, the OAuth clients and grants built on them, its sessions, roles and permissions go with it; the logs
/// keep its name. A token doesn't delete a super admin, as it doesn't switch one off, nor the account it acts for: a
/// stolen token must not end the account that could see what it did. Your own account you delete in your profile.
pub async fn delete(me: &impl HasPermissions, through: Through<'_>, user: User) -> laravel::Result<()> {
    if is_same_holder(me, &user) {
        if through.is_token() {
            invalid!(user => lang::get!("A token can't delete the account it acts for."));
        }
        invalid!(user => lang::get!("You delete your own account in your profile."));
    }
    ensure_may_delete(through, &user)?;
    through.confirm_access_change()?;

    Box::pin(db::transaction_with_attempts(ENDING_ATTEMPTS, async |_| {
        let is_last_active = super_admin::is_last_active(&user).await?;
        let held = hold_to_change(me, &user).await?;
        ensure_may_delete(through, &held)?;

        erase(held, is_last_active).await
    }))
    .await
}

fn ensure_may_delete(through: Through<'_>, user: &User) -> laravel::Result<()> {
    if through.is_token() && user.is_super_admin {
        invalid!(user => lang::get!("Only a person in the browser deletes a super admin."));
    }

    Ok(())
}

/// The address of their own account, which its owner types to delete it, so a slip of the hand deletes nothing.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct DeletedAccount {
    #[validate(required, max_length(255))]
    pub email: String,
}

/// Deletes the account of the person in the browser, who confirmed who they are and typed its address: as
/// [`delete`], their own and nobody else's.
pub async fn delete_own(through: Through<'_>, confirmed: DeletedAccount) -> laravel::Result<()> {
    let Some(me) = through.person() else {
        return Err(laravel::abort(403));
    };
    through.confirm_access_change()?;
    // Addresses are stored in Unicode lower case, and the dialog compares the same way: `ÄNNE@…` is Änne's.
    if confirmed.email.trim().to_lowercase() != me.email.to_lowercase() {
        invalid!(email => lang::get!("Type the email address of your account."));
    }

    erase_unasked(me).await
}

/// Deletes the account at the console, which whoever holds the server runs: no rights to check, only the last active
/// super admin stays.
pub async fn delete_at_console(_console: &mut Console, user: User) -> laravel::Result<()> {
    erase_unasked(&user).await
}

/// Deletes `user` where no right to change them is asked for: at the console, or their own account.
async fn erase_unasked(user: &User) -> laravel::Result<()> {
    Box::pin(db::transaction_with_attempts(ENDING_ATTEMPTS, async |_| {
        let is_last_active = super_admin::is_last_active(user).await?;
        let held = hold(user).await?;

        erase(held, is_last_active).await
    }))
    .await
}

/// Deletes the account `held` in the transaction that [holds](hold) it: nothing kept for it outlives it (its tokens and
/// OAuth clients go in the model's `deleting` hook), and the picture's file goes once it is committed. The last active
/// super admin stays.
async fn erase(held: User, is_last_active: bool) -> laravel::Result<()> {
    if is_last_active {
        invalid!(user => lang::get!("This is the last active super admin. Make someone else super admin first."));
    }
    laravel_rust_authentication::revoke_everything(&held).await?;
    if let Some(name) = held.avatar.clone() {
        avatar::DeleteAvatar { name }.dispatch().await?;
    }
    held.delete().await?;

    Ok(())
}

/// [Holds](hold) `user` and decides on the account as it stands whether `me` may [change](UserPolicy::changing) them:
/// the decision before the transaction doesn't know who was made super admin or given a permission since.
async fn hold_to_change(me: &impl HasPermissions, user: &User) -> laravel::Result<User> {
    let held = hold(user).await?;
    forget_permissions_of(&held).await;
    UserPolicy::changing(me, &held).await?.authorize()?;

    Ok(held)
}

/// Holds `user`'s row until the transaction ends and reads it anew: an account deleted meanwhile answers `404`.
///
/// Their deletion holds it before it takes their tokens, and a token they make for themselves holds it before it is
/// made: tokens have no foreign key to their holder, so one made while the account goes would outlive it. A deletion
/// and a save hold it only after the active super admins, which they lock in order of their keys, so two of them never
/// wait for each other in opposite orders.
pub async fn hold(user: &User) -> laravel::Result<User> {
    User::query()
        .filter(User::id.eq(user.id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Holds every account until the transaction ends, in the order a deletion and a save hold theirs: the active super
/// admins, then the others by their keys.
///
/// For a change of no key: a row that names an account, such as the record of a sign-in, may still be added. A request
/// that added one and then waits for what this transaction holds, such as the sessions it ended, would otherwise wait
/// in a circle with it.
pub(crate) async fn hold_all() -> laravel::Result<()> {
    super_admin::switched_on()
        .lock_for_no_key_update()
        .pluck(User::id)
        .await?;
    User::query()
        .order_by(User::id)
        .lock_for_no_key_update()
        .pluck(User::id)
        .await?;

    Ok(())
}

/// Two saves at once both find the address free; the unique index refuses the later one, which so gets the same
/// answer as when it had come second.
fn email_taken_meanwhile<T>(error: laravel::Error) -> laravel::Result<T> {
    if db::is_unique_violation(&error) {
        invalid!(email => lang::get!("Another account already uses this email address."));
    }

    Err(error)
}

/// How many taken addresses one administrator may run into: ten at once, then one more every six minutes, as `Limit`
/// is a token bucket. A guessing administrator gets through ten addresses an hour, not a few thousand.
const TAKEN_ADDRESSES: Limit = Limit::per_hour(10);

/// Reported when an administrator ran into the address of an account hidden from them.
///
/// It goes to the monitor, and so to the super admins, where the build has it, every such try in the same group, which
/// sends its mail once; to the log alone in a build without it.
#[derive(Debug)]
pub struct HiddenAddressTried;

impl fmt::Display for HiddenAddressTried {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("An administrator tried the address of an account hidden from them")
    }
}

impl std::error::Error for HiddenAddressTried {}

// Checked against every account, the super admins hidden from `me` included: an address belongs to one account only. So
// whoever manages users can still tell that some account uses an address they guessed; an answer that hid it would have
// to claim a save that didn't happen. It doesn't go unseen, though: running into a hidden account is written to the
// audit log and reported to the super admins through the monitor, and `TAKEN_ADDRESSES` slows the guessing down. While
// `me` has none left, they check no address at all, free or taken, so a free one can't be told apart either.
async fn ensure_email_free_for(me: &impl HasPermissions, email: &str, except: Option<i64>) -> laravel::Result<()> {
    let key = format!(
        "taken-addresses:{}:{}",
        me.holder_tables().roles,
        me.permission_holder_id()
    );
    // Checking and counting under one lock: requests sent at once would otherwise all pass the check before any of
    // them counts.
    let holder = cache::lock(&format!("{key}:checking"), 10.seconds())?
        .block(5.seconds())
        .get(async || {
            rate_limit::check(&key, TAKEN_ADDRESSES).await??;
            let holder = holder_of(email, except).await?;
            if holder.is_some() {
                rate_limit::hit(&key, TAKEN_ADDRESSES).await?;
            }

            Ok(holder)
        })
        .await
        .map_err(throttled_while_waiting)?;
    let Some(holder) = holder else {
        return Ok(());
    };

    if !UserPolicy::viewing(me, &holder).allowed() {
        audit::hidden_address_tried().await?;
        laravel::report(HiddenAddressTried);
    }
    invalid!(email => lang::get!("Another account already uses this email address."));
}

/// Requests of one administrator piled up for longer than the lock waits come from guessing as well: they get the
/// answer a throttled request gets, not a page of their own.
fn throttled_while_waiting(error: laravel::Error) -> laravel::Error {
    if error.is::<LockTimeout>() {
        laravel::abort(429)
    } else {
        error
    }
}

/// As [`ensure_email_free_for`], at the console, where whoever holds the server sees every account.
async fn ensure_email_free(email: &str) -> laravel::Result<()> {
    if holder_of(email, None).await?.is_some() {
        invalid!(email => lang::get!("Another account already uses this email address."));
    }

    Ok(())
}

/// The account other than `except` with this address.
async fn holder_of(email: &str, except: Option<i64>) -> laravel::Result<Option<User>> {
    let mut others = User::query().filter(User::email.eq(email));
    if let Some(id) = except {
        others = others.filter(User::id.ne(id));
    }

    others.first().await
}

pub(crate) async fn chosen_roles(ids: Option<Vec<i64>>) -> laravel::Result<Vec<Role>> {
    let ids = ids.unwrap_or_default();
    let roles = Role::query().filter(Role::id.is_in(ids.clone())).get().await?;

    // Named under `roles` rather than `roles.0`, where the form shows it.
    if roles.len() != ids.len() {
        invalid!(roles => lang::get!("The selected role does not exist."));
    }

    Ok(roles)
}

/// Refuses roles and permissions `me` may not grant to `holder`, when a change sends any: a change that leaves both out
/// grants nothing, so it doesn't hold the holder either. Sent empty, they still hold it, so that every change of access
/// takes the holder before its row.
pub(crate) async fn ensure_may_grant_sent(
    me: &impl HasPermissions,
    holder: &impl HasPermissions,
    roles: Option<&[Role]>,
    permissions: Option<&[Permission]>,
) -> laravel::Result<()> {
    if roles.is_none() && permissions.is_none() {
        return Ok(());
    }

    ensure_may_grant_to(me, holder, roles.unwrap_or_default(), permissions.unwrap_or_default()).await
}

/// Gives `holder` the roles and direct permissions a change sent, after [`ensure_may_grant_sent`] in the same
/// transaction: both sent are one change of access, told once; one left out stays as it is.
pub(crate) async fn sync_sent(
    holder: &impl HasPermissions,
    roles: Option<&[Role]>,
    permissions: Option<&[Permission]>,
) -> laravel::Result<()> {
    match (roles, permissions) {
        (Some(roles), Some(permissions)) => holder.sync_access(roles, permissions).await,
        (Some(roles), None) => holder.sync_roles(roles).await,
        (None, Some(permissions)) => holder.sync_permissions(permissions).await,
        (None, None) => Ok(()),
    }
}

/// A set the form changed: what it sends, against what it showed when it opened.
#[derive(Debug)]
struct SetChange<T> {
    sent: BTreeSet<T>,
    seen: BTreeSet<T>,
}

impl<T: Ord + Clone> SetChange<T> {
    /// `seen` left out counts as `held`, what the holder held as the request came in: `sent` then replaces it.
    fn new(sent: impl IntoIterator<Item = T>, seen: Sometimes<Option<Vec<T>>>, held: &BTreeSet<T>) -> Self {
        let seen = match seen {
            Sometimes::Present(seen) => seen.unwrap_or_default().into_iter().collect(),
            Sometimes::Missing => held.clone(),
        };

        Self {
            sent: sent.into_iter().collect(),
            seen,
        }
    }

    /// What the holder ends up with, holding `held` now: what the sender added comes in, what they took away goes, and
    /// what someone else gave or took since the form opened stays as they left it.
    fn onto(&self, held: &BTreeSet<T>) -> BTreeSet<T> {
        held.iter()
            .filter(|item| self.sent.contains(*item) || !self.seen.contains(*item))
            .chain(self.sent.difference(&self.seen))
            .cloned()
            .collect()
    }
}

/// The roles and direct permissions a change sends, each against what the form showed; left out, they stay.
pub(crate) struct SentAccess {
    roles: Option<(SetChange<i64>, Vec<Role>)>,
    permissions: Option<SetChange<String>>,
}

/// A list a change sends, and the one the form showed when it opened.
pub(crate) type SentList<T> = (Sometimes<Option<Vec<T>>>, Sometimes<Option<Vec<T>>>);

/// What a holder holds once a [`SentAccess`] applies to what they hold now: `None` where it sends nothing.
#[derive(Debug)]
pub(crate) struct NewAccess {
    pub(crate) roles: Option<Vec<Role>>,
    pub(crate) permissions: Option<Vec<Permission>>,
    /// Whether that differs from what they hold now.
    pub(crate) changes: bool,
}

/// The roles and direct permissions a holder holds, read only where a change sends them.
struct Held {
    roles: Option<Vec<Role>>,
    permissions: Option<BTreeSet<String>>,
}

impl Held {
    async fn of(holder: &impl HasPermissions, roles: bool, permissions: bool) -> laravel::Result<Self> {
        Ok(Self {
            roles: if roles { Some(holder.roles().await?) } else { None },
            permissions: if permissions {
                let held = holder.direct_permissions().await?;
                Some(held.iter().map(|permission| permission.name().to_owned()).collect())
            } else {
                None
            },
        })
    }
}

impl SentAccess {
    /// The change, and what it makes of what `holder` holds as the request comes in.
    pub(crate) async fn of(
        (roles, roles_seen): SentList<i64>,
        (permissions, permissions_seen): SentList<String>,
        holder: &impl HasPermissions,
    ) -> laravel::Result<(Self, NewAccess)> {
        let held = Held::of(holder, !roles.is_missing(), !permissions.is_missing()).await?;
        let roles = match (roles, &held.roles) {
            (Sometimes::Present(ids), Some(held)) => {
                let sent = chosen_roles(ids).await?;
                let held: BTreeSet<i64> = held.iter().map(|role| role.id).collect();
                Some((SetChange::new(sent.iter().map(|role| role.id), roles_seen, &held), sent))
            }
            _ => None,
        };
        let permissions = match (permissions, &held.permissions) {
            (Sometimes::Present(names), Some(held)) => {
                let sent = chosen_permissions(names).await?;
                let sent = sent.iter().map(|permission| permission.name().to_owned());
                Some(SetChange::new(sent, permissions_seen, held))
            }
            _ => None,
        };
        let sent = Self { roles, permissions };
        let access = sent.applied(held).await?;

        Ok((sent, access))
    }

    /// Holds `holder`'s access, checks `before` against it, and applies the change to what they hold now that nobody
    /// else changes it. Someone may have given or taken a role since `before` was worked out. `before` still names
    /// everything the sender adds, so what they may grant is checked; but a change that made no difference then may
    /// make one now, and needs the confirmation.
    async fn held_and_applied(
        &self,
        me: &impl HasPermissions,
        holder: &impl HasPermissions,
        through: Through<'_>,
        before: &NewAccess,
    ) -> laravel::Result<NewAccess> {
        ensure_may_grant_sent(me, holder, before.roles.as_deref(), before.permissions.as_deref()).await?;
        let held = Held::of(holder, self.roles.is_some(), self.permissions.is_some()).await?;
        let access = self.applied(held).await?;
        if access.changes {
            through.confirm_access_change()?;
        }

        Ok(access)
    }

    async fn applied(&self, held: Held) -> laravel::Result<NewAccess> {
        let mut changes = false;
        let roles = match (&self.roles, held.roles) {
            (Some((change, sent)), Some(held)) => {
                let held_ids: BTreeSet<i64> = held.iter().map(|role| role.id).collect();
                let ids = change.onto(&held_ids);
                changes |= ids != held_ids;
                let mut roles: Vec<Role> = held
                    .into_iter()
                    .chain(sent.iter().cloned())
                    .filter(|role| ids.contains(&role.id))
                    .collect();
                roles.sort_unstable_by_key(|role| role.id);
                roles.dedup_by_key(|role| role.id);
                Some(roles)
            }
            _ => None,
        };
        let permissions = match (&self.permissions, held.permissions) {
            (Some(change), Some(held)) => {
                let names = change.onto(&held);
                changes |= names != held;
                Some(chosen_permissions(Some(names.into_iter().collect())).await?)
            }
            _ => None,
        };

        Ok(NewAccess {
            roles,
            permissions,
            changes,
        })
    }
}

pub(crate) async fn chosen_permissions(names: Option<Vec<String>>) -> laravel::Result<Vec<Permission>> {
    laravel::resolve::<Catalog>()
        .await?
        .permissions(&names.unwrap_or_default())
}

/// Refuses each field a token sent that only the browser sets, all at once, rather than quietly leaving it as it is.
fn ensure_left_out_for_tokens<const N: usize>(fields: [(&str, bool); N]) -> laravel::Result<()> {
    let refused = fields
        .into_iter()
        .filter(|(_, sent)| *sent)
        .fold(InvalidInput::new(), |refused, (field, _)| {
            refused.with(field, lang::get!("Only in the browser."))
        });

    if refused.errors().is_empty() {
        Ok(())
    } else {
        Err(refused.into())
    }
}

// The owner chooses the password through the mailbox, so the link has to get there.
async fn ensure_mail_works(field: &str, message: Text) -> laravel::Result<()> {
    if MailStatus::current().await?.is_working() {
        return Ok(());
    }

    Err(InvalidInput::new().with(field, lang::get!(message.english())).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A new status stops this match from compiling until it is listed in `ALL` too.
    #[test]
    fn every_status_is_offered() {
        let offered = |status| match status {
            UserStatus::Active | UserStatus::Inactive => UserStatus::ALL.contains(&status),
        };

        assert!([UserStatus::Active, UserStatus::Inactive].into_iter().all(offered));
    }

    #[test]
    fn a_set_change_applies_only_what_was_added_and_taken_away() {
        let set = |items: &[i64]| items.iter().copied().collect::<BTreeSet<i64>>();
        let change = SetChange::new([1, 3], Sometimes::Present(Some(vec![1, 2])), &set(&[1, 2]));

        // 3 added, 2 taken away; 4, given meanwhile, stays, and 1, taken meanwhile, doesn't come back.
        assert_eq!(change.onto(&set(&[2, 4])), set(&[3, 4]));
        assert_eq!(change.onto(&set(&[1, 2])), set(&[1, 3]));

        let replacing = SetChange::new([3], Sometimes::Missing, &set(&[1, 2]));
        assert_eq!(replacing.onto(&set(&[1, 2])), set(&[3]));
    }
}
