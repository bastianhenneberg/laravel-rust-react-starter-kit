//! How the application mounts the sign-in package: its own routes stay behind the package's checks, and the package's
//! pages with secrets stay out of every cache, and the code from a sign-in link's mail answers in the application's
//! language, as the mail speaks the request's where the account never chose one.

use app::features::MailStatus;
use app::http::handlers::profile;
use app::models::{StoredLocale, User};
use laravel::auth::Auth;
use laravel::mail;
use laravel::model::create;
use laravel::routing::Router;
use laravel::testing::prelude::*;
use laravel_rust_authentication::{MagicLink, MagicLinkMail, Methods, sessions};

/// Signs Ada in with the framework's `Auth::login`, past the package, as other code of the application could.
async fn around(auth: Auth<User>) -> laravel::Result<StatusCode> {
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    auth.login(&ada).await?;

    Ok(StatusCode::NO_CONTENT)
}

fn with_a_way_around() -> Application {
    app::testing::with_web_routes(|route: &mut Router| {
        route.get("/around-the-sign-in", around);
    })
}

// A session signed in past the package has no second factor behind it: the package's check in the `web` group ends
// it on the application's own pages too...
#[laravel::test(app = with_a_way_around)]
async fn an_app_route_is_guarded_by_the_marker(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    create!(User::factory() { email: "ada@example.com", password: "ein-langes-passwort" }).await?;

    let around = app.get("/around-the-sign-in").await;
    around.assert_no_content();
    app.get(route!(profile::edit)?)
        .with_cookies_from(&around)
        .await
        .assert_redirect_to(route!(sessions::create)?)
        .assert_guest();

    // ...while the package's own sign-in passes.
    let signed_in = app
        .post(route!(sessions::store::<User>)?)
        .json(json!({ "email": "ada@example.com", "password": "ein-langes-passwort" }))
        .await;
    signed_in.assert_no_content();
    app.get(route!(profile::edit)?)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();

    Ok(())
}

// ASVS 8.2.1: the package's pages that show a secret once (the setup's secret, recovery codes, a link's token in the
// fragment) carry the application's `no-store`, for guests and for the signed in alike...
#[laravel::test]
async fn pages_with_secrets_are_no_store(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "ada@example.com", password: "ein-langes-passwort" }).await?;
    let signed_in = app
        .post(route!(sessions::store::<User>)?)
        .json(json!({ "email": "ada@example.com", "password": "ein-langes-passwort" }))
        .await;
    signed_in.assert_no_content();

    for page in ["/profile/security", "/profile/two-factor", "/new-recovery-code"] {
        let response = app.get(page).with_cookies_from(&signed_in).await;
        assert_eq!(response.header("cache-control"), Some("no-store"), "{page}");
    }
    for page in [
        "/reset-password",
        "/register/confirmation",
        "/two-factor-challenge",
        "/login",
    ] {
        let response = app.get(page).await;
        assert_eq!(response.header("cache-control"), Some("no-store"), "{page}");
    }

    Ok(())
}

/// The code of the newest mail with a sign-in link, a line of eight digits. The mail goes out after the answer, so this
/// waits for it, ten seconds at most: on a busy machine the work before it can take a while.
async fn code_in(mail: &mail::MailFake) -> Option<String> {
    for _ in 0..500 {
        let sent = mail.queued::<MagicLinkMail>();
        if let Some(text) = sent.last().and_then(|mail| mail.text()) {
            return text
                .lines()
                .find(|line| line.len() == 8 && line.bytes().all(|byte| byte.is_ascii_digit()))
                .map(str::to_owned);
        }
        laravel::task::sleep(20.milliseconds()).await;
    }

    None
}

// The code from the mail counts only in the browser that asked for the link, and says so in the application's
// German; a wrong code is turned away in German too. The right one leads on to the second factor, as the link does.
#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn the_code_from_the_mail_signs_in_where_the_link_was_asked_for(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    Methods::current()
        .await?
        .with_magic_link(MagicLink::WithSecondFactor)
        .save_without_sudo()
        .await?;
    let ada = create!(User::factory() { email: "ada@example.com" }).await?;
    app::testing::with_second_factor(&ada).await?;

    let asked = app
        .post("/magic-link")
        .json(json!({ "email": "ada@example.com" }))
        .await;
    asked.assert_status(StatusCode::ACCEPTED);
    let code = code_in(&mail).await.expect("a code in the mail");

    app.post("/magic-link/code")
        .json(json!({ "code": code }))
        .await
        .assert_invalid_messages(&[(
            "code",
            "Gib den Code in dem Browser ein, in dem du den Link angefordert hast.",
        )])
        .assert_guest();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    app.post("/magic-link/code")
        .json(json!({ "code": wrong }))
        .with_cookies_from(&asked)
        .await
        .assert_invalid_messages(&[(
            "code",
            "Mit diesem Code meldest du dich nicht an. Prüfe ihn oder fordere einen neuen Link an.",
        )]);

    let right = app
        .post("/magic-link/code")
        .json(json!({ "code": code }))
        .with_cookies_from(&asked)
        .await;
    assert_eq!(right.json()["two_factor"], true, "{}", right.text());
    let signed_in = app
        .post("/two-factor-challenge")
        .with_cookies_from(&right)
        .json(json!({ "code": app::testing::second_factor_code() }))
        .await;
    assert!(signed_in.status().is_success(), "{}", signed_in.text());
    app.get(route!(profile::edit)?)
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();

    Ok(())
}

// An account that never chose a language gets the link in the language of the page that asked for it, not in the
// installation's English; an account that chose keeps its language.
#[laravel::test(app = app::testing::working)]
async fn the_link_speaks_the_language_of_the_request_while_the_account_never_chose(
    app: Application,
) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    Methods::current()
        .await?
        .with_magic_link(MagicLink::WithSecondFactor)
        .save_without_sudo()
        .await?;
    for (email, chosen) in [
        ("ada@example.com", None),
        ("grace@example.com", None),
        ("linus@example.com", Some("en")),
    ] {
        let user = create!(User::factory() { email: email, locale: chosen.map(StoredLocale::stored) }).await?;
        app::testing::with_second_factor(&user).await?;
    }

    for (email, language) in [
        ("ada@example.com", "de-DE,de;q=0.9"),
        ("grace@example.com", "en"),
        ("linus@example.com", "de"),
    ] {
        app.post("/magic-link")
            .header("accept-language", language)
            .json(json!({ "email": email }))
            .await
            .assert_status(StatusCode::ACCEPTED);
    }

    for _ in 0..500 {
        if mail.queued::<MagicLinkMail>().len() == 3 {
            break;
        }
        laravel::task::sleep(20.milliseconds()).await;
    }
    for (email, subject) in [
        ("ada@example.com", "Dein Link zum Anmelden"),
        ("grace@example.com", "Your link to sign in"),
        ("linus@example.com", "Your link to sign in"),
    ] {
        mail.assert_queued_where::<MagicLinkMail>(|queued| queued.has_to(email) && queued.subject() == subject);
    }

    Ok(())
}
