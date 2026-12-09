use app::http::handlers::profile;
use app::modules::{self, notes};
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;

#[laravel::test]
async fn guests_cannot_open_a_module(app: Application) -> laravel::Result<()> {
    app::testing::with_notes().await?;

    app.get(route!(notes::handlers::notes::index)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);

    Ok(())
}

#[laravel::test]
async fn a_module_brings_its_start_page_and_menu(app: Application) -> laravel::Result<()> {
    let user = app::testing::note_keeper().await?;
    let index = position_of_notes();

    app.get(route!(notes::handlers::notes::index)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("notes/Index")
        .equals(&format!("module_links.{index}.href"), "/notes")
        .equals(&format!("module_links.{index}.icon"), "notebook-pen")
        .equals(&format!("module_links.{index}.active"), true)
        .has_count("navigation", 1)
        .equals("navigation.0.href", "/notes");

    Ok(())
}

#[laravel::test]
async fn outside_of_a_module_no_module_is_current(app: Application) -> laravel::Result<()> {
    let user = app::testing::note_keeper().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("module_links", modules::ALL.len())
        .equals(&format!("module_links.{}.active", position_of_notes()), false);

    Ok(())
}

#[laravel::test]
async fn guests_do_not_learn_which_modules_exist(app: Application) -> laravel::Result<()> {
    app::testing::with_notes().await?;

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

fn position_of_notes() -> usize {
    modules::ALL
        .iter()
        .position(|module| **module == notes::MODULE)
        .unwrap_or_default()
}
