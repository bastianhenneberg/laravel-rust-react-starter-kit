use laravel::console::{Console, command};
use laravel_rust_audit::{Actor, act_as};
use laravel_rust_localization::trans_with;

use crate::actions;
use crate::actions::through::Through;

/// Make a user super admin, who switches the modules of this installation on and off.
#[command("super-admin")]
async fn super_admin(
    /// The user's email address.
    email: String,
    /// Take the right away again.
    #[arg(long)]
    revoke: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    act_as(&Actor::console("super-admin"));
    super::in_app_language(async {
        let Some(user) = super::user(&email, console).await? else {
            return Ok(1);
        };

        let changed = if revoke {
            Box::pin(actions::super_admin::revoke(Through::console(), user)).await
        } else {
            Box::pin(actions::super_admin::grant(Through::console(), user)).await
        };
        let user = match changed {
            Ok(user) => user,
            Err(error) => return super::refused(console, error),
        };

        let message = if revoke {
            "app.console.super_admin_revoked"
        } else {
            "app.console.super_admin_granted"
        };
        console.success(trans_with(message, [("email", user.email.as_str())]));

        Ok(0)
    })
    .await?
}
