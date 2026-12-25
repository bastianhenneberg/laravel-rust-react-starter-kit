mod common;

use std::sync::atomic::Ordering;

use app::features::MailStatus;
use app::http::handlers::profile::pending_email;
use app::http::handlers::{profile, users};
use app::mail::{AddressMoved, ConfirmNewEmail, EmailChangeRequested, EmailTaken};
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
use app::testing::flashed;
use app::testing::{SESSION_READ, SESSION_WRITE, audit_trail, fresh, refuse_security_log_entries, reset_token};
use laravel::mail::{self, MailFake};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_audit::{Action, Actor};
use laravel_rust_authentication::security_log::{Kind, SecurityEvent};
use laravel_rust_authentication::{Methods, sessions};
use laravel_rust_permissions::HasPermissions;

const PASSWORD: &str = "mein-langes-passwort";

async fn verification_on() -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    Methods::current()
        .await?
        .with_password_reset(true)
        .with_email_verification(true)
        .save_without_sudo()
        .await
}

async fn anna() -> laravel::Result<User> {
    create!(User::factory() { name: "Anna", email: "anna@example.com", password: PASSWORD, locale: StoredLocale::stored("de") }).await
}

/// Asks to move `user` to `email`, in a browser where they confirmed `password` first, if given.
async fn ask(app: &Application, user: &User, email: &str, password: Option<&str>) -> TestResponse {
    let mut request = app.put(route!(profile::update).unwrap_or_default());
    if let Some(password) = password {
        request = request.with_cookies_from(&common::with_sudo(app, user, password).await);
    }

    request
        .acting_as(user)
        .from(&route!(profile::edit).unwrap_or_default())
        .form([("name", user.name.as_str()), ("email", email)])
        .await
}

fn link(mail: &MailFake) -> Option<String> {
    Some(mail.queued::<ConfirmNewEmail>().last()?.mailable().url.clone())
}

