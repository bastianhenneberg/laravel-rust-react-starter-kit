use laravel::console::{Console, command};
use laravel::lang;
use laravel_rust_audit::{Actor, act_as};

use crate::actions::users;

/// Delete an account with everything kept for it: tokens, OAuth clients, sessions, roles and its picture. The logs
/// keep its name. Asks first, unless given --force; the last active super admin stays.
#[command("users:delete")]
async fn users_delete(
    /// The address the account signs in with.
    email: String,
    /// Delete without asking.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    act_as(&Actor::console("users:delete"));
    let Some(user) = super::user(&email, console).await? else {
        return Ok(1);
    };
    let address = user.email.clone();
    let asked = lang::get!("app.console.confirm_delete", email = address.as_str());
    if !force && !console.confirm(asked).default(false).await? {
        console.line(lang::get!("app.console.nothing_deleted", email = address.as_str()));
        return Ok(1);
    }

    if let Err(error) = Box::pin(users::delete_at_console(console, user)).await {
        return super::refused(console, error);
    }
    console.success(lang::get!("app.console.user_deleted", email = address.as_str()));

    Ok(0)
}
