use laravel_rust_authentication::sessions;
use std::time::{Duration, Instant};

use app::http::handlers::profile;
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
use serde_json::json;

// A link from elsewhere chooses the language of its own page only: it can't change a visitor's language for good.
#[laravel::test(app = app::testing::in_german)]
async fn the_query_chooses_the_language_of_its_page_and_the_cookie_is_read(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;

    app.get(format!("{login}?lang=en"))
        .await
        .assert_ok()
        .assert_header("content-language", "en")
        .assert_cookie_missing("locale")
        .assert_inertia()
        .equals("locale", "en");
    app.get(&login).await.assert_header("content-language", "de");

    app.get(&login)
        .header("cookie", "locale=en")
        .await
        .assert_header("content-language", "en")
        .assert_cookie_missing("locale")
        .assert_inertia()
        .equals("locale", "en");

    Ok(())
}

#[laravel::test]
async fn a_failed_page_does_not_change_the_remembered_language(app: Application) -> laravel::Result<()> {
    app.get("/does-not-exist?lang=en")
        .await
        .assert_status(404)
        .assert_header("content-language", "en")
        .assert_cookie_missing("locale");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn hostile_locales_fall_back_to_the_installations_language(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;

    for query in [
        "lang=../../../../etc/passwd",
        "lang=..%2F..%2Fetc%2Fpasswd",
        "lang=en%0d%0aX-Evil:%201",
        "lang=%00en",
        "lang=en/../../de",
        "lang=validation",
        "lang=fr",
        "lang=zz-ZZ",
    ] {
        app.get(format!("{login}?{query}"))
            .await
            .assert_ok()
            .assert_header("content-language", "de")
            .assert_header_missing("x-evil")
            .assert_cookie_missing("locale");
    }

    for cookie in ["locale=../../etc/passwd", "locale=en%0d%0aX-Evil: 1"] {
        app.get(&login)
            .header("cookie", cookie)
            .await
            .assert_ok()
            .assert_header("content-language", "de")
            .assert_header_missing("x-evil");
    }

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn an_endless_accept_language_is_cut_off_quickly(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;
    let header = format!("{}en", "xx-YY;q=0.9,".repeat(4_000));

    let started = Instant::now();
    app.get(&login)
        .header("accept-language", &header)
        .await
        .assert_ok()
        .assert_header("content-language", "de");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());

    app.get(&login)
        .header("accept-language", "en;q=NaN, en;q=inf, *;q=1, de;q=0")
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn caches_are_told_what_the_language_depends_on(app: Application) -> laravel::Result<()> {
    let response = app.get(route!(sessions::create)?).await;
    let vary: Vec<&str> = response
        .headers()
        .get_all("vary")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();

    assert!(vary.contains(&"Accept-Language"), "{vary:?}");
    assert!(vary.contains(&"Cookie"), "{vary:?}");

    Ok(())
}

/// The languages are the folders under `lang/`, here `de` and `en`, with English as the default.
fn languages_from_the_folders() -> Application {
    app::testing::configure()
        .with_envs([("APP_LOCALE", "en"), ("APP_LOCALES", "")])
        .create()
}

fn only_an_english_folder() -> Application {
    app::testing::configure()
        .with_envs([
            ("APP_LOCALE", "en"),
            ("APP_LOCALES", ""),
            ("LANG_PATH", "tests/fixtures/only-english"),
        ])
        .create()
}

fn a_french_folder_added() -> Application {
    app::testing::configure()
        .with_envs([
            ("APP_LOCALE", "en"),
            ("APP_LOCALES", ""),
            ("LANG_PATH", "tests/fixtures/with-french"),
        ])
        .create()
}

/// Both folders exist, but the settings offer only English.
fn only_english_in_the_settings() -> Application {
    app::testing::configure()
        .with_envs([("APP_LOCALE", "en"), ("APP_LOCALES", "en")])
        .create()
}

/// Whether the response tells caches that it depends on the browser's language or the cookie.
fn varies_by_language(response: &TestResponse) -> bool {
    response
        .headers()
        .get_all("vary")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|vary| vary.split(','))
        .any(|header| {
            header.trim().eq_ignore_ascii_case("accept-language") || header.trim().eq_ignore_ascii_case("cookie")
        })
}

#[laravel::test(app = languages_from_the_folders)]
async fn the_browser_chooses_among_the_folders_and_english_is_the_default(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;

    for (accept_language, expected) in [
        (Some("de-DE,de;q=0.9"), "de"),
        (Some("fr-FR,fr;q=0.9"), "en"),
        (None, "en"),
    ] {
        let mut request = app.get(&login);
        if let Some(header) = accept_language {
            request = request.header("accept-language", header);
        }

        let response = request.await;
        assert!(varies_by_language(&response));
        response
            .assert_ok()
            .assert_header("content-language", expected)
            .assert_inertia()
            .equals("locale", expected)
            .equals("locales", json!(["de", "en"]))
            .equals("localeSwitcher", true);
    }

    Ok(())
}

#[laravel::test(app = only_an_english_folder)]
async fn a_single_folder_means_no_detection_and_no_switcher(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;

    let response = app
        .get(format!("{login}?lang=de"))
        .header("accept-language", "de-DE,de;q=0.9")
        .header("cookie", "locale=de")
        .await;
    assert!(!varies_by_language(&response));
    response
        .assert_ok()
        .assert_header("content-language", "en")
        .assert_cookie_missing("locale")
        .assert_inertia()
        .equals("locale", "en")
        .equals("locales", json!(["en"]))
        .equals("localeSwitcher", false);

    app.get(format!("{login}?lang=en"))
        .await
        .assert_ok()
        .assert_cookie_missing("locale");

    Ok(())
}

#[laravel::test(app = only_english_in_the_settings)]
async fn the_settings_can_narrow_the_folders_down(app: Application) -> laravel::Result<()> {
    let response = app
        .get(route!(sessions::create)?)
        .header("accept-language", "de-DE,de;q=0.9")
        .await;
    assert!(!varies_by_language(&response));
    response
        .assert_ok()
        .assert_header("content-language", "en")
        .assert_inertia()
        .equals("locales", json!(["en"]))
        .equals("localeSwitcher", false);

    Ok(())
}

// A page change sends the translations only when the browser hasn't got them for its language yet, in the language
// the user chose in their profile too.
#[laravel::test(app = app::testing::in_german)]
async fn the_translations_come_once_for_each_language(app: Application) -> laravel::Result<()> {
    let anna = create!(User::factory() { locale: StoredLocale::stored("en") }).await?;
    let profile = route!(profile::edit)?;
    let version = app
        .get(&profile)
        .acting_as(&anna)
        .await
        .assert_inertia()
        .page()
        .version
        .clone();
    let visit = |already: &str| {
        app.get(&profile)
            .acting_as(&anna)
            .header("x-inertia", "true")
            .header("x-inertia-version", &version)
            .header("x-inertia-except-once-props", already)
    };

    let first = visit("").await.assert_ok().json();
    assert_eq!(first["props"]["locale"], "en");
    assert!(first["props"]["translations"].is_object(), "{first}");
    let key = first["onceProps"]
        .as_object()
        .and_then(|once| once.iter().find(|(_, prop)| prop["prop"] == "translations"))
        .map_or_default(|(key, _)| key.clone());
    assert!(key.starts_with("translations.en."), "{first}");

    let next = visit(&key).await.assert_ok().json();
    assert!(next["props"].get("translations").is_none(), "{next}");

    Ok(())
}

#[laravel::test(app = only_an_english_folder)]
async fn a_saved_language_that_is_no_longer_offered_counts_for_nothing(app: Application) -> laravel::Result<()> {
    let anna = create!(User::factory() { locale: StoredLocale::stored("de") }).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&anna)
        .await
        .assert_ok()
        .assert_header("content-language", "en")
        .assert_inertia()
        .equals("localeSwitcher", false);

    app.put(route!(profile::locale::update)?)
        .acting_as(&anna)
        .form([("locale", "de")])
        .await
        .assert_invalid(&["locale"]);
    app.assert_database_has("users", json!({ "id": anna.id, "locale": "de" }))
        .await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = only_an_english_folder)]
