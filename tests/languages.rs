mod common;

use std::collections::BTreeMap;
use std::fs;
#[cfg(feature = "tenancy")]
use std::iter;
use std::path::{Path, PathBuf};

use app::SERVER_TEXTS;
use app::http::handlers::{home, profile, users};
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
use app::testing::PageTexts;
use app::testing::with_second_factor;
#[cfg(any(feature = "mcp", feature = "tenancy"))]
use laravel::lang;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::url;
use laravel_rust_authentication::sessions;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{McpHolder, Notice};
#[cfg(feature = "tenancy")]
use laravel_rust_multi_tenant::TenantOperator;
use laravel_rust_permissions::{HasPermissions, Permission};
use laravel_rust_support::Text;
use serde_json::Value;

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
        .says("Email address", "Email address");

    Ok(())
}

#[laravel::test]
async fn pages_speak_english_unless_the_browser_asks_for_german(app: Application) -> laravel::Result<()> {
    app.get(route!(sessions::create)?)
        .await
        .assert_inertia()
        .equals("locale", "en")
        .says("Email address", "Email address");

    app.get(route!(sessions::create)?)
        .header("accept-language", "de-DE,de;q=0.9")
        .await
        .assert_inertia()
        .equals("locale", "de")
        .says("Email address", "E-Mail-Adresse");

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
        .says("Email address", "E-Mail-Adresse");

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
        .says("This page doesn't exist.", "Diese Seite gibt es nicht.");

    app.get("/does-not-exist")
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .says("This page doesn't exist.", "This page doesn't exist.");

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

// Only opening a page leaves the language in the cookie: what is sent, such as signing out, neither writes nor forgets
// it.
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

// Unlinking an account at a provider and a new password, the first one too, end the person's tokens and agents, which
// the package's own texts don't say.
#[laravel::test]
async fn the_security_page_says_beforehand_what_unlinking_and_a_new_password_end(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::factory().create().await?;
    for (language, ends) in [
        ("de", "hast du Tokens oder verbundene Agenten, enden auch sie."),
        ("en", "ends any tokens and connected agents you have."),
    ] {
        let page = app
            .get("/profile/security")
            .acting_as(&ada)
            .header("accept-language", language)
            .header("x-inertia", "true")
            .await
            .assert_ok()
            .json();
        for name in [
            "authentication.identities.description",
            "authentication.password.description",
            "authentication.password.description_none",
        ] {
            let text = &page["props"]["translations"][name];
            assert!(
                text.as_str().is_some_and(|text| text.ends_with(ends)),
                "{language} {name}: {text}"
            );
        }
    }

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
        "Profile saved.",
        "User created. A link to choose a password went to the address.",
        "Theme saved.",
        "The page had expired. Please try again.",
        "Test email sent. Check your inbox.",
    ];

    let response = app.get(route!(sessions::create)?).header("accept-language", "de").await;
    let page = response.assert_inertia();
    page.equals("locale", "de").has_text("Notifications");
    for key in toasts {
        page.has_text(key);
    }

    let response = app.get(route!(sessions::create)?).header("accept-language", "en").await;
    let page = response.assert_inertia();
    page.equals("locale", "en");
    for key in toasts {
        page.says(key, key);
    }

    Ok(())
}

