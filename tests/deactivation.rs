//! Switching an account off ends whatever let its owner in, so none of it works again once the account is switched on:
//! nor does what an account still has that was switched off without that.

use app::features::MailStatus;
use app::http::handlers::{profile, users};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::User;
use app::permissions::MANAGE_USERS;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::testing::{fresh, reset_token, with_second_factor};
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::USER;
use laravel_rust_authentication::{MagicLink, MagicLinkMail, Methods};

async fn administrator() -> laravel::Result<User> {
    User::factory()
        .with_permissions([
            MANAGE_USERS,
            #[cfg(feature = "mcp")]
            USE_MCP,
        ])
        .with_second_factor()
        .create()
        .await
}

async fn bob() -> laravel::Result<User> {
    create!(
        User::factory().with_permissions([
            #[cfg(feature = "mcp")]
            USE_MCP,
        ]) { name: "Bob", email: "bob@example.com" }
    )
    .await
}

/// How an account was switched off.
#[derive(Clone, Copy)]
enum SwitchedOff {
    /// On its page.
    OnThePage,
    /// In the database, as a version that ended nothing left it.
    InTheDatabase,
}

async fn switch_off_and_on(app: &Application, admin: &User, user: &User, off: SwitchedOff) -> laravel::Result<()> {
    match off {
        SwitchedOff::OnThePage => {
            switch(app, admin, user, false).await?;
            assert_nothing_left(app, user).await;
        }
        SwitchedOff::InTheDatabase => {
            let mut stored = fresh(user).await?;
            update!(stored { is_active: false }).await?;
        }
    }

    switch(app, admin, user, true).await
}

async fn switch(app: &Application, admin: &User, user: &User, is_active: bool) -> laravel::Result<()> {
    app.put(route!(users::update, user)?)
        .acting_as(admin)
        .json(json!({ "is_active": is_active }))
        .await
        .assert_redirect_to(route!(users::index)?);
    assert_eq!(fresh(user).await?.is_active, is_active);

    Ok(())
}

/// Switching off ends at once what switching on would end anyway: no session or token waits for it.
async fn assert_nothing_left(app: &Application, user: &User) {
    app.assert_database_missing("sessions", json!({ "user_id": user.id }))
        .await;
    #[cfg(feature = "mcp")]
    app.assert_database_missing("api_tokens", json!({ "holder_type": USER, "holder_id": user.id }))
        .await;
}

/// Signs Bob in with his password, in a browser that stays signed in if `remember`.
async fn sign_in(app: &Application, remember: bool) -> TestResponse {
    let browser = app
        .post("/login")
        .json(json!({ "email": "bob@example.com", "password": "password", "remember": remember }))
        .await;
    browser.assert_no_content();

    browser
}

async fn is_signed_in(app: &Application, browser: &TestResponse) -> laravel::Result<bool> {
    Ok(app
        .get(route!(profile::edit)?)
        .with_cookies_from(browser)
        .await
        .status()
        == 200)
}

/// The code of the first link to sign in, which goes out after the answer.
async fn sign_in_code(mail: &MailFake) -> Option<String> {
    for _ in 0..500 {
        if let Some(text) = mail.queued::<MagicLinkMail>().last().and_then(|mail| mail.text()) {
            return text
                .lines()
                .find(|line| line.len() == 8 && line.bytes().all(|byte| byte.is_ascii_digit()))
                .map(str::to_owned);
        }
        laravel::task::sleep(20.milliseconds()).await;
    }

    None
}

#[laravel::test(app = app::testing::with_sessions)]
async fn no_sign_in_or_token_from_before_works_once_the_account_is_switched_on_again(
    app: Application,
) -> laravel::Result<()> {
    no_sign_in_or_token_works_again(app, SwitchedOff::OnThePage).await
}

#[laravel::test(app = app::testing::with_sessions)]
async fn no_sign_in_or_token_left_by_an_earlier_version_works_once_the_account_is_switched_on(
    app: Application,
) -> laravel::Result<()> {
    no_sign_in_or_token_works_again(app, SwitchedOff::InTheDatabase).await
}

