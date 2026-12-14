//! What is left of the sign-ups from before the authentication package: accounts that signed up and were never
//! confirmed. New sign-ups wait in the package until confirmed and become accounts only then.

use laravel::auth::Passwords;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::http::Request;
use laravel::model::update;
use laravel::prelude::*;
use laravel_rust_authentication::ManageProof;
use laravel_rust_authentication::passwords::{self, FirstPasswordLink};
use laravel_rust_localization::in_locale_of;
use laravel_rust_support::random_token;

use crate::mail::{LINK_MINUTES, SetPassword};
use crate::models::User;

/// Unconfirmed accounts untouched for this long go, so abandoned and unwanted sign-ups don't pile up.
const UNCONFIRMED_DAYS: i64 = 7;

/// Deletes accounts that were never confirmed and haven't changed for a week, as long as nobody gave them rights
/// and they never signed in: what an administrator touched stays. Their MCP tokens go with them, though such an
/// account can't have made any. The audit log notes each as one batch, as the delete by query fires no model event.
pub async fn prune_unconfirmed() -> laravel::Result<u64> {
    let cutoff = laravel::now() - UNCONFIRMED_DAYS.days();

    db::transaction(async |_| {
        let deleted = db::query!(
            "DELETE FROM users WHERE email_verified_at IS NULL AND is_active = false AND is_super_admin = false
                AND updated_at < {cutoff}
                AND NOT EXISTS (SELECT 1 FROM user_roles WHERE user_roles.user_id = users.id)
                AND NOT EXISTS (SELECT 1 FROM user_permissions WHERE user_permissions.user_id = users.id)
                AND NOT EXISTS (SELECT 1 FROM sessions WHERE sessions.user_id = users.id)
                RETURNING *"
        )
        .select_as::<User>()
        .await?;
        #[cfg(feature = "mcp")]
        laravel_rust_api_tokens::revoke_tokens_of(&deleted).await?;
        laravel_rust_audit::audit_deleted_many(&deleted).await?;

        Ok(deleted.len() as u64)
    })
    .await
}

/// Makes the password of a never confirmed account useless and ends its sessions, for an administrator switching
/// it on. Belongs in the same transaction as switching it on, so the password from the sign-up never works. It has
/// no MCP tokens to end: a sign-up nobody confirmed stays switched off until now, so it never signed in.
pub async fn discard_password(user: &mut User) -> laravel::Result<()> {
    update!(user {
        password: unusable_password()?
    })
    .await?;
    laravel_rust_authentication::revoke_everything(&*user).await
}

/// A stored password no password matches, for an account whose owner chooses theirs through a link. It isn't a
/// bcrypt hash, which the framework's checks never accept and sign-in answers in the same time, so making it costs no
/// hashing. The random part keeps two of them apart, like two hashes.
pub fn unusable_password() -> laravel::Result<PasswordHash> {
    Ok(PasswordHash::from(format!("!{}", random_token(40)?)))
}

/// Sends the proof's target, a switched on account, a link to choose its password, which also confirms its address:
/// whoever chooses it reads the mailbox. Only an administrator who may look after the account and confirmed who they
/// are sends one, and it works whether or not anyone may ask for a reset link themselves.
pub async fn send_password_link(
    proof: &ManageProof<'_, User>,
    passwords: &Passwords<User>,
    request: &Request,
) -> laravel::Result<FirstPasswordLink> {
    let user = proof.target();
    let forgot_password = laravel_rust_authentication::Methods::in_effect()
        .await?
        .password_reset();

    // On the heap: the package's future is large, and every handler and tool that sends a link would carry it...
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
