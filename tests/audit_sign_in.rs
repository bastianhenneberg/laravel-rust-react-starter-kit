//! What the sign-in package changes for other accounts or the whole installation, in the audit log: the sign-in
//! settings, a second factor reset by a manager or the console, sessions ended from the console, and the links to a
//! first password. Each leaves one entry naming who acted, in the browser, through an MCP token or at the console; a
//! refused one leaves none, and one's own sign-in leaves none at all. No secret, code or link is written down.

mod common;

#[cfg(feature = "mcp")]
use app::features::MailStatus;
#[cfg(feature = "mcp")]
use app::mail::SetPassword;
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
use app::testing::{audit_trail, with_passkey, with_second_factor};
#[cfg(feature = "mcp")]
use app::testing::{mcp, mcp_call, mcp_token};
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_audit::{Actor, AuditEntry, FieldChange};
use laravel_rust_authentication::Methods;
use serde_json::Value;

async fn super_admin() -> laravel::Result<User> {
    create!(
        User::factory()
            .super_admin()
            .with_permissions([
                #[cfg(feature = "mcp")]
                USE_MCP,
            ])
            .with_second_factor() { name: "Sam", locale: StoredLocale::stored("en") }
    )
    .await
}

/// Who looks after users, in the browser and through MCP.
async fn manager() -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([
                #[cfg(feature = "mcp")]
                USE_MCP,
                MANAGE_USERS,
            ])
            .with_second_factor() { name: "Ada", email: "ada@example.com" }
    )
    .await
}

fn changes(entry: &AuditEntry) -> Vec<(&str, Option<&Value>, Option<&Value>)> {
    entry
        .changes
        .iter()
        .map(|FieldChange { field, old, new, .. }| (field.as_str(), old.as_ref(), new.as_ref()))
        .collect()
}

fn is_account(actor: &Actor, user: &User) -> bool {
    matches!(actor, Actor::Account { id, .. } if *id == user.id)
}

#[cfg(feature = "mcp")]
fn is_token_of(actor: &Actor, user: &User) -> bool {
    matches!(actor, Actor::Token { id, .. } if *id == user.id)
}

fn is_console(actor: &Actor) -> bool {
    matches!(actor, Actor::Console { .. })
}

/// The entries of the sign-in package's actions about one record, newest first: an account's own `created` stays out.
async fn sign_in_trail(reader: &User, kind: &str, key: impl std::fmt::Display) -> laravel::Result<Vec<AuditEntry>> {
    Ok(audit_trail(reader, kind, key)
        .await?
        .into_iter()
        .filter(|entry| entry.action.starts_with("sign_in."))
        .collect())
}

/// Signs `email` in with the factories' password, on a device of its own: one more session in the database.
async fn signed_in(app: &Application, email: &str) {
    app.post("/login")
        .json(json!({ "email": email, "password": "password" }))
        .await
        .assert_no_content();
}

/// The entries of the sign-in package's actions, oldest first.
async fn sign_in_entries() -> laravel::Result<Vec<(String, String)>> {
    db::table("audit_entries")
        .select(["action", "subject_type"])
        .filter(db::col("action").like("sign_in.%"))
        .order_by(db::col("id").asc())
        .get::<(String, String)>()
        .await
}

/// Everything the log keeps of the changes and the context, as one text to search.
async fn everything_written() -> laravel::Result<String> {
    let rows: Vec<(Value, Option<Value>)> = db::table("audit_entries").select(["changes", "context"]).get().await?;

    Ok(rows
        .iter()
        .map(|(changes, context)| format!("{changes} {context:?}"))
        .collect::<Vec<_>>()
        .join("\n"))
}

