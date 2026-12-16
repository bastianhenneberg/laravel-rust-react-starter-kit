//! The first super admin of a new installation, created at the console with the link to their first password.

use std::time::Duration;

mod common;

use app::actions::users::FIRST_SUPER_ADMIN_LOCK;
use app::models::{AccountState, StoredLocale, User};
use app::testing::{audit_trail, with_second_factor};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::testing::{TestCommandResult, TestResponse};
use laravel_rust_audit::Actor;

const PASSWORD: &str = "a long enough first password";

async fn create_super_admin(app: &Application, email: &str, name: &str) -> TestCommandResult {
    app.command_args(["users:create", email, "--name", name]).await
}

/// The token and the address in the fragment of the link the command printed.
fn printed_link(ran: &TestCommandResult) -> (String, String) {
    let link = ran
        .output()
        .split_whitespace()
        .find(|word| word.starts_with("http"))
        .unwrap_or_default();
    let (page, fragment) = link.split_once('#').unwrap_or_default();
    assert_eq!(page, "http://localhost/reset-password", "{link}");
    let value = |name: &str| {
        fragment
            .split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
            .map_or_default(|value| value.replace("%40", "@"))
    };

    (value("token"), value("email"))
}

async fn choose_password(app: &Application, (token, email): &(String, String)) -> TestResponse {
    app.put("/reset-password")
        .json(json!({ "token": token, "email": email, "password": PASSWORD, "password_confirmation": PASSWORD }))
        .await
}

async fn accounts() -> laravel::Result<u64> {
    User::query().count().await
}

#[laravel::test(app = app::testing::in_german)]
async fn creates_the_first_super_admin_who_waits_for_their_password(app: Application) -> laravel::Result<()> {
    let ran = create_super_admin(&app, "Ada@Example.com", "Ada Lovelace").await;

    ran.assert_successful()
        .assert_error_output_contains("ada@example.com ist Super-Admin.")
        .assert_error_output_contains("innerhalb von 60 Minuten")
        .assert_error_output_contains("authentication:first-password-link ada@example.com");
    let (token, email) = printed_link(&ran);
    assert_eq!(email, "ada@example.com");
    assert!(token.len() >= 32, "{token}");
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(ada.name, "Ada Lovelace");
    assert!(ada.is_super_admin && ada.is_active);
    assert_eq!(ada.account_state(), AccountState::AwaitingPassword);
    assert!(ada.password.as_str().starts_with('!'), "nobody knows a password yet");
    assert_eq!(
        ada.mail_locale.as_ref().map(StoredLocale::as_str),
        Some("de"),
        "mails in the installation's language"
    );
    assert_eq!(accounts().await?, 1);

    Ok(())
}

