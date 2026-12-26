//! The password the forms of the packages ask for: the role pages and the MCP tokens. The application's own forms
//! ask for the authentication package's sudo instead, one confirmation for a while.

use laravel::OrAbort;
use laravel::hash::Password;
use laravel::http::Request;
use laravel::lang;
use laravel::validation::invalid;
use laravel_rust_authentication::passwords::{self, PasswordCheck};
use laravel_rust_permissions::PasswordConfirmation;
use laravel_rust_support::Text;

use crate::models::User;

/// Proves that whoever holds `user`'s session also knows the password, before a change that a stranger at an open
/// screen must not make.
///
/// `required` says on the field why the password is asked for, when it is missing. A wrong password counts toward the
/// account's lock, and the tries are the ones confirming with sudo has.
pub async fn confirm(
    user: &User,
    password: Option<&Password>,
    request: &Request,
    required: Text,
) -> laravel::Result<()> {
    let Some(password) = password else {
        invalid!(current_password => lang::get!(required.english()));
    };

    check(user, password, request).await
}

/// [`confirm`] for a form that already requires the field.
async fn check(user: &User, password: &Password, request: &Request) -> laravel::Result<()> {
    match passwords::check(user, password, request).await? {
        PasswordCheck::Right => Ok(()),
        PasswordCheck::Throttled { seconds } => {
            invalid!(current_password => lang::get!("Too many wrong passwords. Please try again in :seconds s.", seconds = seconds))
        }
        _ => invalid!(current_password => lang::get!("The password is incorrect.")),
    }
}

/// The role pages' password check: the same as for the MCP tokens, so wrong guesses there count against the same
/// limit and lock.
#[derive(Debug)]
pub struct RolePasswords;

impl PasswordConfirmation for RolePasswords {
    async fn confirm(&self, request: &Request, password: &Password) -> laravel::Result<()> {
        let user = request.user::<User>().await?.or_abort(401)?;

        check(&user, password, request).await
    }
}