async fn a_token_offers_no_language_that_is_no_longer_offered(app: Application) -> laravel::Result<()> {
    let anna = create!(User::factory() { locale: StoredLocale::stored("de") }).await?;
    anna.give_permission(&USE_MCP).await?;

    let token = mcp_token(&anna, &[Area::Profile], false).await?;
    let tools = mcp(&app, &token, "tools/list", json!({})).await.json();
    let schema = tools["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "profile_locale_update"))
        .map(|tool| tool["inputSchema"]["properties"]["locale"]["enum"].clone());
    assert_eq!(schema, Some(json!(["en", null])));

    let refused = mcp_call(&app, &token, "profile_locale_update", json!({ "locale": "de" })).await;
    assert_eq!(refused["isError"], true);

    Ok(())
}

#[laravel::test(app = a_french_folder_added)]
async fn an_added_folder_is_a_language_to_choose(app: Application) -> laravel::Result<()> {
    let anna = User::factory().create().await?;

    app.get(route!(sessions::create)?)
        .header("accept-language", "fr-FR,fr;q=0.9")
        .await
        .assert_header("content-language", "fr")
        .assert_inertia()
        .equals("locales", json!(["de", "en", "fr"]))
        .equals("localeSwitcher", true);

    app.put(route!(profile::locale::update)?)
        .acting_as(&anna)
        .form([("locale", "fr")])
        .await
        .assert_valid(&["locale"]);
    app.assert_database_has("users", json!({ "id": anna.id, "locale": "fr" }))
        .await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = a_french_folder_added)]
