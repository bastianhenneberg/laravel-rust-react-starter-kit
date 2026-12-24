mod common;

use std::fs;
use std::path::{Path, PathBuf};

use app::TEXT_SETS;
use app::http::handlers::{home, profile, users};
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
use app::testing::PageTexts;
use app::testing::with_second_factor;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::url;
use laravel_rust_authentication::sessions;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::Notice;
use laravel_rust_permissions::HasPermissions;
use serde_json::{Map, Value};

/// An installation that names no language, as a fresh one from `.env.example` without the line.
fn without_a_language() -> Application {
    app::testing::configure().with_envs([("APP_LOCALE", "")]).create()
}

#[laravel::test(app = without_a_language)]
async fn an_installation_without_a_language_speaks_english(app: Application) -> laravel::Result<()> {
    app.get(route!(sessions::create)?)
        .await
        .assert_inertia()
        .equals("locale", "en")
        .says("auth.login.email", "Email address");

    Ok(())
}

#[laravel::test]
async fn pages_speak_english_unless_the_browser_asks_for_german(app: Application) -> laravel::Result<()> {
    app.get(route!(sessions::create)?)
        .await
        .assert_inertia()
        .equals("locale", "en")
        .says("auth.login.email", "Email address");

    app.get(route!(sessions::create)?)
        .header("accept-language", "de-DE,de;q=0.9")
        .await
        .assert_inertia()
        .equals("locale", "de")
        .says("auth.login.email", "E-Mail-Adresse");

    app.get(route!(sessions::create)?)
        .header("accept-language", "fr")
        .await
        .assert_inertia()
        .equals("locale", "en");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_german_installation_speaks_german_unless_the_browser_asks_for_english(
    app: Application,
) -> laravel::Result<()> {
    app.get(route!(sessions::create)?)
        .await
        .assert_inertia()
        .equals("locale", "de")
        .says("auth.login.email", "E-Mail-Adresse");

    app.get(route!(sessions::create)?)
        .header("accept-language", "en-GB,en;q=0.9")
        .await
        .assert_inertia()
        .equals("locale", "en");

    app.get(route!(sessions::create)?)
        .header("accept-language", "fr")
        .await
        .assert_inertia()
        .equals("locale", "de");

    Ok(())
}

#[laravel::test]
async fn the_menu_and_validation_messages_follow_the_language(app: Application) -> laravel::Result<()> {
    let user = app::testing::fixture_user().await?;
    let fixture = app::testing::module_bar(&app, &user)
        .await?
        .iter()
        .position(|module| **module == app::modules::fixture::MODULE)
        .unwrap_or_default();

    app.get(route!(app::modules::fixture::index)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("navigation.0.title", "Test module")
        .equals("administration", json!(null))
        .equals(&format!("module_links.{fixture}.title"), "Test module");

    app.post(route!(sessions::store::<User>)?)
        .header("accept-language", "en")
        .form([("email", ""), ("password", "secret")])
        .await
        .assert_invalid_messages(&[("email", "The email address field is required.")]);

    app.post(route!(sessions::store::<User>)?)
        .header("accept-language", "de")
        .form([("email", "ada@example.com"), ("password", "wrong")])
        .await
        .assert_invalid_messages(&[("email", "Diese Zugangsdaten passen zu keinem Konto.")]);

    Ok(())
}

#[laravel::test]
async fn error_pages_bring_their_text_in_the_visitors_language(app: Application) -> laravel::Result<()> {
    app.get("/does-not-exist")
        .header("accept-language", "de")
        .await
        .assert_status(404)
        .assert_inertia()
        .component("Error")
        .equals("error.status", 404)
        .says("app.errors.404", "Diese Seite gibt es nicht.");

    app.get("/does-not-exist")
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .says("app.errors.404", "This page doesn't exist.");

    Ok(())
}

// A form sent to an address that doesn't exist finds no route, so neither the CSRF check nor Inertia runs:
// `resources/views/errors/404.html` answers in the visitor's language, and a 404 rather than an expired page.
#[laravel::test]
async fn a_form_posted_to_an_unknown_address_finds_no_page_in_the_visitors_language(
    app: Application,
) -> laravel::Result<()> {
    for (language, text) in [
        ("de", "Diese Seite gibt es nicht."),
        ("en", "This page doesn&#039;t exist."),
    ] {
        let response = app
            .post("/does-not-exist")
            .header("sec-fetch-site", "cross-site")
            .header("accept-language", language)
            .form([("name", "Anna")])
            .await;
        response
            .assert_status(404)
            .assert_see(&format!("<html lang=\"{language}\""))
            .assert_see(text);
        assert_eq!(response.header("x-csrf-error"), None);
    }

    Ok(())
}

// Anna chose her language in her profile, and her browser asks for the other. A form she sends to an address that
// doesn't exist runs without her session, yet finds no page in her language: her pages left it in the browser's cookie.
// Going back to the browser's language takes it out again.
#[laravel::test]
async fn a_form_sent_to_an_unknown_address_finds_no_page_in_the_language_one_chose(
    app: Application,
) -> laravel::Result<()> {
    for (chosen, browser, text) in [
        ("de", "en", "Diese Seite gibt es nicht."),
        ("en", "de", "This page doesn&#039;t exist."),
    ] {
        let mut anna = create!(User::factory() { locale: StoredLocale::stored(chosen) }).await?;
        let page = app
            .get(route!(home::show)?)
            .acting_as(&anna)
            .header("accept-language", browser)
            .await;
        page.assert_ok().assert_cookie("locale", chosen);

        app.post("/does-not-exist/7")
            .with_cookies_from(&page)
            .header("accept-language", browser)
            .header("sec-fetch-site", "same-origin")
            .form([("_method", "DELETE")])
            .await
            .assert_status(404)
            .assert_see(&format!("<html lang=\"{chosen}\""))
            .assert_see(text);

        update!(anna { locale: None }).await?;
        app.get(route!(home::show)?)
            .with_cookies_from(&page)
            .acting_as(&anna)
            .header("accept-language", browser)
            .await
            .assert_cookie_expired("locale");
    }

    Ok(())
}

// Only opening a page leaves the language in the cookie: what is sent, such as signing out, neither writes nor forgets it.
#[laravel::test]
async fn only_opening_a_page_touches_the_language_cookie(app: Application) -> laravel::Result<()> {
    for chosen in [Some(StoredLocale::stored("de")), None] {
        let anna = create!(User::factory() { locale: chosen }).await?;

        app.put(route!(profile::appearance::update)?)
            .acting_as(&anna)
            .header("cookie", "locale=en")
            .form([("appearance", "dark")])
            .await
            .assert_redirect()
            .assert_cookie_missing("locale");
    }

    Ok(())
}

/// `tests/fixtures/with-french/lang` in place of the app's own, whose `de.json` words two packages' texts anew.
fn with_wording_of_its_own() -> Application {
    app::testing::configure()
        .with_envs([("APP_LOCALE", "de"), ("APP_LOCALES", "")])
        .with_config(|config, _| config.app.base_path = "tests/fixtures/with-french".into())
        .create()
}

// The app's wording of a package's text wins on the page, which gets it under the package's key, and in what the
// server says, which is looked up by the English text.
#[laravel::test(app = with_wording_of_its_own)]
async fn the_apps_wording_of_a_packages_text_wins(app: Application) -> laravel::Result<()> {
    let page = app
        .get(route!(sessions::create)?)
        .header("accept-language", "de")
        .header("x-inertia", "true")
        .await
        .assert_ok()
        .json();
    assert_eq!(
        page["props"]["translations"]["authentication.login.title"],
        "Willkommen zurück"
    );

    app.post(route!(sessions::store::<User>)?)
        .header("accept-language", "de")
        .json(json!({ "email": "nobody@example.com", "password": "falsch" }))
        .await
        .assert_invalid_messages(&[("email", "Das passt nicht zusammen.")]);

    Ok(())
}

// From a page, the answer would be HTML in a modal; it goes back to the page it came from instead, and only within
// this application: a referer from elsewhere leads to the start page.
#[laravel::test]
async fn a_page_that_sends_to_an_unknown_address_goes_back(app: Application) -> laravel::Result<()> {
    let page = route!(sessions::create)?;
    for (referer, goes_to) in [
        (page.clone(), page),
        ("https://elsewhere.example/".to_owned(), format!("{}/", url::to("/"))),
    ] {
        app.delete("/does-not-exist/7")
            .header("X-Inertia", "true")
            .header("referer", &referer)
            .await
            .assert_status(303)
            .assert_redirect_to(&goes_to);
    }

    Ok(())
}

// Only an address without a route: a route that finds nothing keeps Inertia's Error page, and a JSON client its 404.
#[laravel::test]
async fn a_route_that_finds_nothing_keeps_its_own_answer(app: Application) -> laravel::Result<()> {
    let manager = User::factory().create().await?;
    manager.give_permission(&MANAGE_USERS).await?;
    with_second_factor(&manager).await?;
    let gone = User::factory().create().await?;
    let avatar = route!(users::avatar::destroy, &gone)?;
    gone.delete().await?;

    app.delete(&avatar)
        .acting_as(&manager)
        .header("X-Inertia", "true")
        .header("sec-fetch-site", "same-origin")
        .await
        .assert_status(404)
        .assert_header("x-inertia", "true")
        .assert_inertia()
        .component("Error");

    app.post("/does-not-exist")
        .json(json!({ "name": "Anna" }))
        .await
        .assert_status(404)
        .assert_json(json!({ "message": "Not Found" }));

    Ok(())
}

#[laravel::test]
async fn the_page_gets_the_toasts_in_german_and_english(app: Application) -> laravel::Result<()> {
    // Whether every key the code names has both texts, `resources/js/tests/translations.test.ts` checks; here one
    // toast from each part of the app shows that the page gets its texts.
    let toasts = [
        "app.profile.saved",
        "app.users.created",
        "app.super_admin.theme.saved",
        "app.page_expired",
        "auth.settings.saved",
        "auth.test_mail.sent",
    ];

    for language in ["de", "en"] {
        let response = app
            .get(route!(sessions::create)?)
            .header("accept-language", language)
            .await;
        let page = response.assert_inertia();
        page.equals("locale", language).has_text("app.notifications");

        for key in toasts {
            page.has_text(key);
        }
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn every_notice_of_the_mcp_endpoint_speaks_german_and_english(app: Application) -> laravel::Result<()> {
    for notice in Notice::ALL {
        let english = app::testing::text(&app, "en", notice.key()).await;
        let german = app::testing::text(&app, "de", notice.key()).await;

        assert_ne!(english, notice.key(), "missing in en");
        assert_ne!(german, english, "{} is missing in de", notice.key());
    }

    Ok(())
}

// Every page brings all of `lang/`, so a guest reads it. What only the server says tells of hidden accounts, rights and
// settings: it stays on the server, as the packages' texts do.
#[laravel::test]
async fn a_guests_page_brings_none_of_the_texts_only_the_server_says(app: Application) -> laravel::Result<()> {
    for (language, hidden_account, package_text) in [
        ("de", "verborgenes Konto", "Änderungsprotokoll umgeschaltet"),
        ("en", "hidden account", "Audit log switched"),
    ] {
        let response = app
            .get(route!(sessions::create)?)
            .header("accept-language", language)
            .await;
        let page = response.assert_inertia();
        page.has_text("auth.login.email");

        for set in std::iter::once("app").chain(TEXT_SETS.iter().copied()) {
            for (key, _) in server_texts(language, set) {
                page.lacks_text(&key);
                assert_ne!(
                    app::testing::text(&app, language, &key).await,
                    key,
                    "the server has {key}"
                );
            }
        }
        for (key, text) in [
            ("audit.hidden_account", hidden_account),
            ("Audit log switched", package_text),
        ] {
            assert_eq!(app::testing::text(&app, language, key).await, text);
            response.assert_dont_see(text);
        }
    }

    Ok(())
}

// A JSON client reads the answers of the authentication package in its language too, not only the validation messages.
#[laravel::test]
async fn refusals_for_json_clients_come_in_the_users_language(app: Application) -> laravel::Result<()> {
    for (locale, confirm_first, set_up_first) in [
        (
            "de",
            "Bestätige zuerst dein Passwort.",
            "Richte zuerst die Zwei-Faktor-Anmeldung ein.",
        ),
        ("en", "Confirm your password first.", "Set up two-factor sign-in first."),
    ] {
        let owner = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        let without_sudo = app
            .put("/profile/password")
            .acting_as(&owner)
            .json(json!({ "password": "a new long password", "password_confirmation": "a new long password" }))
            .await;
        without_sudo.assert_status(423);
        assert_eq!(without_sudo.json()["message"], confirm_first, "{locale}");

        let manager = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        manager.give_permission(&MANAGE_USERS).await?;
        let without_second_factor = app.get(route!(users::index)?).acting_as(&manager).json(json!({})).await;
        without_second_factor.assert_status(403);
        assert_eq!(without_second_factor.json()["message"], set_up_first, "{locale}");
    }

    // An account that never chose hears the installation's language, whatever its browser asks for.
    let silent = create!(User::factory() { locale: None::<StoredLocale> }).await?;
    silent.give_permission(&MANAGE_USERS).await?;
    let refused = app
        .get(route!(users::index)?)
        .acting_as(&silent)
        .header("accept-language", "de")
        .json(json!({}))
        .await;
    refused.assert_status(403);
    assert_eq!(refused.json()["message"], "Set up two-factor sign-in first.");

    Ok(())
}

// Too many new recovery codes in a minute: the owner reads why in their language, on the page as a JSON client does,
// with the message for a request, not for signing in, and "1 second" in the singular.
#[laravel::test]
async fn too_many_new_recovery_codes_are_refused_in_the_users_language(app: Application) -> laravel::Result<()> {
    for (locale, wait, one_second) in [
        (
            "de",
            "Zu viele Anfragen. Versuche es in ",
            "Zu viele Anfragen. Versuche es in 1 Sekunde noch einmal.",
        ),
        (
            "en",
            "Too many requests. Please try again in ",
            "Too many requests. Please try again in 1 second.",
        ),
    ] {
        let owner = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        app::testing::with_second_factor(&owner).await?;
        let sudo = common::with_sudo(&app, &owner, "password").await;
        // The budget refills as time goes by: a slow run would get a set back before the last one.
        app.freeze_second();
        let renew = || {
            app.post("/profile/two-factor/recovery-codes")
                .with_cookies_from(&sudo)
                .acting_as(&owner)
                .json(json!({}))
        };
        for _ in 0..6 {
            renew().await.assert_ok();
        }

        let held = renew().await;

        held.assert_status(429);
        let message = held.json()["message"].as_str().unwrap_or_default().to_owned();
        assert!(
            message.starts_with(wait) && !message.contains(" 1 "),
            "{locale}: {message}"
        );
        app.post("/profile/two-factor/recovery-codes")
            .with_cookies_from(&sudo)
            .acting_as(&owner)
            .form(json!({}))
            .await
            .assert_invalid_messages(&[("code", wait)]);

        let seconds: i64 = held
            .header("retry-after")
            .unwrap_or_default()
            .parse()
            .unwrap_or_default();
        app.travel((seconds - 1).seconds());
        let last_second = renew().await;
        last_second.assert_status(429);
        assert_eq!(last_second.json()["message"], one_second, "{locale}");
    }

    Ok(())
}

fn lang() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("lang")
}

fn read(path: &Path) -> Map<String, Value> {
    match serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap() {
        Value::Object(texts) => texts,
        _ => panic!("{} is no group of texts", path.display()),
    }
}

/// The texts of a set as `(key, text)`; a plural message, whose forms the translator chooses by a count, as
/// `(key, None)`.
type Texts = Vec<(String, Option<String>)>;

/// What `lang-server/<set>/<language>.json` holds under whole keys, or nothing for a set the server says nothing of.
fn server_texts(language: &str, set: &str) -> Texts {
    let path = lang()
        .with_file_name("lang-server")
        .join(set)
        .join(format!("{language}.json"));
    let mut texts = Vec::new();
    if path.is_file() {
        for (key, value) in read(&path) {
            flatten(&key, &value, &mut texts);
        }
    }

    texts
}

/// Every text set under `lang/<language>/`, with each text it brings, those only the server says included.
fn text_sets(language: &str) -> Vec<(String, Texts)> {
    let mut sets = Vec::new();
    for entry in fs::read_dir(lang().join(language)).unwrap() {
        let folder = entry.unwrap().path();
        if !folder.is_dir() {
            continue;
        }
        let mut texts = Vec::new();
        for file in fs::read_dir(&folder).unwrap() {
            let file = file.unwrap().path();
            let group = file.file_stem().unwrap().to_string_lossy().into_owned();
            flatten(&group, &Value::Object(read(&file)), &mut texts);
        }
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        texts.extend(server_texts(language, &name));
        sets.push((name, texts));
    }

    sets
}

fn flatten(prefix: &str, value: &Value, texts: &mut Texts) {
    match value {
        Value::Object(forms) if forms.keys().all(|form| PLURAL_FORMS.contains(&form.as_str())) => {
            texts.push((prefix.to_owned(), None));
        }
        Value::Object(entries) => {
            for (key, value) in entries {
                flatten(&format!("{prefix}.{key}"), value, texts);
            }
        }
        Value::String(text) => texts.push((prefix.to_owned(), Some(text.clone()))),
        _ => {}
    }
}

const PLURAL_FORMS: &[&str] = &["zero", "one", "two", "few", "many", "other"];

/// Whether this build has the part a text set belongs to: each set is named after its feature.
fn built_with(set: &str) -> bool {
    match set {
        "mcp" => cfg!(feature = "mcp"),
        "monitor" => cfg!(feature = "monitor"),
        "notes" => cfg!(feature = "notes"),
        "oauth" => cfg!(feature = "oauth"),
        "passkeys" => cfg!(feature = "passkeys"),
        "tenancy" => cfg!(feature = "tenancy"),
        "testing" => cfg!(feature = "testing"),
        other => panic!("lang/en/{other} is a text set of no feature this test knows"),
    }
}

#[test]
fn a_build_loads_the_text_set_of_each_feature_it_has() {
    for (set, _) in text_sets("en") {
        assert_eq!(
            TEXT_SETS.contains(&set.as_str()),
            built_with(&set),
            "the text set {set}"
        );
    }
}

// A build without a feature has none of its texts, and one with it has them all, in either language.
#[laravel::test]
async fn a_build_has_the_texts_of_its_features_only(app: Application) -> laravel::Result<()> {
    for language in ["de", "en"] {
        let sets = text_sets(language);
        assert!(
            sets.iter().any(|(set, _)| set == "passkeys"),
            "{language} has no text set"
        );
        // A set later in `TEXT_SETS` that this build loads words a key of an earlier one anew, as `passkeys` does a
        // tool of `mcp`.
        let worded_anew = |set: &str, key: &str| {
            let later = TEXT_SETS.iter().skip_while(|loaded| **loaded != set).skip(1);
            later
                .filter_map(|later| sets.iter().find(|(name, _)| name == later))
                .any(|(_, texts)| texts.iter().any(|(other, _)| other == key))
        };
        for (set, texts) in &sets {
            let loaded = TEXT_SETS.contains(&set.as_str());
            for (key, text) in texts {
                if loaded && worded_anew(set, key) {
                    continue;
                }
                let shown = app::testing::text(&app, language, key).await;
                let found = text.as_ref().map_or(shown != *key, |text| shown == *text);

                assert_eq!(found, loaded, "{key} of the text set {set} in {language}");
            }
        }
    }

    Ok(())
}
