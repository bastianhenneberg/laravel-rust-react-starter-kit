use laravel::config::app::Environment;
use laravel::db::seeder;
use laravel::model::create;

use crate::models::User;

/// Sample data for a developer's own machine: an ordinary account, with no role and no super admin powers. Outside
/// local and testing it refuses, `--force` included, as an account whose password everybody knows doesn't belong on
/// a server. The first super admin of an installation comes from `users:create`.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    if !matches!(laravel::config().app.env, Environment::Local | Environment::Testing) {
        return Err(laravel::Error::msg(
            "the sample data is for local and testing only, `--force` included: create the first super admin with \
             `users:create`",
        ));
    }

    create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
    })
    .await?;

    Ok(())
}
