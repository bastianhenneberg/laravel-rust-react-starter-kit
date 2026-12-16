//! An account an administrator made, from its first moment to its first password: it gets none that works, and its
//! owner chooses one through a link, which also confirms the address.

use laravel::auth::Passwords;
use laravel::hash::PasswordHash;
use laravel::http::Request;
use laravel_rust_authentication::ManageProof;
use laravel_rust_authentication::passwords::{self, FirstPasswordLink};
use laravel_rust_localization::in_locale_of;
use laravel_rust_support::random_token;

use crate::mail::{LINK_MINUTES, SetPassword};
use crate::models::User;

/// A stored password no password matches, for an account whose owner chooses theirs through a link.
///
/// It isn't a bcrypt hash, which the framework's checks never accept and sign-in answers in the same time, so making it
/// costs no hashing. The random part keeps two of them apart, like two hashes.
pub fn unusable_password() -> laravel::Result<PasswordHash> {
    Ok(PasswordHash::from(format!("!{}", random_token(40)?)))
}

/// Whether `password` is one [`unusable_password`] made, which no hash is.
#[must_use]
pub fn is_unusable(password: &PasswordHash) -> bool {
    password.as_str().starts_with('!')
}

/// Sends the proof's target, a switched on account, a link to choose its password, which also confirms its address:
/// whoever chooses it reads the mailbox.
///
/// Only an administrator who may look after the account and confirmed who they are sends one, and it works whether or
/// not anyone may ask for a reset link themselves.
pub async fn send_password_link(
    proof: &ManageProof<'_, User>,
    passwords: &Passwords<User>,
    request: &Request,
) -> laravel::Result<FirstPasswordLink> {
    let user = proof.target();
    let forgot_password = laravel_rust_authentication::Methods::in_effect()
        .await?
        .password_reset();

    // On the heap: the package's future is large, and every handler and tool that sends a link would carry it.
    Box::pin(in_locale_of(
        user,
        passwords::send_first_password_link(
            proof,
            passwords,
            move |_, url| SetPassword {
                url,
                minutes: LINK_MINUTES,
                forgot_password,
            },
            request,
        ),
    ))
    .await
}
