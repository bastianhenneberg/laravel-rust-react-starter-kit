use app::http::handlers::{home, users};
use app::models::User;
use app::modules::{self, fixture};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use app::testing::PageTexts;
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;
use laravel_rust_permissions::{HasPermissions, roles};

#[laravel::test]
async fn guests_are_sent_on_to_the_login(app: Application) -> laravel::Result<()> {
    app.get(route!(home::show)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);

    Ok(())
}

#[laravel::test]
async fn users_come_home_to_the_module_they_used_last(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;

    app.get(route!(fixture::index)?).acting_as(&user).await.assert_ok();

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.last_used_module(), Some(&fixture::MODULE));

    app.get(route!(home::show)?)
        .acting_as(&user)
        .await
        .assert_redirect_to(route!(fixture::index)?);

    Ok(())
}

// The module used last leads only while it stays open: switched off, or its right taken away, home is the first module
// still open, in the order menus list them.
#[cfg(feature = "notes")]
#[laravel::test]
async fn home_leads_to_the_first_open_module_once_the_last_one_closes(app: Application) -> laravel::Result<()> {
    use app::modules::fixture::USE_FIXTURE;
    use app::modules::notes::handlers::notes;
    use app::permissions::MANAGE_NOTES;

    for close in ["switched off", "right taken away"] {
        let user = used_fixture_last().await?;
        user.give_permission(&MANAGE_NOTES).await?;
        app::testing::with_fixture().await?;
        app.get(route!(home::show)?)
            .acting_as(&user)
            .await
            .assert_redirect_to(route!(fixture::index)?);

        if close == "switched off" {
            fixture::MODULE.switch(false).await?;
        } else {
            user.revoke_permission(&USE_FIXTURE).await?;
        }

        app.get(route!(home::show)?)
            .acting_as(&user)
            .await
            .assert_redirect_to(route!(notes::index)?);
    }

    Ok(())
}

#[laravel::test]
async fn logging_in_leads_to_the_module_used_last(app: Application) -> laravel::Result<()> {
    let user = used_fixture_last().await?;

    let login = app
        .post(route!(sessions::store::<User>)?)
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;

    login.assert_redirect_to(route!(home::show)?);

    app.get(route!(home::show)?)
        .with_cookies_from(&login)
        .await
        .assert_redirect_to(route!(fixture::index)?);

    Ok(())
}

#[laravel::test]
async fn a_switched_off_module_is_not_remembered(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;
    fixture::MODULE.switch(false).await?;

    app.get(route!(fixture::index)?)
        .acting_as(&user)
        .await
        .assert_not_found();

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.last_module, None);

    Ok(())
}

#[laravel::test]
async fn a_module_stays_closed_to_whoever_lacks_its_right(app: Application) -> laravel::Result<()> {
    app::testing::with_fixture().await?;
    only_fixture().await?;
    let user = User::factory().create().await?;

    app.get(route!(fixture::index)?)
        .acting_as(&user)
        .await
        .assert_not_found();

    app.get(route!(home::show)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Home")
        .has_count("module_links", 0)
        .has_count("navigation", 0);

    assert_eq!(User::find_or_fail(user.id).await?.last_module, None);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn without_any_module_the_page_says_so_in_german_and_english(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;
    switch_every_module_off().await?;

    app.get(route!(home::show)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Home")
        .has_count("navigation", 0)
        .has_count("module_links", 0)
        .says("No module yet", "Noch kein Modul")
        .says(
            "No module has been enabled for you yet.",
            "Für dich ist noch kein Modul freigeschaltet.",
        );

    app.get(route!(home::show)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .component("Home")
        .says("No module yet", "No module yet")
        .says(
            "No module has been enabled for you yet.",
            "No module has been enabled for you yet.",
        );

    Ok(())
}

#[laravel::test]
async fn without_any_module_administrators_land_in_the_administration(app: Application) -> laravel::Result<()> {
    switch_every_module_off().await?;
    let user_manager = User::factory().create().await?;
    user_manager.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&user_manager).await?;
    let role_manager = User::factory().create().await?;
    role_manager.give_permission(&MANAGE_ROLES).await?;

    app.get(route!(home::show)?)
        .acting_as(&user_manager)
        .await
        .assert_redirect_to(route!(users::index)?);

    app.get(route!(home::show)?)
        .acting_as(&role_manager)
        .await
        .assert_redirect_to(route!(roles::index)?);

    Ok(())
}

#[laravel::test]
async fn hovering_a_module_link_does_not_count_as_using_it(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;

    app.get(route!(fixture::index)?)
        .acting_as(&user)
        .header("purpose", "prefetch")
        .await
        .assert_ok();

    assert_eq!(User::find_or_fail(user.id).await?.last_module, None);

    Ok(())
}

#[laravel::test]
async fn a_last_module_that_is_gone_counts_as_none(app: Application) -> laravel::Result<()> {
    let mut user = app::testing::fixture_user().await?;
    only_fixture().await?;
    laravel::model::update!(user {
        last_module: Some("lager")
    })
    .await?;

    app.post(route!(sessions::store::<User>)?)
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to(route!(home::show)?)
        .assert_authenticated_as(&user);

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.last_used_module(), None);
    app.get(route!(home::show)?)
        .acting_as(&user)
        .await
        .assert_redirect_to(route!(fixture::index)?);

    Ok(())
}

async fn used_fixture_last() -> laravel::Result<User> {
    let mut user = app::testing::fixture_user().await?;
    laravel::model::update!(user {
        last_module: Some("fixture")
    })
    .await?;

    Ok(user)
}

async fn switch_every_module_off() -> laravel::Result<()> {
    for module in modules::ALL {
        module.switch(false).await?;
    }

    Ok(())
}

// The app may have modules of its own beside the tests' own, open to everyone.
async fn only_fixture() -> laravel::Result<()> {
    for module in modules::ALL
        .iter()
        .copied()
        .filter(|module| **module != fixture::MODULE)
    {
        module.switch(false).await?;
    }

    Ok(())
}