async fn no_sign_in_or_token_works_again(app: Application, off: SwitchedOff) -> laravel::Result<()> {
    // Signing in on a new device sends a mail.
    let _mail = mail::fake();
    let admin = administrator().await?;
    let bob = bob().await?;
    let remembered = sign_in(&app, true).await;
    // Only the cookie that keeps this browser signed in is left to let Bob in.
    db::table("sessions")
        .filter(db::col("user_id").eq(bob.id))
        .delete()
        .await?;
    let session = sign_in(&app, false).await;
    assert!(is_signed_in(&app, &session).await?);
    #[cfg(feature = "mcp")]
    let token = mcp_token(&bob, &[Area::Profile], true).await?;
    #[cfg(feature = "mcp")]
    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    switch_off_and_on(&app, &admin, &bob, off).await?;

    // The mark that refuses what a build without MCP leaves.
    assert!(fresh(&bob).await?.credentials_changed_at.is_some());
    let mut works = Vec::new();
    if is_signed_in(&app, &session).await? {
        works.push("session");
    }
    if is_signed_in(&app, &remembered).await? {
        works.push("remembered browser");
    }
    #[cfg(feature = "mcp")]
    if mcp(&app, &token, "ping", json!({})).await.status() == 200 {
        works.push("token");
    }
    assert_eq!(works, Vec::<&str>::new());

    // What Bob signs in with still works, and a token he makes now.
    assert!(is_signed_in(&app, &sign_in(&app, false).await).await?);
    #[cfg(feature = "mcp")]
    {
        let token = mcp_token(&fresh(&bob).await?, &[Area::Profile], true).await?;
        mcp(&app, &token, "ping", json!({})).await.assert_ok()
    };

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn no_link_from_before_works_once_the_account_is_switched_on_again(app: Application) -> laravel::Result<()> {
    no_link_works_again(app, SwitchedOff::OnThePage).await
}

#[laravel::test(app = app::testing::with_sessions)]
async fn no_link_left_by_an_earlier_version_works_once_the_account_is_switched_on(
    app: Application,
) -> laravel::Result<()> {
    no_link_works_again(app, SwitchedOff::InTheDatabase).await
}

async fn no_link_works_again(app: Application, off: SwitchedOff) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    Methods::current()
        .await?
        .with_password_reset(true)
        .with_magic_link(MagicLink::WithSecondFactor)
        .save_without_sudo()
        .await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let bob = bob().await?;
    with_second_factor(&bob).await?;
    let asked = app.post("/magic-link").json(json!({ "email": bob.email })).await;
    asked.assert_successful();
    let code = sign_in_code(&mail).await.expect("a code in the mail");
    app.post("/forgot-password")
        .json(json!({ "email": bob.email }))
        .await
        .assert_successful();
    let reset = reset_token(&mail).await;

    switch_off_and_on(&app, &admin, &bob, off).await?;

    let mut works = Vec::new();
    let by_code = app
        .post("/magic-link/code")
        .with_cookies_from(&asked)
        .json(json!({ "code": code }))
        .await;
    if by_code.status().is_success() {
        works.push("link to sign in");
    }
    let password = "a new and long password";
    let by_reset = app
        .put("/reset-password")
        .json(json!({
            "token": reset, "email": bob.email, "password": password, "password_confirmation": password,
        }))
        .await;
    if by_reset.status().is_success() {
        works.push("reset link");
    }
    assert_eq!(works, Vec::<&str>::new());

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_save_that_switches_nobody_off_leaves_their_access(app: Application) -> laravel::Result<()> {
    // Signing in on a new device sends a mail.
    let _mail = mail::fake();
    let admin = administrator().await?;
    let bob = bob().await?;
    let session = sign_in(&app, false).await;
    #[cfg(feature = "mcp")]
    let token = mcp_token(&bob, &[Area::Profile], true).await?;

    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(json!({ "name": "Robert", "is_active": true }))
        .await
        .assert_redirect_to(route!(users::index)?);

    let robert = fresh(&bob).await?;
    assert_eq!((robert.name.as_str(), robert.credentials_changed_at), ("Robert", None));
    assert!(is_signed_in(&app, &session).await?);
    #[cfg(feature = "mcp")]
    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::with_sessions)]
async fn switched_off_through_mcp_nothing_from_before_works_again_either(app: Application) -> laravel::Result<()> {
    // Signing in on a new device sends a mail.
    let _mail = mail::fake();
    let admin = administrator().await?;
    let admins_token = mcp_token(&admin, &[Area::Users], false).await?;
    let bob = bob().await?;
    let session = sign_in(&app, false).await;
    let token = mcp_token(&bob, &[Area::Profile], true).await?;

    let switched_off = mcp_call(
        &app,
        &admins_token,
        "users_update",
        json!({ "user": bob.id, "is_active": false }),
    )
    .await;
    assert_eq!(switched_off["isError"], json!(false), "{switched_off}");
    assert_nothing_left(&app, &bob).await;
    switch(&app, &admin, &bob, true).await?;

    assert!(!is_signed_in(&app, &session).await?);
    mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();
    mcp(&app, &admins_token, "ping", json!({})).await.assert_ok();

    Ok(())
}
