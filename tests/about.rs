//! `about` names the application, the commit its release was built from and the version of Laravel for Rust, in the
//! installation's language. A test build is no release: the commit comes with `deploy/build-release.sh`, which the
//! deploy simulation checks.

use laravel::testing::prelude::*;

fn in_english() -> Application {
    app::testing::configure().with_envs([("APP_LOCALE", "en")]).create()
}

fn in_german() -> Application {
    app::testing::configure().with_envs([("APP_LOCALE", "de")]).create()
}

#[laravel::test(app = in_english)]
async fn about_names_the_app_its_build_and_laravel_for_rust(app: Application) -> laravel::Result<()> {
    let about = app.command("about").await;

    about.assert_successful();
    assert_eq!(
        about.output().lines().collect::<Vec<_>>(),
        [
            format!("Application: {}", laravel::config().app.name),
            "Revision: not a release build".to_owned(),
            format!("Laravel for Rust: {}", laravel::VERSION),
        ]
    );

    Ok(())
}

#[laravel::test(app = in_german)]
async fn about_speaks_the_installations_language(app: Application) -> laravel::Result<()> {
    let about = app.command("about").await;

    about.assert_successful();
    assert_eq!(
        about.output().lines().collect::<Vec<_>>(),
        [
            format!("Anwendung: {}", laravel::config().app.name),
            "Stand: kein Release-Build".to_owned(),
            format!("Laravel for Rust: {}", laravel::VERSION),
        ]
    );

    Ok(())
}