async fn a_token_offers_an_added_folder(app: Application) -> laravel::Result<()> {
    let anna = User::factory().create().await?;
    anna.give_permission(&USE_MCP).await?;

    let token = mcp_token(&anna, &[Area::Profile], false).await?;
    let tools = mcp(&app, &token, "tools/list", json!({})).await.json();
    let schema = tools["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "profile_locale_update"))
        .map(|tool| tool["inputSchema"]["properties"]["locale"]["enum"].clone());
    assert_eq!(schema, Some(json!(["de", "en", "fr", null])));

    Ok(())
}

async fn start_error<const N: usize>(envs: [(&str, &str); N]) -> String {
    match app::testing::configure().with_envs(envs).create().boot().await {
        Ok(()) => panic!("the application should refuse to start"),
        Err(error) => error.to_string(),
    }
}

#[laravel::test]
async fn a_listed_language_without_its_folder_stops_the_start() {
    let error = start_error([("APP_LOCALE", "en"), ("APP_LOCALES", "en,fr")]).await;

    assert!(
        error.contains("APP_LOCALES lists `fr`, but `lang/fr` has no translations"),
        "{error}"
    );
}

#[laravel::test]
async fn a_list_without_the_default_language_stops_the_start() {
    let error = start_error([("APP_LOCALE", "de"), ("APP_LOCALES", "en")]).await;

    assert!(
        error.contains("APP_LOCALE=de is missing from APP_LOCALES=en"),
        "{error}"
    );
}

fn a_default_without_its_folder() -> Application {
    app::testing::configure()
        .with_envs([
            ("APP_LOCALE", "de"),
            ("APP_LOCALES", ""),
            ("LANG_PATH", "tests/fixtures/only-english"),
        ])
        .create()
}

/// Without a list nothing is refused: the default stays offered even without a folder, as the README says.
#[laravel::test(app = a_default_without_its_folder)]
async fn without_a_list_the_default_needs_no_folder(app: Application) -> laravel::Result<()> {
    app.get(route!(sessions::create)?)
        .await
        .assert_ok()
        .assert_header("content-language", "de")
        .assert_inertia()
        .equals("locales", json!(["de", "en"]))
        .equals("localeSwitcher", true);

    Ok(())
}

// A JSON client that has to wait reads why in its language, as a browser does on the form.
#[laravel::test]
async fn a_client_that_has_to_wait_reads_why_in_its_language(app: Application) -> laravel::Result<()> {
    // The throttle gives tries back as time passes, which a slow run would otherwise reach.
    app.freeze_time();
    create!(User::factory() { email: "anna@example.com" }).await?;
    let guess = |language: &'static str| {
        app.post(route!(sessions::store::<User>).unwrap_or_default())
            .header("accept-language", language)
            .json(json!({ "email": "anna@example.com", "password": "falsch" }))
    };
    for _ in 0..5 {
        guess("de").await.assert_unprocessable();
    }

    let german = guess("de").await;
    let english = guess("en").await;

    german.assert_status(429);
    assert!(
        german.json()["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("Zu viele Anmeldeversuche. Versuche es in ")),
        "{}",
        german.text()
    );
    english.assert_status(429);
    assert!(
        english.json()["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("Too many login attempts. Please try again in ")),
        "{}",
        english.text()
    );

    Ok(())
}
