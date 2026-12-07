mod super_admin;
mod users_create;
mod users_delete;

use laravel::console::Console;
use laravel::schedule::{self, Schedule};
use laravel::validation::InvalidInput;
use laravel_rust_localization::{Detector, Scope, Translator, trans_with};

use crate::actions::{mcp, registration};
use crate::models::User;

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .call(prune_unconfirmed_accounts)
        .name("prune-unconfirmed-accounts")
        .daily()
        .on_one_runner();
    schedule
        .call(prune_mcp_log)
        .name("prune-mcp-log")
        .daily()
        .on_one_runner();
    schedule
        .call(prune_expired_tokens)
        .name("prune-expired-tokens")
        .daily()
        .on_one_runner();
    schedule.call(prune_oauth).name("prune-oauth").daily().on_one_runner();
}

async fn prune_unconfirmed_accounts() -> laravel::Result<()> {
    let deleted = registration::prune_unconfirmed().await?;
    tracing::info!(deleted, "deleted accounts that were never confirmed");

    Ok(())
}

async fn prune_mcp_log() -> laravel::Result<()> {
    let deleted = mcp::prune_log().await?;
    tracing::info!(deleted, "deleted MCP log entries past their keeping");

    Ok(())
}

async fn prune_expired_tokens() -> laravel::Result<()> {
    let deleted = mcp::prune_expired_tokens().await?;
    tracing::info!(deleted, "deleted tokens that expired");

    Ok(())
}

async fn prune_oauth() -> laravel::Result<()> {
    let deleted = laravel_rust_oauth::prune().await?;
    tracing::info!(
        deleted,
        "deleted agents' codes, refresh tokens and grants that can't be used any more"
    );

    Ok(())
}

/// The user with this address, or none after saying so.
async fn user(email: &str, console: &mut Console) -> laravel::Result<Option<User>> {
    let user = User::query()
        .filter(User::email.eq(email.to_lowercase()))
        .first()
        .await?;

    if user.is_none() {
        console.error(trans_with("app.console.no_user", [("email", email)]));
    }

    Ok(user)
}

/// Runs `work` in the installation's language, which the console speaks as the pages do for whoever never chose one.
/// The scope knows the languages the installation offers, so an account made here keeps that language for its mails.
async fn in_app_language<F: IntoFuture>(work: F) -> laravel::Result<F::Output> {
    let translator = laravel::resolve::<Translator>().await?;
    let supported = laravel::resolve::<Detector>().await?.supported().to_vec();
    let language = translator.default_locale().clone();

    Ok(Scope::new((*translator).clone(), language)
        .with_supported(supported)
        .run(work.into_future())
        .await)
}

/// Shows why an action refused, and ends the command with exit code 1; any other error goes on.
fn refused(console: &mut Console, error: laravel::Error) -> laravel::Result<u8> {
    let Some(refused) = error.downcast_ref::<InvalidInput>() else {
        return Err(error);
    };
    for message in crate::app::translate_errors(refused.clone())
        .errors()
        .values()
        .flatten()
    {
        console.error(message);
    }

    Ok(1)
}
