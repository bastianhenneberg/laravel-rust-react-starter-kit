mod common;

use app::features::MailStatus;
use app::http::handlers::profile;
use app::http::handlers::super_admin::{modules, test_mail};
use app::mail::SignInSettingOpened;
use app::models::{StoredLocale, User};
use app::modules::{self as app_modules, fixture};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
use laravel::db::{self, AssertSqlSafe};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_authentication::{Methods, TwoFactor};
use laravel_rust_permissions::HasPermissions;

// Guests get the same answer as for a path that doesn't exist, so they don't learn the area exists either.
#[laravel::test]
async fn guests_find_no_super_admin_area_and_switch_nothing(app: Application) -> laravel::Result<()> {
    for path in [
        "/super-admin/modules",
        "/super-admin/theme",
        "/super-admin/authentication",
        #[cfg(feature = "mcp")]
        "/super-admin/mcp/settings",
        "/super-admin/mail",
        "/super-admin/gibt-es-nicht",
    ] {
        app.get(path).await.assert_not_found();
    }
    app::testing::with_fixture().await?;

    app.put(route!(modules::update, "fixture")?)
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();

    assert!(fixture::MODULE.is_enabled().await?);

    Ok(())
}

#[laravel::test]
async fn only_super_admins_reach_the_area(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    let ada = User::factory().create().await?;
    let pages = [
        "/super-admin/modules",
        "/super-admin/theme",
        "/super-admin/authentication",
        #[cfg(feature = "mcp")]
        "/super-admin/mcp/settings",
        "/super-admin/mail",
    ];

    for path in pages {
        app.get(path).acting_as(&ada).await.assert_not_found();
        app.get(path).acting_as(&root).await.assert_ok();
    }

    Ok(())
}

// The mail page says whether mail goes out, through which mailer and from which address, and where the test mail is
// sent from: untested until a test mail went through.
#[laravel::test(app = app::testing::working)]
async fn the_mail_page_says_whether_mail_goes_out_and_how(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;
    let config = &laravel::config().mail;
    let (mailer, from) = (config.default.clone(), config.from.email().to_owned());

    app.get("/super-admin/mail")
        .acting_as(&root)
        .await
        .assert_inertia()
        .component("super-admin/Mail")
        .equals("mail.state", json!({ "status": "untested" }))
        .equals("mail.mailer", mailer.as_str())
        .equals("mail.from", from.as_str())
        .equals("test_mail", route!(test_mail::store)?.as_str());

    // ...and once a test mail went through, that it works.
    MailStatus::passed_test().await?;
    app.get("/super-admin/mail")
        .acting_as(&root)
        .await
        .assert_inertia()
        .equals("mail.state.status", "working")
        .has("mail.state.tested_at");

    Ok(())
}

