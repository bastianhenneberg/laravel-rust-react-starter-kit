//! An administrator switches on a sign-up nobody confirmed and so hands the account to whoever reads the mailbox: the
//! password the sign-up chose stops, and the owner chooses one through the link in the email.

mod common;

use app::features::MailStatus;
use app::http::handlers::users::{self, password_link};
use app::mail::SetPassword;
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
use app::testing::{audit_trail, flashed};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_audit::{Action, Actor};
use laravel_rust_authentication::{Methods, sessions};
use laravel_rust_permissions::HasPermissions;

const STRANGER: &str = "das-passwort-eines-fremden";

async fn administrator() -> laravel::Result<User> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;

    Ok(admin)
}

async fn sign_up(email: &str) -> laravel::Result<User> {
    create!(User::factory().unverified().inactive() { name: "Opfer", email: email, password: STRANGER }).await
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
async fn switching_on_a_sign_up_hands_the_account_to_whoever_reads_the_mailbox(
    app: Application,
) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let opfer = sign_up("opfer@example.com").await?;

    let switched = switch_on_as(&app, &admin, &opfer).await?;
    switched.assert_redirect_to(route!(users::index)?);
    assert_eq!(
        flashed(&switched, "toast"),
        Some(json!({ "type": "success", "message": "app.users.activated_link_sent" }))
    );
    let opfer = fresh(&opfer).await?;
    assert!(opfer.is_active);
    assert!(
        opfer.email_verified_at.is_none(),
        "verified before anyone chose a password"
    );
    assert!(!can_log_in(&app, "opfer@example.com", STRANGER).await?);

    let sent = mail.queued::<SetPassword>();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].has_to("opfer@example.com"));
    assert_eq!(sent[0].subject(), "Dein Konto ist freigeschaltet");
    let token = link(&mail).expect("a link to choose a password");

    choose_password(&app, &token, "das-eigene-passwort")
        .await
        .assert_no_content();
    assert!(
        fresh(&opfer).await?.email_verified_at.is_some(),
        "the link proved the mailbox"
    );
    let root = User::factory().super_admin().create().await?;
    let confirmed = &audit_trail(&root, "user", opfer.id).await?[0];
    assert_eq!(confirmed.action, Action::UPDATED.name());
    assert_eq!(confirmed.actor, Actor::Guest);
    assert_eq!(confirmed.changes.len(), 1, "{confirmed:?}");
    assert_eq!(confirmed.changes[0].field, "email_verified_at");
    assert_eq!(confirmed.changes[0].old, None);
    assert!(confirmed.changes[0].new.is_some());
    assert!(can_log_in(&app, "opfer@example.com", "das-eigene-passwort").await?);
    // The same link chooses no second password...
    choose_password(&app, &token, "noch-ein-passwort")
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn switching_on_needs_the_administrators_sudo_and_working_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = administrator().await?;
    let opfer = sign_up("opfer@example.com").await?;
    let form = [("name", "Opfer"), ("email", "opfer@example.com"), ("is_active", "1")];

    app.put(route!(users::update, &opfer)?)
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
        app.put(route!(users::update, &opfer)?)
            .acting_as(&admin)
            .header("accept-language", locale)
            .form(form)
            .await
            .assert_invalid_messages(&[("confirmation", message)]);
    }
    let unchanged = fresh(&opfer).await?;
    assert!(!unchanged.is_active);
    assert_eq!(unchanged.password, opfer.password);
    mail.assert_queued_times::<SetPassword>(0);

    // A password the administrator sends along goes nowhere: the owner chooses theirs through the link...
    app.put(route!(users::update, &opfer)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", "Opfer"),
            ("email", "opfer@example.com"),
            ("is_active", "1"),
            ("password", "vom-admin-gewaehlt"),
            ("password_confirmation", "vom-admin-gewaehlt"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);
    mail.assert_queued_times::<SetPassword>(1);
    assert!(!laravel::hash::check("vom-admin-gewaehlt", &fresh(&opfer).await?.password).await);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn switching_on_ends_the_sessions_of_the_sign_up(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let opfer = sign_up("opfer@example.com").await?;
    db::table("sessions")
        .insert(db::values! {
            id: "eine-sitzung",
            user_id: opfer.id,
            payload: "",
            last_activity: laravel::now(),
        })
        .await?;

    switch_on_as(&app, &administrator().await?, &opfer)
        .await?
        .assert_redirect();

    app.assert_database_missing("sessions", json!({ "user_id": opfer.id }))
        .await;

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn saved_again_while_it_waits_nothing_goes_out_a_second_time(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let opfer = create!(User::factory().unverified().inactive() { email: "opfer@example.com", locale: StoredLocale::stored("en") }).await?;

    switch_on_as(&app, &admin, &opfer).await?.assert_redirect();
    assert_eq!(mail.queued::<SetPassword>()[0].subject(), "Your account is active");
    app.get(route!(users::edit, &opfer)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.verified", false)
        .equals("user.is_active", true);

    switch_on_as(&app, &admin, &fresh(&opfer).await?)
        .await?
        .assert_redirect();
    mail.assert_queued_times::<SetPassword>(1);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn the_administrator_sends_a_waiting_account_a_new_link(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let admin = administrator().await?;
    let opfer = sign_up("opfer@example.com").await?;
    switch_on_as(&app, &admin, &opfer).await?.assert_redirect();
    let first = link(&mail).expect("a first link");
    let opfer = fresh(&opfer).await?;

    app.get(route!(users::edit, &opfer)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.password_link", route!(password_link::store, &opfer)?);

    // One link in fifteen minutes, so a stolen session can't fill the mailbox...
    let held_back = send_link_as(&app, &admin, &opfer).await?;
    held_back.assert_redirect_to(route!(users::edit, &opfer)?);
    assert_eq!(
        flashed(&held_back, "toast").and_then(|toast| toast.get("message").cloned()),
        Some(json!("app.users.password_link_throttled"))
    );
    mail.assert_queued_times::<SetPassword>(1);

    app.travel(15.minutes());
    let sent = send_link_as(&app, &admin, &opfer).await?;
    assert_eq!(
        flashed(&sent, "toast"),
        Some(json!({ "type": "success", "message": "app.users.password_link_sent" }))
    );
    mail.assert_queued_times::<SetPassword>(2);
    let second = link(&mail).expect("a second link");
    assert_ne!(first, second);

    choose_password(&app, &second, "das-eigene-passwort")
        .await
        .assert_no_content();

    // Once it has a password, there is nothing to send...
    let chose = fresh(&opfer).await?;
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
    let waiting = create!(User::factory().unverified() { email: "neu@example.com" }).await?;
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
    let sign_up = sign_up("anmeldung@example.com").await?;
    send_link_as(&app, &admin, &sign_up)
        .await?
        .assert_invalid(&["password_link"]);
    mail.assert_queued_times::<SetPassword>(0);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_new_link_needs_working_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = administrator().await?;
    let waiting = create!(User::factory().unverified() { email: "neu@example.com" }).await?;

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
    let on = sign_up("an@example.com").await?;
    let off = sign_up("aus@example.com").await?;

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
    // The link still chooses the first password while nobody may ask for a reset...
    choose_password(&app, &link(&mail).expect("a link"), "das-eigene-passwort")
        .await
        .assert_no_content();

    Ok(())
}
