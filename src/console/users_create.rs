use laravel::console::{Console, command};
use laravel::db;
use laravel::lang;
use laravel_rust_audit::{Actor, act_as};
use laravel_rust_authentication::passwords::{self, CONSOLE_LINK_MINUTES};

use crate::actions::users::{self, FirstSuperAdmin};

/// Create the first super admin of this installation and show the link to their first password. Only while no active
/// super admin exists: further accounts come from the browser. Asks for what it isn't given, unless run without a
/// terminal or with --no-interaction.
#[command("users:create")]
async fn users_create(
    /// The address they sign in with.
    email: Option<String>,
    /// Their name.
    #[arg(long)]
    name: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    act_as(&Actor::console("users:create"));
    // Before any question: on an installation that has its super admin, there is nothing to ask for.
    if let Err(error) = users::ensure_no_super_admin().await {
        return super::refused(console, error);
    }
    let email = match email {
        Some(email) => email,
        None => {
            console
                .ask(lang::get!("What is the super admin's email address?"))
                .required(true)
                .await?
        }
    };
    let name = match name {
        Some(name) => name,
        None => console.ask(lang::get!("What is their name?")).required(true).await?,
    };

    // One transaction, so a link that can't be made leaves no account behind that nobody could sign in to.
    let created = Box::pin(db::transaction(async |_| {
        let user = users::create_first_super_admin(console, FirstSuperAdmin { name, email }).await?;
        let Some(link) = passwords::first_password_link_at_console(console, &user).await? else {
            return Err(laravel::Error::msg("a new super admin awaits no first password"));
        };

        Ok((user, link))
    }))
    .await;
    let (user, link) = match created {
        Ok(created) => created,
        Err(error) => return super::refused(console, error),
    };

    console.line(link.expose());
    console.success(lang::get!(
        ":email is super admin. With the link above they choose their password, once, within :minutes minutes; then \
         they set up two-factor sign-in. Expired? `authentication:first-password-link :email` makes a new one.",
        email = user.email.as_str(),
        minutes = CONSOLE_LINK_MINUTES
    ));

    Ok(0)
}
