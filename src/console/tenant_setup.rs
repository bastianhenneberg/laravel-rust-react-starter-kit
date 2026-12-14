use laravel::console::{Console, command};
use laravel::{db, mail};
use laravel_rust_audit::{Actor, act_as};
use laravel_rust_authentication::passwords::{self, CONSOLE_LINK_MINUTES};
use laravel_rust_localization::trans_with;

use crate::actions::users::{self, FirstSuperAdmin};
use crate::mail::SetPassword;

/// Make a new tenant's first super admin and mail them the link to their first password, which points to the tenant's
/// host. The tenancy package runs it in the tenant's process, after its migrations, when the tenant is made with an
/// administrator.
#[command("tenant:setup")]
async fn tenant_setup(
    /// The first super admin's address; without it, the tenant gets none yet.
    #[arg(long)]
    admin: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(email) = admin else {
        return Ok(0);
    };
    act_as(&Actor::console("tenant:setup"));
    super::in_app_language(async {
        let forgot_password = laravel_rust_authentication::Methods::in_effect()
            .await?
            .password_reset();
        // One transaction: an account whose link never went out is one nobody could sign in to.
        let made = Box::pin(db::transaction(async |_| {
            let admin = FirstSuperAdmin {
                name: email.clone(),
                email: email.clone(),
            };
            let user = users::create_first_super_admin(console, admin).await?;
            let Some(link) = passwords::first_password_link_at_console(console, &user).await? else {
                return Err(laravel::Error::msg("a new super admin awaits no first password"));
            };
            mail::to(&user.email)
                .queue(SetPassword {
                    url: link.expose().to_owned(),
                    minutes: CONSOLE_LINK_MINUTES.unsigned_abs(),
                    forgot_password,
                })
                .await
        }))
        .await;
        match made {
            Ok(()) => {
                console.success(trans_with(
                    "app.console.tenant_admin_mailed",
                    [
                        ("email", email.as_str()),
                        ("minutes", &CONSOLE_LINK_MINUTES.to_string()),
                    ],
                ));
                Ok(0)
            }
            Err(error) => super::refused(console, error),
        }
    })
    .await?
}