#[laravel::test]
async fn speaks_the_installations_language(app: Application) -> laravel::Result<()> {
    create_super_admin(&app, "ada@example.com", "Ada")
        .await
        .assert_successful()
        .assert_error_output_contains("ada@example.com is super admin.")
        .assert_error_output_contains("within 60 minutes");
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(ada.mail_locale.as_ref().map(StoredLocale::as_str), Some("en"));
    create_super_admin(&app, "bob@example.com", "Bob")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains(
            "The super admin ada@example.com still awaits their first password: \
             `authentication:first-password-link ada@example.com` makes a new link.",
        );

    let root = User::factory().super_admin().create().await?;
    with_second_factor(&root).await?;
    create_super_admin(&app, "bob@example.com", "Bob")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("There is a super admin already: create further accounts in the browser.");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn the_link_chooses_the_password_once(app: Application) -> laravel::Result<()> {
    let link = printed_link(&create_super_admin(&app, "ada@example.com", "Ada").await);

    choose_password(&app, &link).await.assert_no_content();
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(ada.account_state(), AccountState::Active);
    app.post("/login")
        .json(json!({ "email": "ada@example.com", "password": PASSWORD }))
        .await
        .assert_no_content();

    choose_password(&app, &link)
        .await
        .assert_invalid_messages(&[("email", "Dieser Link zum Wählen eines neuen Passworts gilt nicht mehr.")]);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn refuses_while_an_active_super_admin_exists(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    with_second_factor(&root).await?;

    create_super_admin(&app, "ada@example.com", "Ada")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Es gibt schon einen Super-Admin: Weitere Konten werden im Browser angelegt.")
        .assert_output_missing("http");
    assert_eq!(accounts().await?, 1);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn says_so_before_asking_anything_while_a_super_admin_exists(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    with_second_factor(&root).await?;

    app.command("users:create")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Es gibt schon einen Super-Admin: Weitere Konten werden im Browser angelegt.");
    assert_eq!(accounts().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_super_admin_who_was_switched_off_lets_a_new_one_in(app: Application) -> laravel::Result<()> {
    create!(User::factory().super_admin() { is_active: false }).await?;
    User::factory().create().await?;

    create_super_admin(&app, "ada@example.com", "Ada")
        .await
        .assert_successful();
    assert_eq!(accounts().await?, 3);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn refuses_an_address_another_account_uses(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "ada@example.com" }).await?;

    create_super_admin(&app, "ADA@example.com", "Ada")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Ein anderes Konto nutzt diese E-Mail-Adresse schon.");
    assert_eq!(accounts().await?, 1);
    assert!(
        !User::query()
            .filter(User::email.eq("ada@example.com"))
            .first_or_fail()
            .await?
            .is_super_admin
    );

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn refuses_what_is_no_address_or_no_name(app: Application) -> laravel::Result<()> {
    create_super_admin(&app, "not-an-address", "Ada")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Das Feld E-Mail-Adresse muss eine gültige E-Mail-Adresse sein.");
    create_super_admin(&app, "ada@example.com", "")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Das Feld Name ist erforderlich.");
    create_super_admin(&app, "ada@example.com", "Ada\u{202E}ecalevoL")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Das Feld Name darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.");
    assert_eq!(accounts().await?, 0);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn names_the_new_link_while_the_super_admin_still_awaits_their_password(app: Application) -> laravel::Result<()> {
    create_super_admin(&app, "ada@example.com", "Ada")
        .await
        .assert_successful();

    create_super_admin(&app, "bob@example.com", "Bob")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains(
            "Der Super-Admin ada@example.com wartet noch auf sein erstes Passwort: \
             `authentication:first-password-link ada@example.com` erstellt einen neuen Link.",
        );
    assert_eq!(accounts().await?, 1);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn asks_for_what_it_is_not_given(app: Application) -> laravel::Result<()> {
    app.command("users:create")
        .expects_question("Wie lautet die E-Mail-Adresse des Super-Admins?", "ada@example.com")
        .expects_question("Wie heißt die Person?", "Ada")
        .await
        .assert_successful();

    assert!(
        User::query()
            .filter(User::email.eq("ada@example.com"))
            .first_or_fail()
            .await?
            .is_super_admin
    );

    Ok(())
}

#[laravel::test]
async fn without_anyone_to_ask_it_creates_nobody(app: Application) -> laravel::Result<()> {
    app.command_args(["users:create", "ada@example.com", "--no-interaction"])
        .await
        .assert_failed();

    assert_eq!(accounts().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_audit_log_names_the_console(app: Application) -> laravel::Result<()> {
    create_super_admin(&app, "ada@example.com", "Ada")
        .await
        .assert_successful();
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;

    let entries = audit_trail(&ada, "user", ada.id).await?;
    let actions: Vec<&str> = entries.iter().map(|entry| entry.action.as_str()).collect();
    assert_eq!(actions, ["sign_in.first_password_link_shown", "created"], "{entries:?}");
    assert!(
        entries.iter().all(
            |entry| matches!(&entry.actor, Actor::Console { command: Some(command), .. } if command == "users:create")
        ),
        "{entries:?}"
    );
    let created = &entries[1];
    let change = |field: &str| created.changes.iter().find(|change| change.field == field);
    assert_eq!(
        change("is_super_admin").and_then(|change| change.new.clone()),
        Some(json!(true))
    );
    assert_ne!(
        change("password").and_then(|change| change.new.clone()),
        Some(json!(ada.password.as_str())),
        "the password stays masked"
    );

    Ok(())
}

/// Two `users:create` at once make one super admin: while another run holds the lock, this one waits before it looks
/// for a super admin, and goes on once the lock is free.
#[laravel::test]
async fn a_second_run_waits_until_the_first_is_done(app: Application) -> laravel::Result<()> {
    let other = app::testing::in_production_on_this_database().await?;
    let (held, holding) = tokio::sync::oneshot::channel();
    let (release, released) = tokio::sync::oneshot::channel::<()>();
    let first = tokio::spawn(async move {
        other
            .scope(async || {
                db::transaction(async |_| {
                    db::query!("SELECT pg_advisory_xact_lock({FIRST_SUPER_ADMIN_LOCK})")
                        .statement()
                        .await?;
                    let _ = held.send(());
                    let _ = released.await;
                    Ok(())
                })
                .await
            })
            .await
    });
    holding
        .await
        .map_err(|closed| laravel::Error::msg(closed.to_string()))?;

    let mut second = Box::pin(create_super_admin(&app, "ada@example.com", "Ada"));
    assert!(
        tokio::time::timeout(Duration::from_millis(500), &mut second)
            .await
            .is_err(),
        "the second run went on while the first held the lock"
    );

    let _ = release.send(());
    first
        .await
        .map_err(|failed| laravel::Error::msg(failed.to_string()))??;
    second.await.assert_successful();
    assert_eq!(accounts().await?, 1);

    Ok(())
}

/// Choosing the first password through the link confirms the address too: the log keeps both as one change of the
/// account, not a change of the password and another of the address.
#[laravel::test]
async fn the_first_password_and_the_confirmed_address_are_one_entry(app: Application) -> laravel::Result<()> {
    let ran = create_super_admin(&app, "ada@example.com", "Ada").await;
    choose_password(&app, &printed_link(&ran)).await.assert_no_content();
    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;

    let entries = audit_trail(&ada, "user", ada.id).await?;
    let updates: Vec<Vec<&str>> = entries
        .iter()
        .filter(|entry| entry.action == "updated")
        .map(|entry| entry.changes.iter().map(|change| change.field.as_str()).collect())
        .collect();

    assert!(ada.email_verified_at.is_some());
    assert_eq!(updates, [["email_verified_at", "password"]], "{entries:?}");

    Ok(())
}

/// Only the first password confirms the address: an unconfirmed account that changes a password of its own choice
/// has proven nothing of its mailbox.
#[laravel::test]
async fn a_new_password_in_place_of_a_chosen_one_confirms_no_address(app: Application) -> laravel::Result<()> {
    let carla = create!(User::factory() { name: "Carla", email_verified_at: None }).await?;

    app.put("/profile/password")
        .with_cookies_from(&common::with_sudo(&app, &carla, "password").await)
        .acting_as(&carla)
        .json(json!({ "password": "a new and long password", "password_confirmation": "a new and long password" }))
        .await
        .assert_no_content();

    let changed = User::find_or_fail(carla.id).await?;
    assert_ne!(
        changed.password.as_str(),
        carla.password.as_str(),
        "the password changed"
    );
    assert_eq!(changed.email_verified_at, None);

    Ok(())
}
