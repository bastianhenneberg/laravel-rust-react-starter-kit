mod common;

use app::http::handlers::profile;
use app::models::{StoredLocale, User};
use app::testing::PageTexts;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;

#[laravel::test]
async fn only_signed_in_users_have_a_profile(app: Application) -> laravel::Result<()> {
    app.get(route!(profile::edit)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);

    let user = create!(User::factory() { name: "Anna", locale: StoredLocale::stored("en") }).await?;

    app.put(route!(profile::update)?)
        .form([("name", "Eindringling"), ("email", "x@example.com")])
        .await
        .assert_redirect_to(route!(sessions::create)?);

    app.put(route!(profile::locale::update)?)
        .form([("locale", "de")])
        .await
        .assert_redirect_to(route!(sessions::create)?);

    app.assert_database_has("users", json!({ "id": user.id, "name": "Anna", "locale": "en" }))
        .await;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("profile/Edit")
        .equals("profile.name", "Anna")
        .equals("profile.locale", "en")
        .missing("actions");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn name_and_email_change_but_the_email_stays_unique(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "altes-passwort" }).await?;
    create!(User::factory() { email: "vergeben@example.com" }).await?;

    // Without confirming who they are, the address stays.
    app.put(route!(profile::update)?)
        .acting_as(&user)
        .form([("name", "Anna"), ("email", "anna.new@example.com")])
        .await
        .assert_invalid_messages(&[("email", "Bestätige zuerst dein Passwort.")]);

    // Without email verification in effect, the address changes right away, after sudo.
    let browser = common::with_sudo(&app, &user, "altes-passwort").await;
    app.put(route!(profile::update)?)
        .with_cookies_from(&browser)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .form([("name", "Anna New"), ("email", "Anna.New@Example.com")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("profile/Edit")
        .flash("toast", json!({ "type": "success", "message": "Profile saved." }));

    app.assert_database_has(
        "users",
        json!({ "id": user.id, "name": "Anna New", "email": "anna.new@example.com", "pending_email": null }),
    )
    .await;

    // Keeping your own address needs no sudo and is no conflict, someone else's is.
    let user = User::find_or_fail(user.id).await?;
    app.put(route!(profile::update)?)
        .acting_as(&user)
        .form([("name", "Anna"), ("email", "anna.new@example.com")])
        .await
        .assert_valid(&["email"]);

    app.put(route!(profile::update)?)
        .with_cookies_from(&browser)
        .acting_as(&user)
        .form([("name", "Anna"), ("email", "vergeben@example.com")])
        .await
        .assert_invalid_messages(&[("email", "Diese Adresse gehört schon zu einem anderen Konto.")]);

    Ok(())
}

// The form sends only what its user changed: another name doesn't ask to go back to an address the administration has
// moved since the page was opened, and needs no sudo.
#[laravel::test]
async fn a_name_or_an_address_changes_alone(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { name: "Anna", email: "anna@example.com", password: "altes-passwort" }).await?;

    app.put(route!(profile::update)?)
        .acting_as(&user)
        .json(json!({ "name": "Anna Berg" }))
        .await
        .assert_redirect();
    app.assert_database_has(
        "users",
        json!({ "id": user.id, "name": "Anna Berg", "email": "anna@example.com", "pending_email": null }),
    )
    .await;

    let user = User::find_or_fail(user.id).await?;
    app.put(route!(profile::update)?)
        .with_cookies_from(&common::with_sudo(&app, &user, "altes-passwort").await)
        .acting_as(&user)
        .json(json!({ "email": "berg@example.com" }))
        .await
        .assert_redirect();
    app.assert_database_has(
        "users",
        json!({ "id": user.id, "name": "Anna Berg", "email": "berg@example.com" }),
    )
    .await;

    let user = User::find_or_fail(user.id).await?;
    app.put(route!(profile::update)?)
        .acting_as(&user)
        .json(json!({ "name": "", "email": "" }))
        .await
        .assert_invalid(&["name", "email"]);

    Ok(())
}

