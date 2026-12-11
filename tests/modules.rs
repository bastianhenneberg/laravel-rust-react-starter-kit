use app::http::handlers::profile;
use app::models::User;
use app::modules::{self, fixture};
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;

#[laravel::test]
async fn guests_cannot_open_a_module(app: Application) -> laravel::Result<()> {
    app::testing::with_fixture().await?;

    app.get(route!(fixture::index)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);

    Ok(())
}

#[laravel::test]
async fn a_module_brings_its_start_page_and_menu(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;
    let index = position_of_fixture(&app, &user).await?;

    let response = app.get(route!(fixture::index)?).acting_as(&user).await;
    let page = response.assert_inertia();
    // `component` also looks for the page's file, which the tests' own module has none of.
    assert_eq!(page.page().component, "fixture/Index");
    page.equals(&format!("module_links.{index}.href"), "/fixture")
        .equals(&format!("module_links.{index}.icon"), "toggle-right")
        .equals(&format!("module_links.{index}.active"), true)
        .has_count("navigation", 1)
        .equals("navigation.0.href", "/fixture");

    Ok(())
}

#[laravel::test]
async fn outside_of_a_module_no_module_is_current(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("module_links", app::testing::module_bar(&app, &user).await?.len())
        .equals(
            &format!("module_links.{}.active", position_of_fixture(&app, &user).await?),
            false,
        );

    Ok(())
}

#[laravel::test]
async fn guests_do_not_learn_which_modules_exist(app: Application) -> laravel::Result<()> {
    app::testing::with_fixture().await?;

    app.get(route!(sessions::create)?)
        .await
        .assert_inertia()
        .has_count("module_links", 0)
        .has_count("navigation", 0);

    Ok(())
}

#[test]
fn a_module_is_named_in_its_url_as_it_is_stored() {
    for module in modules::ALL {
        assert_eq!(json!(module), json!(module.name));
        assert_eq!(module.home(), format!("/{}", module.name));
    }
}

async fn position_of_fixture(app: &Application, user: &User) -> laravel::Result<usize> {
    Ok(app::testing::module_bar(app, user)
        .await?
        .iter()
        .position(|module| **module == fixture::MODULE)
        .unwrap_or_default())
}