// What goes with an account depends on the build, so the server words it, for one's own account and someone else's.
#[laravel::test]
async fn deleting_an_account_names_what_this_build_takes_with_it(app: Application) -> laravel::Result<()> {
    let bob = User::factory().create().await?;
    for (locale, starts) in [
        ("de", ["Dein Konto", "Das Konto"]),
        ("en", ["Your account", "The account"]),
    ] {
        let manager = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        manager.give_permission(&MANAGE_USERS).await?;
        with_second_factor(&manager).await?;
        let own = app.get(route!(profile::edit)?).acting_as(&manager).await;
        let other = app.get(route!(users::edit, &bob)?).acting_as(&manager).await;

        for (page, hint, start) in [
            (&own, "delete_hint", starts[0]),
            (&other, "user.delete_hint", starts[1]),
        ] {
            page.assert_inertia().satisfies(hint, |text: String| {
                let lower = text.to_lowercase();
                text.starts_with(start)
                    && lower.contains("token") == cfg!(feature = "mcp")
                    && lower.contains("agent") == cfg!(feature = "oauth")
            });
        }
    }

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn every_notice_of_the_mcp_endpoint_speaks_german_and_english(app: Application) -> laravel::Result<()> {
    let holder = User::factory().create().await?;
    for &notice in Notice::ALL {
        for language in ["en", "de"] {
            let said = app
                .scope(async || {
                    lang::set_locale(language);
                    McpHolder::translate(&holder, notice)
                })
                .await;

            assert_eq!(said == notice.english(), language == "en", "{language}: {said}");
        }
    }

    Ok(())
}

// Every page brings all of `lang/`, so a guest reads it. What only the server says tells of hidden accounts, rights and
// settings: it stays on the server, as the packages' texts do.
#[laravel::test]
async fn a_guests_page_brings_none_of_the_texts_only_the_server_says(app: Application) -> laravel::Result<()> {
    for (language, email_address, hidden_account, package_text) in [
        (
            "de",
            "E-Mail-Adresse",
            "verborgenes Konto",
            "Änderungsprotokoll umgeschaltet",
        ),
        ("en", "Email address", "hidden account", "Audit log switched"),
    ] {
        let response = app
            .get(route!(sessions::create)?)
            .header("accept-language", language)
            .await;
        let page = response.assert_inertia();
        page.says("Email address", email_address);

        for (set, _) in SERVER_TEXTS {
            for key in ["de", "en"].iter().flat_map(|file| server_texts(file, set).into_keys()) {
                page.lacks_text(&key);
            }
        }
        for (key, text) in [("hidden account", hidden_account), ("Audit log switched", package_text)] {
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

/// The labels as the app and its packages declare them, whichever way each got there: those of the permissions and
/// their groups, and of what a token or an agent may be given.
fn labels() -> Vec<Text> {
    let declared = app::permissions::declared();
    let mut labels = Vec::new();
    for group in declared.groups() {
        labels.push(group.label());
        labels.extend(group.permissions().iter().map(Permission::label));
    }
    #[cfg(feature = "mcp")]
    labels.extend(app::mcp::abilities().map(|ability| ability.label()));

    labels
}

// The compiler holds a label to English, this test to its German, which has to be in `lang/`: the pages translate the
// labels themselves, and don't get what only the server says.
#[test]
fn every_label_has_its_german_where_the_pages_find_it() {
    let german = german_labels();
    let missing: Vec<_> = labels()
        .into_iter()
        .map(Text::english)
        .filter(|label| !german.contains_key(*label))
        .collect();

    assert!(missing.is_empty(), "lang/de.json lacks {missing:?}");
}

// A tenant's settings go to their page translated, so in English they come as the keys.
#[cfg(feature = "tenancy")]
#[laravel::test]
async fn every_label_of_a_tenants_setting_has_its_german(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    let settings = app
        .scope(async || {
            lang::set_locale("en");
            root.tenant_settings().await
        })
        .await?;
    assert_eq!(settings.len(), app::modules::ALL.len());

    let german = german_labels();
    let missing: Vec<_> = settings
        .iter()
        .flat_map(|setting| iter::once(&setting.label).chain(setting.choices.iter().map(|choice| &choice.label)))
        .filter(|label| !german.contains_key(*label))
        .collect();
    assert!(missing.is_empty(), "lang/de.json lacks {missing:?}");

    Ok(())
}

/// What `lang/de.json` holds, and the texts of the tests' module, whose labels no build that ships shows.
fn german_labels() -> BTreeMap<String, Value> {
    let mut german = texts_in("lang/de.json");
    german.append(&mut server_texts("de", "testing"));

    german
}

/// What `lang-server/<set>/<language>.json` holds, by the English text; nothing without the file, as where English says
/// no text otherwise than its key.
fn server_texts(language: &str, set: &str) -> BTreeMap<String, Value> {
    texts_in(&format!("lang-server/{set}/{language}.json"))
}

fn texts_in(path: &str) -> BTreeMap<String, Value> {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .map_or_else(|_| BTreeMap::new(), |texts| serde_json::from_str(&texts).unwrap())
}

fn lang_server() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("lang-server")
}

/// Every set in `lang-server/`, whether or not this build loads it.
fn sets() -> Vec<String> {
    fs::read_dir(lang_server())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn is_loaded(set: &str) -> bool {
    SERVER_TEXTS.iter().any(|(loaded, _)| *loaded == set)
}

/// Whether this build has the part a set belongs to: each is named after its feature, and `app` and `audit` are every
/// build's.
fn built_with(set: &str) -> bool {
    match set {
        "app" | "audit" => true,
        "mcp" => cfg!(feature = "mcp"),
        "monitor" => cfg!(feature = "monitor"),
        "notes" => cfg!(feature = "notes"),
        "oauth" => cfg!(feature = "oauth"),
        "passkeys" => cfg!(feature = "passkeys"),
        "testing" => cfg!(feature = "testing"),
        other => panic!("lang-server/{other} is a set of no feature this test knows"),
    }
}

#[test]
fn a_build_loads_the_server_texts_of_each_feature_it_has() {
    let sets = sets();
    assert!(sets.len() > 1, "{sets:?}");
    for set in sets {
        assert_eq!(is_loaded(&set), built_with(&set), "lang-server/{set}");
    }
}

// The server of a build without a feature has none of the texts only that feature says, and of one with it all of them.
// English needs no text of its own.
#[laravel::test]
async fn a_build_has_the_server_texts_of_its_features_only(app: Application) -> laravel::Result<()> {
    for set in sets() {
        for (key, text) in server_texts("de", &set) {
            // One that German says as English does shows nothing, and a plural message is chosen by a number.
            if text == key || !text.is_string() {
                continue;
            }
            let shown = app::testing::text(&app, "de", &key).await;

            assert_eq!(text == shown, is_loaded(&set), "{key} of lang-server/{set}");
        }
    }

    Ok(())
}