async fn settings_as_sent(app: &Application) -> laravel::Result<Value> {
    Ok(serde_json::to_value(app.scope(Methods::current).await?)?)
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working_in_german)]
async fn the_sign_in_settings_are_written_down_from_the_page_and_through_mcp(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    // Owners and super admins are mailed, which is not what this is about.
    let _mail = mail::fake();
    let sam = super_admin().await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
    let mut opened = settings_as_sent(&app).await?;
    opened["registration"] = json!(true);
    opened["password_reset"] = json!(false);
    opened["magic_link"] = json!("with_second_factor");
    let sudo = common::with_sudo(&app, &sam, "password").await;

    app.put("/super-admin/authentication")
        .with_cookies_from(&sudo)
        .acting_as(&sam)
        .json(opened.clone())
        .await
        .assert_no_content();
    // The same again changes nothing, and writes nothing.
    app.put("/super-admin/authentication")
        .with_cookies_from(&sudo)
        .acting_as(&sam)
        .json(opened)
        .await
        .assert_no_content();
    let stricter = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "two_factor": "required", "magic_link_minutes": 5 }),
    )
    .await;
    assert_ne!(stricter["isError"], json!(true), "{stricter}");
    // ...and a token can't open a setting, so nothing is written either.
    let opening = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "new_device_mail": false }),
    )
    .await;
    assert_eq!(opening["isError"], json!(true), "{opening}");

    let entries = audit_trail(&sam, "feature", "authentication").await?;
    let [by_token, by_page] = entries.as_slice() else {
        panic!("{entries:?}");
    };
    assert_eq!(
        (by_page.action.as_str(), by_page.subject.label.as_str()),
        ("sign_in.settings_changed", "Anmeldung")
    );
    assert!(is_account(&by_page.actor, &sam), "{:?}", by_page.actor);
    assert_eq!(
        changes(by_page),
        [
            ("registration", Some(&json!(false)), Some(&json!(true))),
            ("email_verification", Some(&json!(false)), Some(&json!(true))),
            ("reset_by_mail", Some(&json!(true)), Some(&json!(false))),
            ("magic_link", Some(&json!("off")), Some(&json!("with_second_factor"))),
        ]
    );
    assert!(is_token_of(&by_token.actor, &sam), "{:?}", by_token.actor);
    assert_eq!(
        changes(by_token),
        [
            ("two_factor", Some(&json!("optional")), Some(&json!("required"))),
            ("magic_link_minutes", Some(&json!(10)), Some(&json!(5))),
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_refused_change_of_the_sign_in_settings_writes_nothing(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    let ada = manager().await?;
    let mut opened = settings_as_sent(&app).await?;
    opened["registration"] = json!(true);
    let mut invalid = settings_as_sent(&app).await?;
    invalid["magic_link_minutes"] = json!(99);

    // Guests and accounts that aren't super admins find no such page.
    app.put("/super-admin/authentication")
        .json(opened.clone())
        .await
        .assert_not_found();
    app.put("/super-admin/authentication")
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(opened.clone())
        .await
        .assert_not_found();
    app.put("/super-admin/authentication")
        .acting_as(&sam)
        .json(opened)
        .await
        .assert_status(423);
    app.put("/super-admin/authentication")
        .with_cookies_from(&common::with_sudo(&app, &sam, "password").await)
        .acting_as(&sam)
        .json(invalid)
        .await
        .assert_unprocessable();

    assert_eq!(sign_in_entries().await?, []);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_second_factor_reset_by_a_manager_or_the_console_is_written_down_on_the_account(
    app: Application,
) -> laravel::Result<()> {
    // Owners and super admins are mailed, which is not what this is about.
    let _mail = mail::fake();
    let sam = super_admin().await?;
    let ada = manager().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    // Signed in on one device before the second factor, which the reset ends with it.
    signed_in(&app, "bob@example.com").await;
    with_second_factor(&bob).await?;
    with_passkey(&bob, "Laptop").await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    with_passkey(&carl, "Phone").await?;
    let sudo = common::with_sudo(&app, &ada, "password").await;

    app.delete(format!("/administration/users/{}/two-factor", bob.id))
        .with_cookies_from(&sudo)
        .acting_as(&ada)
        .json(json!({}))
        .await
        .assert_no_content();
    app.command("authentication:reset-two-factor carl@example.com")
        .await
        .assert_successful();

    let [reset] = sign_in_trail(&sam, "user", bob.id)
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    assert_eq!(reset.action, "sign_in.second_factor_reset");
    assert!(is_account(&reset.actor, &ada), "{:?}", reset.actor);
    assert_eq!(
        changes(&reset),
        [
            ("authenticator_app", Some(&json!(true)), Some(&json!(false))),
            ("passkeys", Some(&json!(["Laptop"])), None),
        ]
    );
    assert_eq!(reset.context.get("ended_sessions"), Some(&json!(1)));
    let [by_console] = sign_in_trail(&sam, "user", carl.id)
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    assert!(is_console(&by_console.actor), "{:?}", by_console.actor);
    assert_eq!(changes(&by_console), [("passkeys", Some(&json!(["Phone"])), None)]);
    assert_eq!(by_console.context.get("ended_sessions"), Some(&json!(0)));
    let written = everything_written().await?;
    assert!(!written.contains("JBSWY3DP"), "{written}");
    assert!(!written.contains("cred_id"), "{written}");

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn a_refused_reset_writes_nothing(app: Application) -> laravel::Result<()> {
    let ada = manager().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    with_second_factor(&bob).await?;
    let carl = create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    let mallory = create!(User::factory() { name: "Mallory", email: "mallory@example.com" }).await?;
    let path = format!("/administration/users/{}/two-factor", bob.id);

    app.delete(&path).json(json!({})).await.assert_unauthorized();
    app.delete(&path)
        .with_cookies_from(&common::with_sudo(&app, &mallory, "password").await)
        .acting_as(&mallory)
        .json(json!({}))
        .await
        .assert_not_found();
    app.delete(&path)
        .acting_as(&ada)
        .json(json!({}))
        .await
        .assert_status(423);
    // Carl has no second factor to reset.
    app.delete(format!("/administration/users/{}/two-factor", carl.id))
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .json(json!({}))
        .await
        .assert_unprocessable();
    app.command("authentication:reset-two-factor carl@example.com")
        .await
        .assert_failed();

    assert_eq!(sign_in_entries().await?, []);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions_in_german)]
async fn sessions_ended_at_the_console_are_written_down(app: Application) -> laravel::Result<()> {
    // A sign-in on a new device mails its owner, which is not what this is about.
    let _mail = mail::fake();
    let sam = super_admin().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    create!(User::factory() { name: "Carl", email: "carl@example.com" }).await?;
    // Bob on two devices: those two end with his; Carl's one ends with everyone's.
    signed_in(&app, "bob@example.com").await;
    signed_in(&app, "bob@example.com").await;
    signed_in(&app, "carl@example.com").await;

    app.command("authentication:end-sessions bob@example.com")
        .await
        .assert_successful();
    app.command("authentication:end-sessions --all")
        .await
        .assert_successful();
    app.command("authentication:end-sessions nobody@example.com")
        .await
        .assert_failed();

    let [of_bob] = sign_in_trail(&sam, "user", bob.id)
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    assert_eq!(of_bob.action, "sign_in.sessions_ended");
    assert!(is_console(&of_bob.actor), "{:?}", of_bob.actor);
    assert_eq!(of_bob.context.get("ended_sessions"), Some(&json!(2)));
    let [of_everyone] = sign_in_trail(&sam, "feature", "authentication")
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    assert_eq!(of_everyone.action, "sign_in.sessions_ended");
    assert!(is_console(&of_everyone.actor), "{:?}", of_everyone.actor);
    assert_eq!(of_everyone.context.get("ended_sessions"), Some(&json!(1)));
    // A command has no request's language, and still names the sign-in in the installation's language.
    assert_eq!(of_everyone.subject.label, "Anmeldung");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn the_links_to_a_first_password_are_written_down_without_the_link(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let sam = super_admin().await?;
    let ada = manager().await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let newcomer = create!(User::factory().unverified() { name: "New", email: "new@example.com" }).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;

    app.post(format!("/administration/users/{}/password-link", newcomer.id))
        .with_cookies_from(&common::with_sudo(&app, &ada, "password").await)
        .acting_as(&ada)
        .await
        .assert_redirect();
    // One link in fifteen minutes, so the next one waits until they have passed.
    app.travel(16.minutes());
    let sent = mcp_call(&app, &token, "users_password_link_send", json!({ "user": newcomer.id })).await;
    assert_ne!(sent["isError"], json!(true), "{sent}");
    let shown = app.command("authentication:first-password-link new@example.com").await;
    shown.assert_successful();
    // ...and none for an account that has its password.
    let refused = mcp_call(&app, &token, "users_password_link_send", json!({ "user": bob.id })).await;
    assert_eq!(refused["isError"], json!(true), "{refused}");

    let entries = audit_trail(&sam, "user", newcomer.id).await?;
    let actions: Vec<&str> = entries.iter().map(|entry| entry.action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "sign_in.first_password_link_shown",
            "sign_in.first_password_link_sent",
            "sign_in.first_password_link_sent",
            "created",
        ]
    );
    assert!(is_console(&entries[0].actor), "{:?}", entries[0].actor);
    assert!(is_token_of(&entries[1].actor, &ada), "{:?}", entries[1].actor);
    assert!(is_account(&entries[2].actor, &ada), "{:?}", entries[2].actor);
    assert!(
        entries[..3]
            .iter()
            .all(|entry| entry.changes.is_empty() && entry.context.is_empty())
    );
    assert_eq!(audit_trail(&sam, "user", bob.id).await?.len(), 1);
    let written = everything_written().await?;
    let mailed = mail.queued::<SetPassword>();
    assert_eq!(mailed.len(), 2);
    for url in mailed
        .iter()
        .map(|queued| queued.mailable().url.clone())
        .chain([shown.output().to_owned()])
    {
        let token = url
            .split("token=")
            .nth(1)
            .and_then(|rest| rest.split('&').next())
            .unwrap_or_default();
        assert!(token.len() >= 32, "{url}");
        assert!(!written.contains(token), "{written}");
    }

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn ones_own_sign_in_is_not_written_down(app: Application) -> laravel::Result<()> {
    // Owners and super admins are mailed, which is not what this is about.
    let _mail = mail::fake();
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    with_second_factor(&bob).await?;
    let sudo = common::with_sudo(&app, &bob, "password").await;

    #[cfg(feature = "passkeys")]
    {
        let passkey = with_passkey(&bob, "Laptop").await?;
        app.delete(format!("/profile/passkeys/{passkey}"))
            .with_cookies_from(&sudo)
            .acting_as(&bob)
            .json(json!({}))
            .await
            .assert_no_content()
    };
    app.delete("/profile/two-factor")
        .with_cookies_from(&sudo)
        .acting_as(&bob)
        .json(json!({}))
        .await
        .assert_no_content();
    app.post("/logout")
        .with_cookies_from(&sudo)
        .acting_as(&bob)
        .json(json!({}))
        .await
        .assert_no_content();

    assert_eq!(sign_in_entries().await?, []);

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn the_entries_read_in_each_readers_language(app: Application) -> laravel::Result<()> {
    // Owners and super admins are mailed, which is not what this is about.
    let _mail = mail::fake();
    let sam = super_admin().await?;
    let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
    let stricter = mcp_call(
        &app,
        &token,
        "authentication_update",
        json!({ "two_factor": "required" }),
    )
    .await;
    assert_ne!(stricter["isError"], json!(true), "{stricter}");
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    with_second_factor(&bob).await?;
    app.command("authentication:reset-two-factor bob@example.com")
        .await
        .assert_successful();
    let [settings] = sign_in_trail(&sam, "feature", "authentication")
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    let [reset] = sign_in_trail(&sam, "user", bob.id)
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;

    for (locale, words) in [
        (
            "de",
            [
                "Einstellungen geändert",
                "Zweiter Faktor",
                "Jeder darf ihn einrichten",
                "Jeder muss ihn einrichten",
                "Zweiten Faktor zurückgesetzt",
                "Authenticator-App",
                "Beendete Sitzungen",
            ],
        ),
        (
            "en",
            [
                "Settings changed",
                "Second factor",
                "Everyone may set one up",
                "Everyone must set one up",
                "Second factor reset",
                "Authenticator app",
                "Sessions ended",
            ],
        ),
    ] {
        let reader = create!(User::factory().super_admin() { locale: StoredLocale::stored(locale) }).await?;
        with_second_factor(&reader).await?;
        app.get(route!(laravel_rust_audit::http::show::<User>, settings.id)?)
            .acting_as(&reader)
            .await
            .assert_inertia()
            .equals("entry.action_label", words[0])
            .equals("entry.changes.0.label", words[1])
            .equals("entry.changes.0.old", words[2])
            .equals("entry.changes.0.new", words[3]);
        app.get(route!(laravel_rust_audit::http::show::<User>, reset.id)?)
            .acting_as(&reader)
            .await
            .assert_inertia()
            .equals("entry.action_label", words[4])
            .equals("entry.changes.0.label", words[5])
            .equals("entry.context_labels.ended_sessions", words[6]);
    }

    Ok(())
}

/// Whether a token's call was turned away: a tool it doesn't see, or an error from the tool.
#[cfg(feature = "mcp")]
async fn refused(app: &Application, token: &str, tool: &str, arguments: Value) -> bool {
    let answer = mcp(
        app,
        token,
        "tools/call",
        json!({ "name": tool, "arguments": arguments }),
    )
    .await
    .json();

    answer.get("error").is_some() || answer["result"]["isError"] == json!(true)
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::working)]
async fn a_token_without_the_right_changes_nothing_and_writes_nothing(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let sam = super_admin().await?;
    let ada = manager().await?;
    let newcomer = create!(User::factory().unverified() { name: "New", email: "new@example.com" }).await?;
    let settings = app.scope(Methods::current).await?;
    let reading_super_admin = mcp_token(&sam, &[Area::SuperAdmin], true).await?;
    let reading_manager = mcp_token(&ada, &[Area::Users], true).await?;
    let manager_of_users = mcp_token(&ada, &[Area::Users], false).await?;

    for token in [&reading_super_admin, &manager_of_users] {
        assert!(
            refused(
                &app,
                token,
                "authentication_update",
                json!({ "two_factor": "required" })
            )
            .await
        );
    }
    for token in [&reading_manager, &reading_super_admin] {
        assert!(refused(&app, token, "users_password_link_send", json!({ "user": newcomer.id })).await);
    }

    assert_eq!(app.scope(Methods::current).await?, settings);
    assert!(mail.queued::<SetPassword>().is_empty());
    assert_eq!(sign_in_entries().await?, []);

    Ok(())
}

#[laravel::test(app = app::testing::with_sessions)]
async fn hostile_names_are_kept_as_plain_text(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let hostile = "<img src=x onerror=alert(1)>\"'><script>alert(2)</script>";
    let sam = super_admin().await?;
    let bob = create!(User::factory() { name: hostile, email: "bob@example.com" }).await?;
    with_second_factor(&bob).await?;
    with_passkey(&bob, hostile).await?;

    app.command("authentication:reset-two-factor bob@example.com")
        .await
        .assert_successful();

    let [reset] = sign_in_trail(&sam, "user", bob.id)
        .await?
        .try_into()
        .map_err(|found: Vec<_>| laravel::Error::msg(format!("one entry, not {}", found.len())))?;
    app.get(route!(laravel_rust_audit::http::show::<User>, reset.id)?)
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("entry.subject.label", hostile)
        .equals("entry.changes.1.old", json!([hostile]));

    Ok(())
}