#[laravel::test]
async fn the_chosen_language_follows_the_user_after_signing_in(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "anna@example.com", password: "secret123" }).await?;

    app.put(route!(profile::locale::update)?)
        .acting_as(&user)
        .form([("locale", "fr")])
        .await
        .assert_invalid(&["locale"]);

    // Signed in for real, so the page after saving sees the new choice.
    let session = app
        .post(route!(sessions::store::<User>)?)
        .form([("email", "anna@example.com"), ("password", "secret123")])
        .await;

    app.put(route!(profile::locale::update)?)
        .with_cookies_from(&session)
        .from(&route!(profile::edit)?)
        .form([("locale", "en")])
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("locale", "en")
        .says("Language saved.", "Language saved.")
        .flash("toast", json!({ "type": "success", "message": "Language saved." }));

    app.assert_database_has("users", json!({ "id": user.id, "locale": "en" }))
        .await;

    // A different device: its browser asks for German, but the profile says English.
    let login = app
        .post(route!(sessions::store::<User>)?)
        .header("accept-language", "de")
        .form([("email", "anna@example.com"), ("password", "secret123")])
        .await;

    app.get(route!(profile::edit)?)
        .with_cookies_from(&login)
        .header("accept-language", "de")
        .await
        .assert_header("content-language", "en")
        .assert_inertia()
        .equals("locale", "en")
        .says("Profile", "Profile");

    app.put(route!(profile::update)?)
        .with_cookies_from(&login)
        .header("accept-language", "de")
        .form([("name", ""), ("email", "anna@example.com")])
        .await
        .assert_invalid_messages(&[("name", "The name field is required.")]);

    Ok(())
}

// A language tag is the same in any case, as RFC 5646 says; the column keeps its one spelling, so reading it back
// finds it among the offered ones.
#[laravel::test]
async fn a_language_is_kept_in_its_usual_spelling(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { name: "Anna" }).await?;

    app.put(route!(profile::locale::update)?)
        .acting_as(&user)
        .form([("locale", "EN")])
        .await
        .assert_valid(&["locale"]);

    app.assert_database_has("users", json!({ "id": user.id, "locale": "en" }))
        .await;
    app.get(route!(profile::edit)?)
        .acting_as(&User::find_or_fail(user.id).await?)
        .header("accept-language", "de")
        .await
        .assert_header("content-language", "en");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn without_a_choice_the_browser_decides(app: Application) -> laravel::Result<()> {
    let mut user = create!(User::factory() { locale: StoredLocale::stored("en") }).await?;

    app.put(route!(profile::locale::update)?)
        .acting_as(&user)
        .form([("locale", "")])
        .await
        .assert_valid(&["locale"]);

    app.assert_database_has("users", json!({ "id": user.id, "locale": null }))
        .await;
    user.refresh().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("locale", "en");

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("locale", "de");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn profile_messages_speak_german_and_english(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put(route!(profile::update)?)
        .acting_as(&user)
        .form([("name", ""), ("email", "kaputt")])
        .await
        .assert_invalid_messages(&[
            ("name", "Das Feld Name ist erforderlich."),
            (
                "email",
                "Das Feld E-Mail-Adresse muss eine gültige E-Mail-Adresse sein.",
            ),
        ]);

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .says("Profile saved.", "Profil gespeichert.")
        .says("Same as the browser", "Wie der Browser")
        .says("Profile", "Profil");

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .says("Profile saved.", "Profile saved.")
        .says("Language saved.", "Language saved.")
        .says("Same as the browser", "Same as the browser");

    Ok(())
}

#[laravel::test]
async fn a_rejected_change_confirms_nothing(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.put(route!(profile::update)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .form([("name", ""), ("email", user.email.as_str())])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("profile/Edit")
        .has("errors.name")
        .missing_flash("toast");

    Ok(())
}
