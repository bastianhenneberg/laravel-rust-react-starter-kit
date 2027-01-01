mod about;
mod super_admin;
#[cfg(feature = "tenancy")]
mod tenant_setup;
mod users_create;
mod users_delete;

use laravel::console::Console;
use laravel::lang;
use laravel::validation::InvalidInput;

use crate::models::User;

/// The user with this address, or none after saying so.
async fn user(email: &str, console: &mut Console) -> laravel::Result<Option<User>> {
    let user = User::query()
        .filter(User::email.eq(email.to_lowercase()))
        .first()
        .await?;

    if user.is_none() {
        console.error(lang::get!(
            "There is no user with the email address :email.",
            email = email
        ));
    }

    Ok(user)
}

/// Shows why an action refused, and ends the command with exit code 1; any other error goes on.
fn refused(console: &mut Console, error: laravel::Error) -> laravel::Result<u8> {
    let Some(refused) = error.downcast_ref::<InvalidInput>() else {
        return Err(error);
    };
    for message in refused.errors().values().flatten() {
        console.error(message);
    }

    Ok(1)
}
