use app::features::Theme;
use app::http::handlers::profile;
use app::http::handlers::super_admin::theme;
use app::models::{Appearance, User};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;
use laravel_rust_permissions::HasPermissions;

const FOLLOWS_THE_SYSTEM: &str = "prefers-color-scheme: dark";

#[laravel::test(app = app::testing::in_german)]
async fn guests_follow_the_system_and_choose_nothing(app: Application) -> laravel::Result<()> {
    app.get(route!(sessions::create)?)
        .await
        .assert_see_html(r#"<html lang="de" dir="ltr" data-theme="standard">"#)
        .assert_see(FOLLOWS_THE_SYSTEM);

    app.get(route!(sessions::create)?)
        .header("accept-language", "en")
        .await
        .assert_see_html(r#"<html lang="en" dir="ltr" data-theme="standard">"#);

    let user = User::factory().create().await?;

    app.put(route!(profile::appearance::update)?)
        .form([("appearance", "dark")])
        .await
        .assert_redirect_to(route!(sessions::create)?);

    app.get(route!(theme::edit)?).await.assert_not_found();

    app.put(route!(theme::update)?)
        .json(json!({ "theme": "warm" }))
        .await
        .assert_not_found();

    app.assert_database_has("users", json!({ "id": user.id, "appearance": "system" }))
        .await;
    app.get(route!(sessions::create)?)
        .await
        .assert_see_html(r#"data-theme="standard""#);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn the_chosen_appearance_is_rendered_before_the_page_loads(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .form([("appearance", "pink")])
        .await
        .assert_invalid(&["appearance"]);

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .form([("appearance", "")])
        .await
        .assert_invalid(&["appearance"]);

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .form([("appearance", "dark")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("profile/Edit")
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.profile.appearance_saved" }),
        );

    app.assert_database_has("users", json!({ "id": user.id, "appearance": "dark" }))
        .await;
    let user = User::find_or_fail(user.id).await?;
    assert_eq!(user.appearance, Appearance::Dark);

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_see_html(r#"<html lang="de" dir="ltr" data-theme="standard" class="dark">"#)
        .assert_dont_see(FOLLOWS_THE_SYSTEM);

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("profile.appearance", "dark")
        .equals("auth.user.appearance", "dark");

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .form([("appearance", "light")])
        .await
        .assert_valid(&["appearance"]);
    let user = User::find_or_fail(user.id).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_see_html(r#"<html lang="de" dir="ltr" data-theme="standard">"#)
        .assert_dont_see(FOLLOWS_THE_SYSTEM);

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .form([("appearance", "system")])
        .await
        .assert_valid(&["appearance"]);
    let user = User::find_or_fail(user.id).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_see_html(r#"<html lang="de" dir="ltr" data-theme="standard">"#)
        .assert_see(FOLLOWS_THE_SYSTEM);

    Ok(())
}

#[laravel::test]
async fn only_the_super_admin_chooses_the_theme(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    app.get(route!(theme::edit)?).acting_as(&admin).await.assert_not_found();

    app.put(route!(theme::update)?)
        .acting_as(&admin)
        .json(json!({ "theme": "warm" }))
        .await
        .assert_not_found();

    app.get(route!(profile::edit)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .missing("super_admin_menu");

    let super_admin = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&super_admin).await?;

    app.put(route!(theme::update)?)
        .acting_as(&super_admin)
        .json(json!({ "theme": "lila" }))
        .await
        .assert_invalid(&["theme"]);

    app.get(route!(profile::edit)?)
        .acting_as(&super_admin)
        .await
        .assert_inertia()
        .equals("super_admin_menu.1.title", "Theme")
        .equals("super_admin_menu.1.href", "/super-admin/theme");

    app.get(route!(theme::edit)?)
        .acting_as(&super_admin)
        .await
        .assert_see_html(r#"data-theme="standard""#)
        .assert_inertia()
        .component("super-admin/Theme")
        .equals("theme", "standard")
        .equals("choices", json!(["standard", "blue", "warm"]))
        .equals("action", route!(theme::update)?);

    // Sent as the page's form sends it: the page it lands on keeps its frame, theme included.
    app.put(route!(theme::update)?)
        .acting_as(&super_admin)
        .json(json!({ "theme": "warm" }))
        .header("X-Inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("super-admin/Theme")
        .equals("theme", "warm")
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.super_admin.theme.saved" }),
        );

    assert_eq!(Theme::current().await?, Theme::Warm);

    // Everyone sees the same, signed in or not.
    app.get(route!(profile::edit)?)
        .acting_as(&admin)
        .await
        .assert_see_html(r#"data-theme="warm""#)
        .assert_inertia()
        .equals("theme", "warm");

    app.get(route!(sessions::create)?)
        .await
        .assert_see_html(r#"data-theme="warm""#);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn appearance_and_theme_speak_german_and_english(app: Application) -> laravel::Result<()> {
    let user = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&user).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("translations.app.profile.appearance", "Darstellung")
        .equals("translations.app.profile.light", "Hell")
        .equals("translations.app.profile.dark", "Dunkel")
        .equals("translations.app.profile.system", "Wie das System")
        .equals("translations.app.profile.appearance_saved", "Darstellung gespeichert.");

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("translations.app.profile.appearance", "Appearance")
        .equals("translations.app.profile.light", "Light")
        .equals("translations.app.profile.dark", "Dark")
        .equals("translations.app.profile.system", "Same as the system")
        .equals("translations.app.profile.appearance_saved", "Appearance saved.");

    app.get(route!(theme::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("translations.app.super_admin.theme.title", "Theme")
        .equals("translations.app.super_admin.theme.standard", "Standard")
        .equals("translations.app.super_admin.theme.blue", "Blau")
        .equals("translations.app.super_admin.theme.warm", "Warm")
        .equals("translations.app.super_admin.theme.saved", "Theme gespeichert.");

    app.get(route!(theme::edit)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals(
            "translations.app.super_admin.theme.hint",
            "Colors, font and corners of the whole installation. Applies to everyone.",
        )
        .equals("translations.app.super_admin.theme.blue", "Blue")
        .equals("translations.app.super_admin.theme.saved", "Theme saved.");

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .form([("appearance", "pink")])
        .await
        .assert_invalid_messages(&[("appearance", "The selected appearance is invalid.")]);

    app.put(route!(profile::appearance::update)?)
        .acting_as(&user)
        .form([("appearance", "pink")])
        .await
        .assert_invalid_messages(&[("appearance", "Das ausgewählte Feld Darstellung ist ungültig.")]);

    Ok(())
}
