//! An administrator switches on an account they switched off before its first password was chosen, and so hands it to
//! whoever reads the mailbox: the owner chooses a password through the link in the email.

mod common;

use app::features::MailStatus;
use app::http::handlers::users::{self, password_link};
use app::mail::SetPassword;
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
use app::testing::{audit_trail, flashed};
use laravel::mail::{self, MailFake};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_audit::{Action, Actor};
use laravel_rust_authentication::{Methods, sessions};

async fn administrator() -> laravel::Result<User> {
    User::factory()
        .with_permissions([MANAGE_USERS])
        .with_second_factor()
        .create()
        .await
}

/// An account an administrator made and switched off before anyone chose its first password.
async fn switched_off_before_its_first_password(email: &str) -> laravel::Result<User> {
    let password = app::actions::first_password::unusable_password()?;
    create!(
        User::factory()
            .unverified()
            .inactive() { name: "Ada", email: email, password: password }
    )
    .await
}

async fn fresh(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

/// Switches `user` on in a browser in which `admin` confirmed their password.
async fn switch_on_as(app: &Application, admin: &User, user: &User) -> laravel::Result<TestResponse> {
    Ok(app
        .put(route!(users::update, user)?)
        .with_cookies_from(&common::with_sudo(app, admin, "password").await)
        .acting_as(admin)
        .form([
            ("name", user.name.as_str()),
            ("email", user.email.as_str()),
            ("is_active", "1"),
        ])
        .await)
}

async fn send_link_as(app: &Application, admin: &User, user: &User) -> laravel::Result<TestResponse> {
    Ok(app
        .post(route!(password_link::store, user)?)
        .with_cookies_from(&common::with_sudo(app, admin, "password").await)
        .acting_as(admin)
        .from(&route!(users::edit, user)?)
        .await)
}

/// The address and the token the newest link carries in its fragment, which never reaches a server's log.
fn link(mail: &MailFake) -> Option<(String, String)> {
    let queued = mail.queued::<SetPassword>();
    let newest = queued.last()?;
    let url = &newest.mailable().url;
    let (page, fragment) = url.split_once('#')?;
    assert!(page.ends_with("/reset-password"), "{url}");
    let token = fragment.split('&').find_map(|pair| pair.strip_prefix("token="))?;

    Some((newest.to()[0].email().to_owned(), token.to_owned()))
}

async fn choose_password(app: &Application, (email, token): &(String, String), password: &str) -> TestResponse {
    app.put("/reset-password")
        .json(json!({ "token": token, "email": email, "password": password, "password_confirmation": password }))
        .await
}

async fn can_log_in(app: &Application, email: &str, password: &str) -> laravel::Result<bool> {
    let response = app
        .post(route!(sessions::store::<User>)?)
        .json(json!({ "email": email, "password": password }))
        .await;

    Ok(response.status() == 204)
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn switching_on_hands_the_account_to_whoever_reads_the_mailbox(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let ada = switched_off_before_its_first_password("ada@example.com").await?;

    let switched = switch_on_as(&app, &admin, &ada).await?;
    switched.assert_redirect_to(route!(users::index)?);
    assert_eq!(
        flashed(&switched, "toast"),
        Some(json!({ "type": "success", "message": "Activated. A link to choose a password went to the address." }))
    );
    let ada = fresh(&ada).await?;
    assert!(ada.is_active);
    assert!(
        ada.email_verified_at.is_none(),
        "verified before anyone chose a password"
    );

    let sent = mail.queued::<SetPassword>();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].has_to("ada@example.com"));
    assert_eq!(sent[0].subject(), "Dein Konto ist freigeschaltet");
    let token = link(&mail).expect("a link to choose a password");

    choose_password(&app, &token, "das-eigene-passwort")
        .await
        .assert_no_content();
    assert!(
        fresh(&ada).await?.email_verified_at.is_some(),
        "the link proved the mailbox"
    );
    let root = User::factory().super_admin().create().await?;
    // The password and the address it confirms are one change of the account.
    let trail = audit_trail(&root, "user", ada.id).await?;
    let confirmed = &trail[0];
    assert_eq!(confirmed.action, Action::UPDATED.name());
    assert_eq!(confirmed.actor, Actor::Guest);
    let fields: Vec<&str> = confirmed.changes.iter().map(|change| change.field.as_str()).collect();
    assert_eq!(fields, ["email_verified_at", "password"], "{confirmed:?}");
    assert_eq!(confirmed.changes[0].old, None);
    assert!(confirmed.changes[0].new.is_some());
    assert_ne!(trail[1].action, Action::UPDATED.name(), "{trail:?}");
    assert!(can_log_in(&app, "ada@example.com", "das-eigene-passwort").await?);
    // The same link chooses no second password.
    choose_password(&app, &token, "yet-another-password")
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn switching_on_needs_the_administrators_sudo_and_working_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = administrator().await?;
    let ada = switched_off_before_its_first_password("ada@example.com").await?;
    let form = [("name", "Ada"), ("email", "ada@example.com"), ("is_active", "1")];

    app.put(route!(users::update, &ada)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form(form)
        .await
        .assert_invalid_messages(&[(
            "is_active",
            "Ohne funktionierenden Mailversand lässt sich das Konto nicht freischalten",
        )]);

    MailStatus::passed_test().await?;
    for (locale, message) in [
        ("de", "Bestätige zuerst dein Passwort."),
        ("en", "Confirm your password first."),
    ] {
        app.put(route!(users::update, &ada)?)
            .acting_as(&admin)
            .header("accept-language", locale)
            .form(form)
            .await
            .assert_invalid_messages(&[("confirmation", message)]);
    }
    let unchanged = fresh(&ada).await?;
    assert!(!unchanged.is_active);
    assert_eq!(unchanged.password, ada.password);
    mail.assert_queued_times::<SetPassword>(0);

    // A password the administrator sends along goes nowhere: the owner chooses theirs through the link.
    app.put(route!(users::update, &ada)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", "Ada"),
            ("email", "ada@example.com"),
            ("is_active", "1"),
            ("password", "vom-admin-gewaehlt"),
            ("password_confirmation", "vom-admin-gewaehlt"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);
    mail.assert_queued_times::<SetPassword>(1);
    assert!(!laravel::hash::check("vom-admin-gewaehlt", &fresh(&ada).await?.password).await);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn saved_again_while_it_waits_nothing_goes_out_a_second_time(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let ada = create!(User::factory().unverified().inactive() { email: "ada@example.com", locale: StoredLocale::stored("en") }).await?;

    switch_on_as(&app, &admin, &ada).await?.assert_redirect();
    assert_eq!(mail.queued::<SetPassword>()[0].subject(), "Your account is active");
    app.get(route!(users::edit, &ada)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.verified", false)
        .equals("user.is_active", true);

    switch_on_as(&app, &admin, &fresh(&ada).await?).await?.assert_redirect();
    mail.assert_queued_times::<SetPassword>(1);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn the_administrator_sends_a_waiting_account_a_new_link(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let ada = switched_off_before_its_first_password("ada@example.com").await?;
    switch_on_as(&app, &admin, &ada).await?.assert_redirect();
    let first = link(&mail).expect("a first link");
    let ada = fresh(&ada).await?;

    app.get(route!(users::edit, &ada)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.password_link", route!(password_link::store, &ada)?);

    // One link in fifteen minutes, so a stolen session can't fill the mailbox.
    let held_back = send_link_as(&app, &admin, &ada).await?;
    held_back.assert_redirect_to(route!(users::edit, &ada)?);
    assert_eq!(
        flashed(&held_back, "toast").and_then(|toast| toast.get("message").cloned()),
        Some(json!("Just sent. Please try again in :seconds s."))
    );
    mail.assert_queued_times::<SetPassword>(1);

    app.travel(15.minutes());
    let sent = send_link_as(&app, &admin, &ada).await?;
    assert_eq!(
        flashed(&sent, "toast"),
        Some(json!({ "type": "success", "message": "A new link to choose a password went to the address." }))
    );
    mail.assert_queued_times::<SetPassword>(2);
    let second = link(&mail).expect("a second link");
    assert_ne!(first, second);

    choose_password(&app, &second, "das-eigene-passwort")
        .await
        .assert_no_content();

    // Once it has a password, there is nothing to send.
    let chose = fresh(&ada).await?;
    app.get(route!(users::edit, &chose)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.password_link", serde_json::Value::Null);
    app.travel(15.minutes());
    send_link_as(&app, &admin, &chose)
        .await?
        .assert_invalid_messages(&[("password_link", "Dieses Konto wartet nicht auf ein Passwort.")]);
    mail.assert_queued_times::<SetPassword>(2);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn a_new_link_needs_the_right_the_account_and_the_administrators_sudo(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let waiting = create!(User::factory().unverified() { email: "new@example.com" }).await?;
    let url = route!(password_link::store, &waiting)?;

    app.post(&url).await.assert_redirect_to(route!(sessions::create)?);
    let plain = User::factory().create().await?;
    app.post(&url)
        .with_cookies_from(&common::with_sudo(&app, &plain, "password").await)
        .acting_as(&plain)
        .await
        .assert_not_found();
    app.post(&url)
        .acting_as(&admin)
        .await
        .assert_invalid_messages(&[("confirmation", "Bestätige zuerst dein Passwort.")]);
    let super_admin =
        create!(User::factory().unverified() { email: "super@example.com", is_super_admin: true }).await?;
    app::testing::with_second_factor(&super_admin).await?;
    send_link_as(&app, &admin, &super_admin).await?.assert_not_found();
    let waiting = switched_off_before_its_first_password("anmeldung@example.com").await?;
    send_link_as(&app, &admin, &waiting)
        .await?
        .assert_invalid(&["password_link"]);
    mail.assert_queued_times::<SetPassword>(0);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_new_link_needs_working_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = administrator().await?;
    let waiting = create!(User::factory().unverified() { email: "new@example.com" }).await?;

    send_link_as(&app, &admin, &waiting)
        .await?
        .assert_invalid(&["password_link"]);

    mail.assert_queued_times::<SetPassword>(0);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn the_email_names_forgot_password_only_while_it_takes_effect(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let on = switched_off_before_its_first_password("an@example.com").await?;
    let off = switched_off_before_its_first_password("aus@example.com").await?;

    switch_on_as(&app, &admin, &on).await?.assert_redirect();
    Methods::current()
        .await?
        .with_password_reset(false)
        .save_without_sudo()
        .await?;
    switch_on_as(&app, &admin, &off).await?.assert_redirect();

    let sent = mail.queued::<SetPassword>();
    assert!(
        sent[0]
            .text()
            .is_some_and(|text| text.contains("„Passwort vergessen?“"))
    );
    assert!(sent[1].text().is_some_and(|text| {
        !text.contains("Passwort vergessen") && text.contains("Danach kann dir ein Administrator einen neuen schicken.")
    }));
    // The link still chooses the first password while nobody may ask for a reset.
    choose_password(&app, &link(&mail).expect("a link"), "das-eigene-passwort")
        .await
        .assert_no_content();

    Ok(())
}
