use laravel::db;
use laravel::lang;
use laravel::model::update;
use laravel::validation::invalid;

use crate::actions::through::Through;
use crate::actions::users;
use crate::models::User;

/// Makes `user` a super admin: a person in the browser with their own password, or the console, never a token,
/// and never for whoever asks.
pub async fn grant(through: Through<'_>, user: User) -> laravel::Result<User> {
    change(through, user, true).await
}

/// Takes the super admin right from `user`, by the same rules as [`grant`], so nobody locks themselves out. It keeps
/// the last active super admin.
pub async fn revoke(through: Through<'_>, user: User) -> laravel::Result<User> {
    change(through, user, false).await
}

async fn change(through: Through<'_>, user: User, granted: bool) -> laravel::Result<User> {
    if through.is_token() {
        invalid!(super_admin => lang::get!("Only a person in the browser switches a super admin on or off."));
    }
    if through.person().is_some_and(|person| person.id == user.id) {
        invalid!(super_admin => lang::get!("You cannot change your own super admin right."));
    }
    through.confirm_access_change()?;

    db::transaction(async |_| {
        if !granted && is_last_active(&user).await? {
            invalid!(super_admin => lang::get!("This is the last active super admin. Make someone else super admin \
                first."));
        }

        // The account as it is by now: a second click at the same moment changes nothing more, and logs nothing.
        let mut held = users::hold(&user).await?;
        update!(held {
            is_super_admin: granted
        })
        .await?;

        Ok(held)
    })
    .await
}

/// Whether `user` is the only active super admin left, asked in the transaction that would take them away. It
/// locks the active super admins until that transaction ends: a second save taking one away waits for it, then
/// counts without the one it took.
pub(crate) async fn is_last_active(user: &User) -> laravel::Result<bool> {
    Ok(hold_active().await? == [user.id])
}

/// Holds the active super admins until the transaction ends, in order of their keys, and answers with their keys.
/// Whoever holds other accounts as well holds these first.
pub(crate) async fn hold_active() -> laravel::Result<Vec<i64>> {
    switched_on().lock_for_update().pluck(User::id).await
}

/// The super admins who are switched on, the longest-serving first.
pub(crate) async fn active() -> laravel::Result<Vec<User>> {
    switched_on().get().await
}

/// The super admins who are switched on, in order of their keys: the order in which every transaction holds them.
pub(crate) fn switched_on() -> db::Builder<User> {
    User::query()
        .filter(User::is_super_admin.eq(true))
        .filter(User::is_active.eq(true))
        .order_by(User::id)
}