#[laravel::test]
async fn administrators_neither_find_the_area_nor_switch(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    app::testing::with_fixture().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("administration.href", "/administration/users")
        .missing("super_admin_menu");

    app.get(route!(modules::index)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    app.put(route!(modules::update, "fixture")?)
        .acting_as(&admin)
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();

    assert!(fixture::MODULE.is_enabled().await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn super_admins_find_the_switches_in_german(app: Application) -> laravel::Result<()> {
    let user = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&user).await?;
    app::testing::with_fixture().await?;
    let fixture = position_of_fixture();

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("super_admin_menu.0.title", "Module")
        .equals("super_admin_menu.0.href", "/super-admin/modules")
        .equals("translations.app.nav.super_admin", "Super-Admin");

    app.get(route!(modules::index)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("super-admin/Modules")
        .has_count("modules", app_modules::ALL.len())
        .equals(&format!("modules.{fixture}.name"), "fixture")
        .equals(&format!("modules.{fixture}.title"), "Testmodul")
        .equals(&format!("modules.{fixture}.enabled"), true)
        .equals(&format!("modules.{fixture}.href"), route!(modules::update, "fixture")?)
        .equals("translations.app.super_admin.modules.title", "Module")
        .equals("translations.app.super_admin.modules.off", "ausgeschaltet");

    Ok(())
}

// The page's rows switch a module by PUT; the module bar beside them must keep the links that open it.
#[laravel::test]
async fn the_modules_page_leaves_the_module_bar_its_links(app: Application) -> laravel::Result<()> {
    let user = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&user).await?;
    app::testing::with_fixture().await?;
    let fixture = position_of_fixture();
    let link = app::testing::module_bar(&app, &user)
        .await?
        .iter()
        .position(|module| **module == fixture::MODULE)
        .unwrap_or_default();

    app.get(route!(modules::index)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(&format!("modules.{fixture}.href"), route!(modules::update, "fixture")?)
        .equals(&format!("module_links.{link}.href"), "/fixture");

    Ok(())
}

#[laravel::test]
async fn super_admins_find_the_switches_in_english(app: Application) -> laravel::Result<()> {
    let user = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&user).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("super_admin_menu.0.title", "Modules")
        .equals("translations.app.nav.super_admin", "Super admin");

    app.get(route!(modules::index)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("translations.app.super_admin.modules.title", "Modules")
        .equals(
            "translations.app.super_admin.modules.hint",
            "Switch the modules of this installation on and off. A switched-off module is gone for everyone.",
        )
        .equals("translations.app.super_admin.modules.on", "on")
        .equals("translations.app.super_admin.modules.off", "off");

    Ok(())
}

#[laravel::test]
async fn a_switched_off_module_is_gone_for_everyone_until_switched_on(app: Application) -> laravel::Result<()> {
    let super_admin = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&super_admin).await?;
    let colleague = app::testing::fixture_user().await?;
    let fixture = position_of_fixture();
    let open = app::testing::module_bar(&app, &colleague).await?.len();

    app.put(route!(modules::update, "fixture")?)
        .acting_as(&super_admin)
        .json(json!({ "enabled": false }))
        .follow_redirects()
        .await
        .assert_inertia()
        .component("super-admin/Modules")
        .equals(&format!("modules.{fixture}.enabled"), false)
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.super_admin.modules.disabled" }),
        );

    assert!(!fixture::MODULE.is_enabled().await?);

    app.get(route!(profile::edit)?)
        .acting_as(&colleague)
        .await
        .assert_inertia()
        .has_count("module_links", open - 1);

    app.get(route!(fixture::index)?)
        .acting_as(&colleague)
        .await
        .assert_not_found();

    app.put(route!(modules::update, "fixture")?)
        .acting_as(&super_admin)
        .json(json!({ "enabled": true }))
        .follow_redirects()
        .await
        .assert_inertia()
        .equals(&format!("modules.{fixture}.enabled"), true)
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.super_admin.modules.enabled" }),
        );

    app.get(route!(fixture::index)?).acting_as(&colleague).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_switch_needs_a_known_module_and_a_clear_answer(app: Application) -> laravel::Result<()> {
    let user = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&user).await?;
    app::testing::with_fixture().await?;

    app.put(route!(modules::update, "billing")?)
        .acting_as(&user)
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();

    app.put(route!(modules::update, "fixture")?)
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_invalid(&["enabled"]);

    app.put(route!(modules::update, "fixture")?)
        .acting_as(&user)
        .json(json!({ "enabled": "maybe" }))
        .await
        .assert_invalid(&["enabled"]);

    assert!(fixture::MODULE.is_enabled().await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn only_the_console_makes_someone_super_admin(app: Application) -> laravel::Result<()> {
    User::factory().super_admin().create().await?;
    let user = User::factory().create().await?;

    app.command_args(["super-admin", &user.email.to_uppercase()])
        .await
        .assert_successful();
    assert!(User::find_or_fail(user.id).await?.is_super_admin);

    app.command_args(["super-admin", &user.email, "--revoke"])
        .await
        .assert_successful();
    assert!(!User::find_or_fail(user.id).await?.is_super_admin);

    app.command_args(["super-admin", "nobody@example.com"])
        .await
        .assert_failed()
        .assert_error_output_contains("Es gibt keinen Benutzer mit der E-Mail-Adresse nobody@example.com.");

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn the_console_answers_in_german_where_the_installation_speaks_it(app: Application) -> laravel::Result<()> {
    let ada = User::factory().super_admin().create().await?;
    let bob = User::factory().create().await?;

    app.command_args(["super-admin", &bob.email])
        .await
        .assert_error_output_contains(&format!("{} ist Super-Admin.", bob.email));
    app.command_args(["super-admin", &bob.email, "--revoke"])
        .await
        .assert_error_output_contains(&format!("{} ist kein Super-Admin mehr.", bob.email));
    app.command_args(["super-admin", &ada.email, "--revoke"])
        .await
        .assert_failed()
        .assert_error_output_contains("Das ist der letzte aktive Super-Admin.");

    Ok(())
}

#[laravel::test]
async fn the_console_answers_in_english_where_the_installation_speaks_it(app: Application) -> laravel::Result<()> {
    let ada = User::factory().super_admin().create().await?;
    let bob = User::factory().create().await?;

    app.command_args(["super-admin", &bob.email])
        .await
        .assert_error_output_contains(&format!("{} is super admin.", bob.email));
    app.command_args(["super-admin", &bob.email, "--revoke"])
        .await
        .assert_error_output_contains(&format!("{} is no longer super admin.", bob.email));
    app.command_args(["super-admin", &ada.email, "--revoke"])
        .await
        .assert_failed()
        .assert_error_output_contains("This is the last active super admin.");
    app.command_args(["super-admin", "nobody@example.com"])
        .await
        .assert_failed()
        .assert_error_output_contains("There is no user with the email address nobody@example.com.");

    Ok(())
}

#[laravel::test]
async fn administrators_cannot_make_anyone_super_admin(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let user = User::factory().create().await?;

    app.put(route!(app::http::handlers::users::update, &user)?)
        .acting_as(&admin)
        .json(json!({ "name": user.name, "email": user.email, "is_active": true, "is_super_admin": true }))
        .await
        .assert_redirect();

    assert!(!User::find_or_fail(user.id).await?.is_super_admin);

    Ok(())
}

#[laravel::test]
async fn only_a_super_admin_learns_who_is_super_admin(app: Application) -> laravel::Result<()> {
    let super_admin = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&super_admin).await?;
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;

    for page in [
        route!(profile::edit)?,
        route!(app::http::handlers::users::index)?,
        route!(app::http::handlers::users::edit, &admin)?,
    ] {
        app.get(&page)
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_see(admin.email.as_str())
            .assert_dont_see("is_super_admin");
    }

    // Their own pages carry it only where the badge shows, never in what every page shares.
    for page in [
        route!(profile::edit)?,
        route!(modules::index)?,
        route!(app::http::handlers::users::edit, &admin)?,
    ] {
        app.get(&page)
            .acting_as(&super_admin)
            .await
            .assert_ok()
            .assert_dont_see("is_super_admin");
    }

    app.get(route!(app::http::handlers::users::index)?)
        .acting_as(&super_admin)
        .await
        .assert_inertia()
        .missing("auth.user.is_super_admin");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn managers_lose_their_second_factor_only_through_sudo_and_every_super_admin_learns_of_it(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    let root = create!(User::factory().super_admin() { name: "Wurzel", email: "root@example.com", locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&root).await?;
    let sam =
        create!(User::factory().super_admin() { email: "sam@example.com", locale: StoredLocale::stored("en") }).await?;
    create!(User::factory().super_admin().inactive() { email: "weg@example.com" }).await?;
    create!(User::factory() { email: "ada@example.com" }).await?;
    let mut opened = serde_json::to_value(app.scope(Methods::current).await?)?;
    opened["managers_need_second_factor"] = json!(false);

    // Without sudo, and with the password alone, nothing changes.
    app.put("/super-admin/authentication")
        .acting_as(&root)
        .json(opened.clone())
        .await
        .assert_status(423);
    app.post("/profile/confirm-password")
        .acting_as(&root)
        .json(json!({ "password": "password" }))
        .await
        .assert_invalid(&["code"]);
    assert!(app.scope(Methods::current).await?.managers_need_second_factor());
    mail.assert_queued_times::<SignInSettingOpened>(0);

    app.put("/super-admin/authentication")
        .with_cookies_from(&common::with_sudo(&app, &root, "password").await)
        .acting_as(&root)
        .json(opened)
        .await
        .assert_no_content();

    let loosened = db::table("authentication_events")
        .filter(db::col("user_id").eq(root.id) & db::col("kind").eq("setting_loosened"))
        .count()
        .await?;
    assert_eq!(loosened, 1);
    let told = mail.queued::<SignInSettingOpened>();
    let mut subjects: Vec<(String, String)> = told
        .iter()
        .map(|queued| (queued.to()[0].email().to_owned(), queued.subject().to_owned()))
        .collect();
    subjects.sort();
    assert_eq!(
        subjects,
        [
            (
                root.email.clone(),
                "Eine Anmelde-Einstellung wurde gelockert".to_owned()
            ),
            (sam.email.clone(), "A sign-in setting was loosened".to_owned()),
        ]
    );
    assert_eq!(
        told[0].mailable().what,
        "mail.setting_opened.managers_no_longer_need_second_factor"
    );
    assert_eq!(told[0].mailable().by, "Wurzel");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_second_factor_goes_off_only_through_sudo_and_never_while_managers_need_it(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    let root = create!(User::factory().super_admin() { name: "Wurzel", email: "root@example.com", locale: StoredLocale::stored("de") }).await?;
    app::testing::with_second_factor(&root).await?;
    let sam =
        create!(User::factory().super_admin() { email: "sam@example.com", locale: StoredLocale::stored("en") }).await?;
    app::testing::with_second_factor(&sam).await?;
    let mut off = serde_json::to_value(app.scope(Methods::current).await?)?;
    off["two_factor"] = json!("off");

    app.put("/super-admin/authentication")
        .acting_as(&root)
        .json(off.clone())
        .await
        .assert_status(423);

    // The managers would have nowhere left to set up the factor they need, in either language.
    for (who, said) in [
        (
            &root,
            "Die Zwei-Faktor-Anmeldung kann nicht aus sein, solange Verwalter sie brauchen. Schalte das zuerst ab.",
        ),
        (
            &sam,
            "Two-factor sign-in can't be off while those who manage accounts need it. Switch that off first.",
        ),
    ] {
        let refused = app
            .put("/super-admin/authentication")
            .with_cookies_from(&common::with_sudo(&app, who, "password").await)
            .acting_as(who)
            .json(off.clone())
            .await;
        refused.assert_unprocessable();
        assert_eq!(refused.json()["errors"]["two_factor"][0], json!(said));
    }
    assert_ne!(app.scope(Methods::current).await?.two_factor(), TwoFactor::Off);
    mail.assert_queued_times::<SignInSettingOpened>(0);

    off["managers_need_second_factor"] = json!(false);
    app.put("/super-admin/authentication")
        .with_cookies_from(&common::with_sudo(&app, &root, "password").await)
        .acting_as(&root)
        .json(off)
        .await
        .assert_no_content();

    assert_eq!(app.scope(Methods::current).await?.two_factor(), TwoFactor::Off);
    let told: Vec<&str> = mail
        .queued::<SignInSettingOpened>()
        .iter()
        .filter(|queued| queued.to()[0].email() == sam.email)
        .map(|queued| queued.mailable().what)
        .collect();
    assert!(told.contains(&"mail.setting_opened.second_factor_off"), "{told:?}");

    Ok(())
}

fn position_of_fixture() -> usize {
    app_modules::ALL
        .iter()
        .position(|module| **module == fixture::MODULE)
        .unwrap_or_default()
}

/// When the database cancels saving the sign-in settings for another change at the same moment, after the mails for
/// the first opened setting were already queued, nothing of it stays: not the settings, not their log entries, not the
/// mails.
#[laravel::test(app = app::testing::working)]
async fn saving_the_database_cancels_keeps_nothing_and_sends_no_mail(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let root = create!(User::factory().super_admin().with_second_factor() { email: "root@example.com" }).await?;
    let mut opened = serde_json::to_value(app.scope(Methods::current).await?)?;
    opened["managers_need_second_factor"] = json!(false);
    opened["new_device_mail"] = json!(false);
    let sudo = common::with_sudo(&app, &root, "password").await;
    let entries = || {
        db::table("authentication_events")
            .filter(db::col("kind").eq("setting_loosened"))
            .count()
    };
    let audited = || {
        db::table("audit_entries")
            .filter(db::col("action").eq("sign_in.settings_changed"))
            .count()
    };

    cancel_entries("nextval('log_entries') = 2").await?;
    app.put("/super-admin/authentication")
        .with_cookies_from(&sudo)
        .acting_as(&root)
        .json(opened)
        .await
        .assert_server_error();

    let methods = app.scope(Methods::current).await?;
    assert!(methods.managers_need_second_factor());
    assert!(methods.new_device_mail());
    assert_eq!(entries().await?, 0);
    assert_eq!(audited().await?, 0);
    mail.assert_queued_times::<SignInSettingOpened>(0);
    Ok(())
}

/// Has Postgres cancel an entry in the security log `when`, as it cancels a transaction for another one; `log_entries`
/// counts the entries from 1.
async fn cancel_entries(when: &str) -> laravel::Result<()> {
    db::default_connection()?
        .query(AssertSqlSafe(format!(
            "DROP TRIGGER IF EXISTS cancel_entry ON authentication_events; \
         DROP SEQUENCE IF EXISTS log_entries; \
         CREATE SEQUENCE log_entries; \
         CREATE OR REPLACE FUNCTION cancel_entry() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
         IF {when} THEN RAISE EXCEPTION 'canceled' USING ERRCODE = 'serialization_failure'; END IF; \
         RETURN NEW; END $$; \
         CREATE TRIGGER cancel_entry BEFORE INSERT ON authentication_events \
         FOR EACH ROW EXECUTE FUNCTION cancel_entry()"
        )))
        .unprepared()
        .await?;

    Ok(())
}

// Three test emails a minute, as through a token: the fourth from the page is refused with a toast that says how long
// to wait, and nothing goes out.
#[laravel::test]
async fn the_page_sends_three_test_emails_a_minute(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let root = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&root).await?;

    for _ in 0..3 {
        let sent = app.post(route!(test_mail::store)?).acting_as(&root).await;
        assert_eq!(
            app::testing::flashed(&sent, "toast").and_then(|toast| toast.get("message").cloned()),
            Some(json!("auth.test_mail.sent"))
        );
    }
    let fourth = app.post(route!(test_mail::store)?).acting_as(&root).await;
    let toast = app::testing::flashed(&fourth, "toast");
    assert_eq!(
        toast.as_ref().map(|toast| (&toast["type"], &toast["message"])),
        Some((&json!("error"), &json!("auth.test_mail.throttled"))),
        "{toast:?}"
    );

    mail.assert_sent_times::<app::mail::TestMail>(3);

    Ok(())
}
