//! Every installation has the administrator role from its migrations; the sample data stays on a developer's machine.

use app::models::User;
use laravel::testing::prelude::*;
#[cfg(feature = "passkeys")]
use laravel_rust_authentication::Methods;
use laravel_rust_permissions::Role;

#[laravel::test]
async fn migrating_alone_brings_the_administrator_role(app: Application) -> laravel::Result<()> {
    let roles = Role::query().get().await?;

    assert_eq!(roles.len(), 1);
    assert_eq!(roles[0].name, "Administrator");
    assert!(roles[0].is_system);
    app.assert_database_count("role_permissions", 0).await;

    Ok(())
}

// Two differ from the authentication package's defaults: passkeys on, and addresses unconfirmed until mail works.
#[cfg(feature = "passkeys")]
#[laravel::test]
async fn migrating_alone_stores_the_installations_sign_in_settings(_app: Application) -> laravel::Result<()> {
    let settings = serde_json::to_value(Methods::current().await?)?;

    assert_eq!(settings["passkeys"], true);
    assert_eq!(settings["email_verification"], false);
    assert_eq!(settings["registration"], false);
    assert_eq!(settings["managers_need_second_factor"], true);

    Ok(())
}

#[laravel::test]
async fn the_sample_data_brings_no_super_admin_and_no_role(app: Application) -> laravel::Result<()> {
    app.command("db:seed").await.assert_successful();

    let user = User::query().first_or_fail().await?;
    assert_eq!(user.email, "test@example.com");
    assert!(!user.is_super_admin);
    app.assert_database_count("user_roles", 0).await;

    Ok(())
}

#[laravel::test]
async fn the_sample_data_refuses_outside_local_and_testing(app: Application) -> laravel::Result<()> {
    app::testing::in_production_on_this_database()
        .await?
        .command("db:seed --force")
        .await
        .assert_failed()
        .assert_error_output_contains("users:create");

    app.assert_database_count("users", 0).await;

    Ok(())
}