#[laravel::test(app = app::testing::working)]
async fn guests_change_nothing_and_a_link_brings_them_back_after_signing_in(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let url = link(&mail).expect("a link");

    app.post(route!(pending_email::store)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);
    app.delete(route!(pending_email::destroy)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);
    app.put(&url).await.assert_redirect_to(route!(sessions::create)?);
    let opened = app.get(&url).await;
    opened.assert_redirect_to(route!(sessions::create)?);

    // Signing in with the address still in use leads back to the link.
    app.post(route!(sessions::store::<User>)?)
        .with_cookies_from(&opened)
        .form([("email", "anna@example.com"), ("password", PASSWORD)])
        .await
        .assert_redirect_to(&url);
    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "email": "anna@example.com", "pending_email": "new@example.com" }),
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_address_waits_for_its_link_and_the_old_one_hears_of_it(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;

    let asked = app
        .put(route!(profile::update)?)
        .with_cookies_from(&common::with_sudo(&app, &anna, PASSWORD).await)
        .acting_as(&anna)
        .from(&route!(profile::edit)?)
        .form([("name", "Anna New"), ("email", "New@Example.com")])
        .await;

    asked.assert_redirect_to(route!(profile::edit)?);
    assert_eq!(
        flashed(&asked, "toast"),
        Some(
            json!({ "type": "success", "message": "Saved. Please confirm the new address through the link we sent \
                there." })
        )
    );
    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "name": "Anna New", "email": "anna@example.com", "pending_email": "new@example.com" }),
    )
    .await;

    let links = mail.queued::<ConfirmNewEmail>();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].to()[0].email(), "new@example.com");
    assert_eq!(links[0].to()[0].name(), Some("Anna New"));
    assert_eq!(links[0].subject(), "Bestätige deine neue Adresse");
    // The link is long: on a phone it breaks instead of widening the mail.
    assert!(
        links[0]
            .html()
            .is_some_and(|html| html.contains("overflow-wrap: anywhere"))
    );

    let notices = mail.queued::<EmailChangeRequested>();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].to()[0].email(), "anna@example.com");
    assert!(notices[0].text().is_some_and(|text| {
        text.contains("n…@example.com")
            && !text.contains("new@example.com")
            && text.contains("verwirf die Änderung im Profil und ändere dein Passwort")
    }));

    // Until the link is confirmed, the old address signs in.
    app.post(route!(sessions::store::<User>)?)
        .form([("email", "new@example.com"), ("password", PASSWORD)])
        .await
        .assert_invalid(&["email"]);
    app.post(route!(sessions::store::<User>)?)
        .form([("email", "anna@example.com"), ("password", PASSWORD)])
        .await
        .assert_redirect();

    let edited = app.get(route!(profile::edit)?).acting_as(&fresh(&anna).await?).await;
    edited
        .assert_inertia()
        .equals("profile.email", "anna@example.com")
        .equals("profile.pending_email", "new@example.com");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn changing_the_address_needs_sudo(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    create!(User::factory() { email: "vergeben@example.com" }).await?;

    // Without it, nothing tells whether the address is taken.
    for address in ["new@example.com", "vergeben@example.com"] {
        ask(&app, &anna, address, None)
            .await
            .assert_invalid_messages(&[("email", "Bestätige zuerst dein Passwort.")]);
    }
    let ben = create!(User::factory() { name: "Ben", locale: StoredLocale::stored("en") }).await?;
    ask(&app, &ben, "new@example.com", None)
        .await
        .assert_invalid_messages(&[("email", "Confirm your password first.")]);

    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "email": "anna@example.com", "pending_email": null }),
    )
    .await;
    mail.assert_queued_times::<ConfirmNewEmail>(0);
    mail.assert_queued_times::<EmailChangeRequested>(0);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_taken_address_gets_the_same_answer_and_its_owner_a_note(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    let owner = create!(User::factory() { email: "vergeben@example.com", locale: StoredLocale::stored("en") }).await?;

    let free = ask(&app, &anna, "free@example.com", Some(PASSWORD)).await;
    app.travel(61.seconds());
    let taken = ask(&app, &anna, "vergeben@example.com", Some(PASSWORD)).await;

    assert_eq!(free.status(), taken.status());
    assert_eq!(free.header("location"), taken.header("location"));
    assert_eq!(flashed(&free, "toast"), flashed(&taken, "toast"));
    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "email": "anna@example.com", "pending_email": "vergeben@example.com" }),
    )
    .await;

    mail.assert_queued_times::<ConfirmNewEmail>(1);
    mail.assert_queued_times::<EmailChangeRequested>(2);
    let notes = mail.queued::<EmailTaken>();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].to()[0].email(), owner.email);
    assert_eq!(notes[0].subject(), "This address already has an account");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_link_moves_the_account_once(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    // A reset link the old address got before the move, to try once the address has moved.
    app.post("/forgot-password")
        .json(json!({ "email": "anna@example.com" }))
        .await
        .assert_successful();
    let token = reset_token(&mail).await;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let url = link(&mail).expect("a link");
    let anna = fresh(&anna).await?;

    // Opening it shows what it does and changes nothing, as a mail scanner may open it.
    app.get(&url)
        .acting_as(&anna)
        .await
        .assert_inertia()
        .component("profile/ConfirmEmail")
        .equals("email", "new@example.com");
    app.assert_database_has("users", json!({ "id": anna.id, "email": "anna@example.com" }))
        .await;

    let confirmed = app.put(&url).acting_as(&anna).await;
    confirmed.assert_redirect_to(route!(profile::edit)?);
    assert_eq!(
        flashed(&confirmed, "toast"),
        Some(json!({ "type": "success", "message": "New address confirmed. From now on you sign in with it." }))
    );
    let moved = fresh(&anna).await?;
    assert_eq!(moved.email, "new@example.com");
    assert_eq!(moved.pending_email, None);
    assert!(moved.email_verified_at.is_some());

    app.put(&url).acting_as(&moved).await.assert_invalid(&["email"]);
    app.get(&url)
        .acting_as(&moved)
        .await
        .assert_inertia()
        .component("profile/EmailLinkInvalid");

    // The move is a query, which fires no model event: it writes its entry itself, once.
    let root = User::factory().super_admin().create().await?;
    let entries = audit_trail(&root, "user", anna.id).await?;
    let confirmed = &entries[0];
    assert_eq!(confirmed.action, Action::UPDATED.name());
    assert!(
        matches!(&confirmed.actor, Actor::Account { id, .. } if *id == anna.id),
        "{:?}",
        confirmed.actor
    );
    let changed: Vec<_> = confirmed
        .changes
        .iter()
        .map(|change| (change.field.as_str(), change.old.clone(), change.new.is_some()))
        .collect();
    assert_eq!(
        changed,
        [
            ("email", Some(json!("anna@example.com")), true),
            ("email_verified_at", Some(json!(anna.email_verified_at)), true),
            ("pending_email", Some(json!("new@example.com")), false),
        ]
    );
    assert_eq!(entries.len(), 3, "created, asked for, moved: {entries:?}");
    // The security log shows the move too, once, as one the owner confirmed through the link.
    let logged = SecurityEvent::query()
        .filter(SecurityEvent::user_id.eq(anna.id))
        .filter(SecurityEvent::kind.eq(Kind::AddressConfirmed))
        .get()
        .await?;
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(logged[0].by_user_id, None);

    for email in ["anna@example.com", "new@example.com"] {
        app.put("/reset-password")
            .json(json!({
                "token": token,
                "email": email,
                "password": "an entirely new password",
                "password_confirmation": "an entirely new password",
            }))
            .await
            .assert_status(422);
    }

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn only_the_newest_untouched_link_of_the_same_account_works(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    let bob = create!(User::factory() { email: "bob@example.com" }).await?;
    ask(&app, &anna, "erst@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let first = link(&mail).expect("a first link");
    app.travel(61.seconds());
    ask(&app, &anna, "dann@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let second = link(&mail).expect("a second link");
    let anna = fresh(&anna).await?;

    let tampered = second.replace("dann%40example.com", "erst%40example.com");
    let unsigned = second.split("&expires").next().expect("a path").to_owned();
    for url in [&first, &tampered, &unsigned] {
        app.get(url)
            .acting_as(&anna)
            .await
            .assert_inertia()
            .component("profile/EmailLinkInvalid");
    }
    app.put(&first).acting_as(&anna).await.assert_invalid(&["email"]);
    app.put(&tampered).acting_as(&anna).await.assert_redirect_to(&tampered);

    // Another account signed in can't use it.
    app.get(&second)
        .acting_as(&bob)
        .await
        .assert_inertia()
        .component("profile/EmailLinkInvalid");
    app.put(&second).acting_as(&bob).await.assert_redirect_to(&second);

    app.travel(61.minutes());
    app.get(&second)
        .acting_as(&anna)
        .await
        .assert_inertia()
        .component("profile/EmailLinkInvalid");
    // Expired while its page stood open, the click lands on the page that says so.
    app.put(&second)
        .acting_as(&anna)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("profile/EmailLinkInvalid");

    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "email": "anna@example.com", "pending_email": "dann@example.com" }),
    )
    .await;
    app.assert_database_has("users", json!({ "id": bob.id, "email": "bob@example.com" }))
        .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn an_address_someone_took_meanwhile_stays_theirs(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let url = link(&mail).expect("a link");
    let taker = create!(User::factory() { email: "new@example.com" }).await?;

    app.put(&url)
        .acting_as(&fresh(&anna).await?)
        .await
        .assert_invalid_messages(&[("email", "Diese Adresse gehört schon zu einem anderen Konto.")]);

    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "email": "anna@example.com", "pending_email": "new@example.com" }),
    )
    .await;
    app.assert_database_has("users", json!({ "id": taker.id, "email": "new@example.com" }))
        .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_link_goes_again_and_the_change_can_be_discarded(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;

    app.post(route!(pending_email::store)?)
        .acting_as(&anna)
        .await
        .assert_invalid(&["pending_email"]);

    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let anna = fresh(&anna).await?;

    // Right after asking, a second email waits a minute.
    app.post(route!(pending_email::store)?)
        .acting_as(&anna)
        .await
        .assert_invalid(&["pending_email"]);
    app.travel(61.seconds());
    let sent = app
        .post(route!(pending_email::store)?)
        .acting_as(&anna)
        .from(&route!(profile::edit)?)
        .await;
    sent.assert_redirect_to(route!(profile::edit)?);
    assert_eq!(
        flashed(&sent, "toast"),
        Some(json!({ "type": "success", "message": "A new link went to the new address." }))
    );
    mail.assert_queued_times::<ConfirmNewEmail>(2);
    mail.assert_queued_times::<EmailChangeRequested>(1);
    let url = link(&mail).expect("a link");

    let discarded = app
        .delete(route!(pending_email::destroy)?)
        .acting_as(&anna)
        .from(&route!(profile::edit)?)
        .await;
    assert_eq!(
        flashed(&discarded, "toast"),
        Some(json!({ "type": "success", "message": "Change discarded. The current address stays." }))
    );
    let anna = fresh(&anna).await?;
    assert_eq!(anna.pending_email, None);

    app.put(&url).acting_as(&anna).await.assert_invalid(&["email"]);
    assert_eq!(fresh(&anna).await?.email, "anna@example.com");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn an_address_the_administrator_sets_ends_the_wait(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let anna = anna().await?;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let url = link(&mail).expect("a link");

    // Saving without a new address leaves the wait alone.
    app.put(route!(users::update, &anna)?)
        .acting_as(&admin)
        .form([("name", "Anna"), ("email", "anna@example.com"), ("is_active", "1")])
        .await
        .assert_redirect();
    assert_eq!(fresh(&anna).await?.pending_email.as_deref(), Some("new@example.com"));

    app.put(route!(users::update, &anna)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([("name", "Anna"), ("email", "anders@example.com"), ("is_active", "1")])
        .await
        .assert_redirect();
    let anna = fresh(&anna).await?;
    assert_eq!(anna.email, "anders@example.com");
    assert_eq!(anna.pending_email, None);

    app.put(&url).acting_as(&anna).await.assert_invalid(&["email"]);
    assert_eq!(fresh(&anna).await?.email, "anders@example.com");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_emails_speak_the_language_of_the_account(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let mut anna = anna().await?;
    update!(anna {
        locale: Some(StoredLocale::stored("en"))
    })
    .await?;

    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();

    assert_eq!(
        mail.queued::<ConfirmNewEmail>()[0].subject(),
        "Confirm your new address"
    );
    let notice = &mail.queued::<EmailChangeRequested>()[0];
    assert_eq!(notice.subject(), "Your address is about to change");
    assert!(
        notice
            .text()
            .is_some_and(|text| text.contains("discard the change in your profile"))
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn asking_and_confirming_stay_within_their_query_budget(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    // The first request stores the defaults of switches nobody saved yet, which production did long ago.
    app.get(route!(profile::edit)?).acting_as(&anna).await.assert_ok();
    let browser = common::with_sudo(&app, &anna, PASSWORD).await;
    let queries = app::testing::count_queries();

    app.put(route!(profile::update)?)
        .with_cookies_from(&browser)
        .acting_as(&anna)
        .form([("name", "Anna"), ("email", "new@example.com")])
        .await
        .assert_redirect();
    let asked = queries.swap(0, Ordering::SeqCst);
    let url = link(&mail).expect("a link");
    let anna = fresh(&anna).await?;
    queries.store(0, Ordering::SeqCst);
    app.get(&url).acting_as(&anna).await.assert_ok();
    let shown = queries.swap(0, Ordering::SeqCst);
    app.put(&url).acting_as(&anna).await.assert_redirect();
    let confirmed = queries.load(Ordering::SeqCst);

    // Two of them begin and end the transaction that keeps the change and its entry in the audit log together.
    assert!(asked <= 7 + SESSION_READ + SESSION_WRITE, "ask took {asked} queries");
    // One each asks whether everyone has to use a second factor, as on every page of an account without one.
    assert!(shown <= 6, "show took {shown} queries");
    // The eighth writes the move into the security log.
    assert!(confirmed <= 8 + SESSION_READ, "confirm took {confirmed} queries");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_link_stays_with_the_account_that_asked(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    let bob = create!(User::factory() { email: "bob@example.com", password: PASSWORD }).await?;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let annas = link(&mail).expect("a link");
    // Two accounts may wait for the same address; only the mailbox's link of the one that asked counts.
    ask(&app, &bob, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let bob = fresh(&bob).await?;

    app.get(&annas)
        .acting_as(&bob)
        .await
        .assert_inertia()
        .component("profile/EmailLinkInvalid");
    app.put(&annas).acting_as(&bob).await.assert_redirect_to(&annas);

    app.assert_database_has(
        "users",
        json!({ "id": bob.id, "email": "bob@example.com", "pending_email": "new@example.com" }),
    )
    .await;
    app.assert_database_has(
        "users",
        json!({ "id": anna.id, "email": "anna@example.com", "pending_email": "new@example.com" }),
    )
    .await;

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn changing_the_address_right_away_ends_the_wait(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let url = link(&mail).expect("a link");
    Methods::current()
        .await?
        .with_email_verification(false)
        .save_without_sudo()
        .await?;

    ask(&app, &fresh(&anna).await?, "sofort@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let anna = fresh(&anna).await?;
    assert_eq!(anna.email, "sofort@example.com");
    assert_eq!(anna.pending_email, None);

    app.put(&url).acting_as(&anna).await.assert_invalid(&["email"]);
    assert_eq!(fresh(&anna).await?.email, "sofort@example.com");

    Ok(())
}

/// Moved right away, without a link, the account's old address hears of it while mail works, and its security log
/// shows the move either way: a stolen session with the password moves no account unseen.
#[laravel::test(app = app::testing::working)]
async fn an_address_changed_right_away_is_told_to_the_old_one_and_logged(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();

    for (locale, old, new, says) in [
        (
            "de",
            "anna@example.com",
            "new@example.org",
            "Die Anmeldeadresse deines Kontos bei",
        ),
        (
            "en",
            "ada@example.com",
            "ada@example.org",
            "The sign-in address of your",
        ),
    ] {
        let owner =
            create!(User::factory() { email: old, password: PASSWORD, locale: StoredLocale::stored(locale) }).await?;

        ask(&app, &owner, new, Some(PASSWORD)).await.assert_redirect();

        assert_eq!(fresh(&owner).await?.email, new);
        let notices: Vec<_> = mail
            .queued::<AddressMoved>()
            .into_iter()
            .filter(|queued| queued.has_to(old))
            .collect();
        assert_eq!(notices.len(), 1, "{locale}");
        let text = notices[0].text().unwrap_or_default();
        assert!(text.contains(says), "{locale}: {text}");
        assert!(!text.contains(new), "{locale}: {text}");
        let logged = SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(owner.id))
            .filter(SecurityEvent::kind.eq(Kind::AddressChanged))
            .first_or_fail()
            .await?;
        assert_eq!(logged.by_user_id, None, "{locale}: the owner moved it");
    }

    Ok(())
}

/// Moved right away, the account costs as many queries as asking for a link does.
#[laravel::test(app = app::testing::working)]
async fn changing_the_address_right_away_stays_within_its_query_budget(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let anna = anna().await?;
    app.get(route!(profile::edit)?).acting_as(&anna).await.assert_ok();
    let browser = common::with_sudo(&app, &anna, PASSWORD).await;
    let queries = app::testing::count_queries();

    app.put(route!(profile::update)?)
        .with_cookies_from(&browser)
        .acting_as(&anna)
        .form([("name", "Anna"), ("email", "new@example.com")])
        .await
        .assert_redirect();
    let changed = queries.load(Ordering::SeqCst);

    assert_eq!(fresh(&anna).await?.email, "new@example.com");
    assert_eq!(
        changed,
        8 + SESSION_READ + SESSION_WRITE,
        "changing right away took {changed} queries"
    );

    Ok(())
}

/// A move whose security log entry can't be written doesn't happen: right away or through the link, the account keeps
/// its address, its log and its audit trail stay as they were, and the old address hears of nothing.
#[laravel::test(app = app::testing::working)]
async fn a_move_the_security_log_cannot_record_does_not_happen(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    let reader = create!(User::factory().super_admin() { name: "Rita" }).await?;
    let browser = common::with_sudo(&app, &anna, PASSWORD).await;
    refuse_security_log_entries().await?;

    let right_away = app
        .put(route!(profile::update)?)
        .with_cookies_from(&browser)
        .acting_as(&anna)
        .form([("name", "Anna"), ("email", "new@example.com")])
        .await;

    assert!(right_away.status().is_server_error(), "{}", right_away.status());
    let kept = fresh(&anna).await?;
    assert_eq!((kept.email.as_str(), kept.pending_email), ("anna@example.com", None));
    mail.assert_queued_times::<AddressMoved>(0);
    assert_eq!(logged_moves(&anna).await?, 0);
    assert!(
        audit_trail(&reader, "user", anna.id)
            .await?
            .iter()
            .all(|entry| entry.action != "updated")
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_confirmation_the_security_log_cannot_record_moves_nothing(app: Application) -> laravel::Result<()> {
    verification_on().await?;
    let mail = mail::fake();
    let anna = anna().await?;
    let reader = create!(User::factory().super_admin() { name: "Rita" }).await?;
    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();
    let url = link(&mail).expect("a link");
    let anna = fresh(&anna).await?;
    let audited = audit_trail(&reader, "user", anna.id).await?.len();
    refuse_security_log_entries().await?;

    let confirmed = app.put(&url).acting_as(&anna).await;

    assert!(confirmed.status().is_server_error(), "{}", confirmed.status());
    let kept = fresh(&anna).await?;
    assert_eq!(
        (
            kept.email.as_str(),
            kept.pending_email.as_deref(),
            kept.email_verified_at.is_some()
        ),
        (
            "anna@example.com",
            Some("new@example.com"),
            anna.email_verified_at.is_some()
        )
    );
    assert_eq!(logged_moves(&anna).await?, 0);
    assert_eq!(audit_trail(&reader, "user", anna.id).await?.len(), audited);

    Ok(())
}

/// How many moves of `user`'s address their security log shows.
async fn logged_moves(user: &User) -> laravel::Result<usize> {
    Ok(SecurityEvent::query()
        .filter(SecurityEvent::user_id.eq(user.id))
        .filter(SecurityEvent::kind.is_in([Kind::AddressChanged, Kind::AddressConfirmed]))
        .get()
        .await?
        .len())
}

#[laravel::test(app = app::testing::working)]
async fn without_working_mail_the_move_is_logged_and_nothing_is_sent(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let anna = anna().await?;

    ask(&app, &anna, "new@example.com", None)
        .await
        .assert_invalid(&["email"]);
    assert_eq!(fresh(&anna).await?.email, "anna@example.com");

    ask(&app, &anna, "new@example.com", Some(PASSWORD))
        .await
        .assert_redirect();

    assert_eq!(fresh(&anna).await?.email, "new@example.com");
    mail.assert_queued_times::<AddressMoved>(0);
    assert!(
        SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(anna.id))
            .filter(SecurityEvent::kind.eq(Kind::AddressChanged))
            .exists()
            .await?
    );

    Ok(())
}
