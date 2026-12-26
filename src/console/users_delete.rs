use laravel::console::{Console, command};
use laravel::lang;
use laravel_rust_audit::{Actor, act_as};
use laravel_rust_support::{Text, text};

use crate::actions::users;

/// What is asked first: a build with MCP has tokens to delete, too.
const ASKED: Text = if cfg!(feature = "mcp") {
    text!("Delete the account :email with its tokens and sign-ins?")
} else {
    text!("Delete the account :email with its sign-ins?")
};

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
    let asked = lang::get!(ASKED.english(), email = address.as_str());
    if !force && !console.confirm(asked).default(false).await? {
        console.line(lang::get!("Nothing deleted; :email stays.", email = address.as_str()));
        return Ok(1);
    }

    if let Err(error) = Box::pin(users::delete_at_console(console, user)).await {
        return super::refused(console, error);
    }
    console.success(lang::get!(":email is deleted.", email = address.as_str()));

    Ok(0)
}
