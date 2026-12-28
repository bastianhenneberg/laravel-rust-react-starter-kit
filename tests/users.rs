mod common;

use laravel_rust_authentication::security_log::{Kind, SecurityEvent};
use laravel_rust_authentication::{AuthenticationUser, Locale as AuthenticationLocale, ResetPasswordLink, sessions};
use std::sync::atomic::Ordering;

use app::actions::users::HiddenAddressTried;
use app::features::MailStatus;
use app::http::handlers::{profile, users};
use app::mail::{AddressMoved, SetPassword};
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::{StoredLocale, User};
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_MCP, USE_MCP};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, VIEW_AUDIT, names};
use app::testing::PageTexts;
use app::testing::{audit_trail, flashed, fresh, refuse_security_log_entries, reset_links};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, PermissionGroup, Role};

async fn administrator() -> laravel::Result<User> {
    User::factory()
        .with_permissions([MANAGE_USERS])
        .with_second_factor()
        .create()
        .await
}

#[laravel::test(app = app::testing::in_german)]
async fn user_managers_find_every_user_with_their_roles(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = User::factory().inactive().create().await?;
    bob.assign_role(&sales).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("administration.href", "/administration/users");

    app.get(route!(users::index)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("users/Index")
        .equals("navigation.0.title", "Benutzer")
        .has_count("users", 2)
        .satisfies("users", |users: Vec<serde_json::Value>| {
            users.iter().any(|user| {
                user["email"] == bob.email.as_str()
                    && user["roles"] == json!(["Vertrieb"])
                    && user["is_active"] == false
            })
        });

    Ok(())
}

#[laravel::test]
async fn the_list_comes_in_pages_of_twenty_five(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    User::factory().count(25).create().await?;
    let list = route!(users::index)?;

    app.get(&list)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("users", 25)
        .equals("pages.current", 1)
        .equals("pages.last", 2)
        .equals("pages.previous", json!(null))
        .satisfies("pages.next", |next: String| next.ends_with("?page=2"));

    app.get(format!("{list}?page=2"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("users", 1)
        .equals("pages.current", 2)
        .equals("pages.next", json!(null));

    app.get(format!("{list}?page=3"))
        .acting_as(&admin)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_list_is_searched_filtered_and_sorted_as_the_url_says(app: Application) -> laravel::Result<()> {
    let admin = create!(User::factory() { name: "Mia Admin", email: "mia@example.com" }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let ada = create!(User::factory() { name: "Ada Lovelace", email: "zz-ada@example.com" }).await?;
    ada.assign_role(&sales).await?;
    create!(User::factory().inactive() { name: "Bob Builder", email: "bob@builder.test" }).await?;
    let list = route!(users::index)?;
    let names = |expected: &'static [&'static str]| {
        move |users: Vec<serde_json::Value>| {
            users.iter().map(|user| user["name"].clone()).collect::<Vec<_>>() == expected
        }
    };

    for (query, expected) in [
        ("", &["Ada Lovelace", "Bob Builder", "Mia Admin"][..]),
        ("?direction=desc", &["Mia Admin", "Bob Builder", "Ada Lovelace"][..]),
        ("?sort=email", &["Bob Builder", "Mia Admin", "Ada Lovelace"][..]),
        ("?search=LOVE", &["Ada Lovelace"][..]),
        ("?search=builder.test", &["Bob Builder"][..]),
        ("?search=100%25", &[][..]),
        ("?status=inactive", &["Bob Builder"][..]),
        (
            "?status=active&sort=name&direction=desc",
            &["Mia Admin", "Ada Lovelace"][..],
        ),
        ("?role=Vertrieb", &["Ada Lovelace", "Bob Builder", "Mia Admin"][..]),
        (
            "?sort=password&status=asleep",
            &["Ada Lovelace", "Bob Builder", "Mia Admin"][..],
        ),
    ] {
        app.get(format!("{list}{query}"))
            .acting_as(&admin)
            .await
            .assert_inertia()
            .satisfies("users", names(expected));
    }
    app.get(format!("{list}?role={}&sort=email&direction=desc", sales.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .satisfies("users", names(&["Ada Lovelace"]))
        .equals("query.role", sales.id)
        .equals("query.sort", "email")
        .equals("query.direction", "desc")
        .equals("pages.total", 1)
        .contains("roles", json!({ "id": sales.id, "name": "Vertrieb" }))
        .equals("statuses", json!(["active", "inactive"]));

    Ok(())
}

#[laravel::test]
async fn the_pages_keep_the_search_and_the_sorting(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    for number in 0..26 {
        create!(User::factory() { name: format!("Member {number:02}") }).await?;
    }
    let list = route!(users::index)?;

    app.get(format!("{list}?search=member&direction=desc"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("users.0.name", "Member 25")
        .equals("pages.total", 26)
        .satisfies("pages.next", |next: String| {
            next.contains("search=member") && next.contains("direction=desc") && next.contains("page=2")
        });
    app.get(format!("{list}?search=member&direction=desc&page=2"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("users.0.name", "Member 00");

    Ok(())
}

// Accounts of the same name keep one order, the id's, so none of them moves to another page between two visits.
#[laravel::test]
async fn accounts_of_the_same_name_keep_their_order(app: Application) -> laravel::Result<()> {
    let admin = create!(User::factory() { name: "Mia Admin", email: "mia@example.com" }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    for email in ["a@example.com", "b@example.com", "c@example.com"] {
        create!(User::factory() { name: "Gleich", email }).await?;
    }
    let emails = |expected: &'static [&'static str]| {
        move |users: Vec<serde_json::Value>| {
            users.iter().map(|user| user["email"].clone()).collect::<Vec<_>>() == expected
        }
    };

    for (query, expected) in [
        (
            "",
            &["a@example.com", "b@example.com", "c@example.com", "mia@example.com"][..],
        ),
        (
            "?direction=desc",
            &["mia@example.com", "c@example.com", "b@example.com", "a@example.com"][..],
        ),
    ] {
        app.get(format!("{}{query}", route!(users::index)?))
            .acting_as(&admin)
            .await
            .assert_inertia()
            .satisfies("users", emails(expected));
    }

    Ok(())
}

#[laravel::test]
async fn the_list_costs_the_same_queries_for_one_user_or_a_full_page(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    // The first visit stores the default of each switch, which the counted visits then only read.
    app.get(route!(users::index)?).acting_as(&admin).await.assert_ok();
    let queries = app::testing::count_queries();

    app.get(route!(users::index)?).acting_as(&admin).await.assert_ok();
    let alone = queries.swap(0, Ordering::SeqCst);
    // Each with roles of their own, two or one or none, so a query per role would show too.
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let others = [
        create!(Role { name: "Lager" }).await?,
        create!(Role { name: "Einkauf" }).await?,
    ];
    let mut in_sales = 0;
    for (index, user) in User::factory().count(24).create().await?.iter().enumerate() {
        user.give_permission(&MANAGE_USERS).await?;
        app::testing::with_second_factor(user).await?;
        if index % 3 != 2 {
            user.assign_role(&sales).await?;
            in_sales += 1;
        }
        if index % 2 == 0 {
            user.assign_role(&others[index % 4 / 2]).await?;
        }
    }
    queries.store(0, Ordering::SeqCst);
    app.get(route!(users::index)?).acting_as(&admin).await.assert_ok();
    let full = queries.swap(0, Ordering::SeqCst);
    // Narrowed by a search, a status and a role, the list asks no more of the database.
    app.get(format!(
        "{}?search=%40&status=active&role={}&sort=email",
        route!(users::index)?,
        sales.id
    ))
    .acting_as(&admin)
    .await
    .assert_inertia()
    .has_count("users", in_sales);

    assert_eq!(full, alone);
    assert_eq!(queries.load(Ordering::SeqCst), alone);

    Ok(())
}

#[laravel::test]
async fn only_user_managers_get_in(app: Application) -> laravel::Result<()> {
    app.get(route!(users::index)?).await.assert_redirect_to("/login");

    app.get(route!(users::index)?)
        .acting_as(&User::factory().create().await?)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_user_is_created_with_roles_and_extra_permissions(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let sales = create!(Role { name: "Vertrieb" }).await?;
    // What the account gets, its creator holds.
    let admin = administrator().await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", "Ada Lovelace"),
            ("email", "Ada@Example.com"),
            ("roles[]", &sales.id.to_string()),
            ("permissions[]", "administration.roles"),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("users/Index")
        .flash(
            "toast",
            json!({ "type": "success", "message": "User created. A link to choose a password went to the address." }),
        );

    let ada = User::query()
        .filter(User::email.eq("ada@example.com"))
        .first_or_fail()
        .await?;

    assert_eq!(ada.roles().await?.len(), 1);
    assert!(ada.has_permission(&MANAGE_ROLES).await?);
    assert!(ada.is_active);
    // Its owner chooses the password through the link, which confirms the address.
    assert!(ada.email_verified_at.is_none());
    mail.assert_queued_where::<SetPassword>(|queued| queued.has_to("ada@example.com"));

    Ok(())
}

// A new account speaks its creator's language until its owner chooses one: the mail with the link to its password,
// and every mail of the sign-in after it.
#[laravel::test(app = app::testing::working_in_german)]
async fn a_new_account_speaks_its_creators_language_until_it_chooses_one(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();

    for (locale, email, subject, speaks) in [
        (
            "de",
            "ada@example.com",
            "Dein Konto ist freigeschaltet",
            AuthenticationLocale::German,
        ),
        (
            "en",
            "bob@example.com",
            "Your account is active",
            AuthenticationLocale::English,
        ),
    ] {
        let admin = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        admin.give_permission(&MANAGE_USERS).await?;
        app::testing::with_second_factor(&admin).await?;

        app.post(route!(users::store)?)
            .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
            .acting_as(&admin)
            .form([("name", "New"), ("email", email)])
            .await
            .assert_redirect_to(route!(users::index)?);

        let created = User::query().filter(User::email.eq(email)).first_or_fail().await?;
        assert_eq!(created.locale, None, "{locale}: its owner chooses the language");
        assert_eq!(AuthenticationUser::mail_locale(&created), speaks, "{locale}");
        let links: Vec<_> = mail
            .queued::<SetPassword>()
            .into_iter()
            .filter(|queued| queued.has_to(email))
            .collect();
        assert_eq!(links.len(), 1, "{locale}");
        assert_eq!(links[0].subject(), subject, "{locale}");
    }

    // An account that never said, from before or from elsewhere, speaks the installation's language, not English.
    let silent = create!(User::factory() { locale: None::<StoredLocale> }).await?;
    assert_eq!(silent.mail_locale, None);
    assert_eq!(AuthenticationUser::mail_locale(&silent), AuthenticationLocale::German);
    // ...also when an English browser asks for its reset link.
    app.post("/forgot-password")
        .header("accept-language", "en")
        .json(json!({ "email": silent.email }))
        .await
        .assert_successful();
    assert_eq!(reset_links(&mail).await[0].subject(), "Neues Passwort wählen");

    Ok(())
}

// The owner chooses the password through the link, so without working mail nobody creates an account in the
// browser either.
#[laravel::test(app = app::testing::working_in_german)]
async fn a_new_account_needs_working_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = administrator().await?;

    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([("name", "Ada"), ("email", "ada@example.com")])
        .await
        .assert_invalid_messages(&[(
            "email",
            "Ohne funktionierenden Mailversand lässt sich das Konto nicht anlegen",
        )]);

    app.assert_database_missing("users", json!({ "email": "ada@example.com" }))
        .await;
    mail.assert_queued_times::<SetPassword>(0);

    Ok(())
}

// No administrator sets someone else's password, a new account's owner chooses it through the
// link. A password the form sends anyway goes nowhere.
#[laravel::test(app = app::testing::with_sessions)]
async fn no_administrator_sets_a_password(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let admin = administrator().await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let before = bob.password.as_str().to_owned();
    let confirmed = common::with_sudo(&app, &admin, "password").await;

    app.post(route!(users::store)?)
        .with_cookies_from(&confirmed)
        .acting_as(&admin)
        .form([
            ("name", "Ada"),
            ("email", "ada@example.com"),
            ("password", "a-long-enough-password"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);
    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&confirmed)
        .acting_as(&admin)
        .form([
            ("name", "Bob"),
            ("email", "bob@example.com"),
            ("password", "a-long-enough-password"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);

    for email in ["ada@example.com", "bob@example.com"] {
        app.post(route!(sessions::store::<User>)?)
            .json(json!({ "email": email, "password": "a-long-enough-password" }))
            .await
            .assert_unprocessable();
    }
    assert_eq!(User::find_or_fail(bob.id).await?.password.as_str(), before);

    Ok(())
}

// Giving or taking access in the browser needs whoever does it to have confirmed who they are,
// so a stranger at an open screen hands out none; the rest of the form needs nothing.
#[laravel::test]
async fn access_changes_need_the_administrators_sudo(app: Application) -> laravel::Result<()> {
    let admin = create!(User::factory() { locale: StoredLocale::stored("de") }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    bob.assign_role(&sales).await?;
    let sales_id = sales.id.to_string();
    let message = "Bestätige zuerst dein Passwort.";

    // A new account gets the link to its first password, with or without access.
    for permissions in [vec![MANAGE_ROLES.name()], vec![]] {
        app.post(route!(users::store)?)
            .acting_as(&admin)
            .json(json!({ "name": "Ada", "email": "ada@example.com", "permissions": permissions }))
            .await
            .assert_invalid_messages(&[("confirmation", message)]);
    }
    // Taking access counts as giving it, as the form sends what is ticked.
    for (roles, permissions) in [
        (json!([]), json!([])),
        (json!([sales.id]), json!([MANAGE_ROLES.name()])),
    ] {
        app.put(route!(users::update, &bob)?)
            .acting_as(&admin)
            .json(json!({ "name": "Bob", "email": "bob@example.com", "roles": roles, "permissions": permissions }))
            .await
            .assert_invalid_messages(&[("confirmation", message)]);
    }
    app.assert_database_missing("users", json!({ "email": "ada@example.com" }))
        .await;
    assert_eq!(bob.roles().await?.len(), 1);
    assert_eq!(names(&bob.direct_permissions().await?), Vec::<String>::new());

    // The same access and a new name: no password needed.
    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .form([
            ("name", "Robert"),
            ("email", "bob@example.com"),
            ("roles[]", sales_id.as_str()),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);
    assert_eq!(User::find_or_fail(bob.id).await?.name, "Robert");

    // English as well, with the password then.
    let admin = create!(User::factory() { locale: StoredLocale::stored("en") }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let emptied = json!({ "name": "Robert", "email": "bob@example.com", "roles": [], "permissions": [] });
    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(emptied.clone())
        .await
        .assert_invalid_messages(&[("confirmation", "Confirm your password first.")]);
    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(emptied)
        .await
        .assert_redirect_to(route!(users::index)?);
    assert!(bob.roles().await?.is_empty());

    Ok(())
}

// The address leads to the password through a reset link. Whoever took over a manager's session would move an
// account to their own mailbox, reset its password and sign in, and nobody would hear of it (OWASP ASVS 6.3.7).
#[laravel::test(app = app::testing::working)]
async fn a_stolen_session_moves_no_account_to_another_mailbox(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let admin = create!(User::factory() { locale: StoredLocale::stored("de") }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let mail = mail::fake();

    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(json!({ "name": "Bob", "email": "attacker@evil.test" }))
        .await
        .assert_invalid_messages(&[("confirmation", "Bestätige zuerst dein Passwort.")]);
    // The reset goes to the address the account still has; links go out after the answer, in the order asked.
    for email in ["attacker@evil.test", "bob@example.com"] {
        app.post("/forgot-password")
            .json(json!({ "email": email }))
            .await
            .assert_successful();
    }
    assert!(
        reset_links(&mail)
            .await
            .iter()
            .any(|queued| queued.has_to("bob@example.com"))
    );

    assert_eq!(User::find_or_fail(bob.id).await?.email, "bob@example.com");
    assert!(
        mail.queued::<ResetPasswordLink>()
            .iter()
            .all(|queued| !queued.has_to("attacker@evil.test"))
    );
    assert!(mail.queued::<AddressMoved>().is_empty());

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn without_working_mail_a_moved_account_is_logged_and_its_old_address_gets_nothing(
    app: Application,
) -> laravel::Result<()> {
    let admin = create!(User::factory() { name: "Mia Admin" }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let owner = create!(User::factory() { email: "bob@example.com" }).await?;
    let mail = mail::fake();
    let sudo = common::with_sudo(&app, &admin, "password").await;

    app.put(route!(users::update, &owner)?)
        .with_cookies_from(&sudo)
        .acting_as(&admin)
        .json(json!({ "name": owner.name, "email": "robert@example.org" }))
        .await
        .assert_redirect_to(route!(users::index)?);

    assert_eq!(User::find_or_fail(owner.id).await?.email, "robert@example.org");
    mail.assert_queued_times::<AddressMoved>(0);
    assert!(
        SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(owner.id))
            .filter(SecurityEvent::kind.eq(Kind::AddressChanged))
            .exists()
            .await?
    );

    Ok(())
}

/// As in production, where a failure shows the error page rather than its cause.
fn without_debug() -> Application {
    app::testing::working_with([("APP_DEBUG", "false")])
}

/// A move whose security log entry can't be written doesn't happen: the account keeps its name and address and gets no
/// log entry, its old address hears of nothing, and the administrator sees the error page in their language instead
/// of the toast that it was saved.
#[laravel::test(app = without_debug)]
async fn a_move_the_security_log_cannot_record_does_not_happen(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let owner = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let mail = mail::fake();
    refuse_security_log_entries().await?;

    for (locale, says) in [
        ("de", "Auf dem Server ist ein Fehler aufgetreten."),
        ("en", "Something went wrong on the server."),
    ] {
        let admin = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        admin.give_permission(&MANAGE_USERS).await?;
        app::testing::with_second_factor(&admin).await?;
        let sudo = common::with_sudo(&app, &admin, "password").await;

        let refused = app
            .put(route!(users::update, &owner)?)
            .with_cookies_from(&sudo)
            .acting_as(&admin)
            .header("X-Inertia", "true")
            .form([("name", "Robert"), ("email", "robert@example.org")])
            .await;

        assert_eq!(flashed(&refused, "toast"), None, "{locale}");
        refused
            .assert_status(500)
            .assert_inertia()
            .component("Error")
            .equals("error.status", 500)
            .says("Something went wrong on the server.", says);
    }

    let kept = fresh(&owner).await?;
    assert_eq!((kept.name.as_str(), kept.email.as_str()), ("Bob", "bob@example.com"));
    mail.assert_queued_times::<AddressMoved>(0);
    assert!(
        !SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(owner.id))
            .exists()
            .await?
    );

    Ok(())
}

/// A move refused after the security log recorded it leaves no trace there: the entry goes with the transaction. Here
/// the manager moves their own account and, in the same save, gives up the right to manage users, which is checked
/// last.
#[laravel::test(app = app::testing::working)]
async fn a_move_refused_after_it_was_logged_leaves_no_entry(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let admin = create!(User::factory() { name: "Mia", email: "mia@example.com" }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let mail = mail::fake();
    let sudo = common::with_sudo(&app, &admin, "password").await;
    let moves = || {
        SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(admin.id))
            .filter(SecurityEvent::kind.eq(Kind::AddressChanged))
            .count()
    };
    let own_account = route!(users::update, &admin)?;
    let move_with = async |permissions: &[&str]| {
        app.put(&own_account)
            .with_cookies_from(&sudo)
            .acting_as(&admin)
            .json(json!({
                "name": "Mia", "email": "elsewhere@example.org", "roles": [], "permissions": permissions }))
            .await
    };

    move_with(&[])
        .await
        .assert_invalid_messages(&[("permissions", "You cannot take this permission from yourself.")]);

    assert_eq!(fresh(&admin).await?.email, "mia@example.com");
    assert_eq!(moves().await?, 0);
    mail.assert_queued_times::<AddressMoved>(0);

    // The same move without giving up the right is saved, and logged.
    move_with(&["administration.users"])
        .await
        .assert_redirect_to(route!(users::index)?);

    assert_eq!(fresh(&admin).await?.email, "elsewhere@example.org");
    assert_eq!(moves().await?, 1);
    mail.assert_queued_times::<AddressMoved>(1);

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_moved_accounts_old_address_hears_who_moved_it_in_its_language(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let admin = create!(User::factory() { name: "Mia Admin", locale: StoredLocale::stored("en") }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let mail = mail::fake();
    let sudo = common::with_sudo(&app, &admin, "password").await;

    for (locale, old, new, says) in [
        (
            "de",
            "bob@example.com",
            "robert@example.org",
            "Mia Admin hat die Anmeldeadresse deines Kontos",
        ),
        (
            "en",
            "ada@example.com",
            "ada@example.org",
            "Mia Admin changed the sign-in address of your",
        ),
    ] {
        let owner = create!(User::factory() { email: old, locale: StoredLocale::stored(locale) }).await?;

        app.put(route!(users::update, &owner)?)
            .with_cookies_from(&sudo)
            .acting_as(&admin)
            .json(json!({ "name": owner.name, "email": new }))
            .await
            .assert_redirect_to(route!(users::index)?);

        assert_eq!(User::find_or_fail(owner.id).await?.email, new);
        let notices: Vec<_> = mail
            .queued::<AddressMoved>()
            .into_iter()
            .filter(|queued| queued.has_to(old))
            .collect();
        assert_eq!(notices.len(), 1, "{locale}");
        let text = notices[0].text().unwrap_or_default();
        assert!(text.contains(says), "{locale}: {text}");
        let masked = format!("{}…@example.org", &new[..1]);
        assert!(text.contains(&masked) && !text.contains(new), "{locale}: {text}");
        let logged = SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(owner.id))
            .filter(SecurityEvent::kind.eq(Kind::AddressChanged))
            .first_or_fail()
            .await?;
        assert_eq!(
            logged.by_user_id,
            Some(admin.id),
            "{locale}: the log names who moved it"
        );
    }

    Ok(())
}

#[laravel::test]
async fn the_form_shows_what_the_user_holds(app: Application) -> laravel::Result<()> {
    let sales = create!(Role { name: "Vertrieb" }).await?;
    sales.grant(&MANAGE_ROLES).await?;
    let bob = User::factory().create().await?;
    bob.assign_role(&sales).await?;
    bob.give_permission(&MANAGE_USERS).await?;
    let admin = administrator().await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    app.get(route!(users::edit, &bob)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("users/Form")
        .equals(
            "user",
            json!({
                "name": bob.name,
                "email": bob.email,
                "is_active": true,
                "verified": true,
                "avatar": null,
                "password_link": null,
                "two_factor": { "since": null, "reset": null },
                "locked": false,
                "lacking": [],
                "destroy": route!(users::destroy, &bob)?,
                "delete_hint": users::DELETE_HINT,
            }),
        )
        .equals("access.assigned", json!([sales.id]))
        .equals("access.direct", json!(["administration.users"]))
        .equals("access.roles.0.name", "Administrator")
        .equals("access.roles.1.permissions", json!(["administration.roles"]))
        .equals("access.groups.0.permissions.0.name", "administration.users");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn the_form_of_an_account_lists_its_tokens(app: Application) -> laravel::Result<()> {
    let bob = User::factory().create().await?;
    bob.give_permission(&USE_MCP).await?;
    mcp_token(&bob, &[Area::Profile], false).await?;
    let admin = administrator().await?;

    app.get(route!(users::edit, &bob)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("mcp_tokens.tokens", 1)
        .equals("mcp_tokens.tokens.0.name", "Laptop")
        .equals("mcp_tokens.log", json!(null));
    admin.give_permission(&MANAGE_MCP).await?;
    app.get(route!(users::edit, &bob)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .satisfies("mcp_tokens.log", |log: Option<String>| log.is_some());
    app.get(route!(users::create)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .missing("mcp_tokens");

    Ok(())
}

#[laravel::test]
async fn an_update_replaces_roles_and_keeps_an_empty_password(app: Application) -> laravel::Result<()> {
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = User::factory().create().await?;
    bob.assign_role(&sales).await?;
    bob.give_permission(&MANAGE_ROLES).await?;
    let password = bob.password.clone();
    let admin = administrator().await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({
            "name": "Bob New", "email": bob.email, "password": "", "is_active": false, "roles": [], "permissions": [] }))
        .follow_redirects()
        .await
        .assert_inertia()
        .component("users/Index")
        .flash("toast", json!({ "type": "success", "message": "User saved." }));

    let bob = User::find_or_fail(bob.id).await?;

    assert_eq!(bob.name, "Bob New");
    assert!(!bob.is_active);
    assert_eq!(bob.password, password);
    assert!(bob.roles().await?.is_empty());
    assert!(!bob.has_permission(&MANAGE_ROLES).await?);

    Ok(())
}

// Wanda opens Ada's form; before she saves, Vera renames Ada, moves her address, gives her Support and takes a
// permission. Wanda's form sends only what she changed, roles and permissions against those it showed: Vera's changes
// stay, Wanda's are added to them, and the audit log names only what Wanda's save changed.
#[laravel::test]
async fn a_form_saved_after_someone_else_changed_the_account_keeps_their_changes(
    app: Application,
) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    let [billing, sales, support] = [
        create!(Role { name: "Billing" }).await?,
        create!(Role { name: "Sales" }).await?,
        create!(Role { name: "Support" }).await?,
    ];
    let ada = create!(User::factory() { name: "Ada", email: "ada@example.com", email_verified_at: None::<laravel::time::Timestamp> }).await?;
    ada.sync_access(std::slice::from_ref(&billing), &[VIEW_AUDIT]).await?;
    let [vera, wanda] = [administrator().await?, administrator().await?];
    for admin in [&vera, &wanda] {
        admin
            .sync_permissions(&[MANAGE_USERS, MANAGE_ROLES, VIEW_AUDIT])
            .await?;
    }
    let roles_seen = [billing.id];
    let permissions_seen = [VIEW_AUDIT.name()];

    app.put(route!(users::update, &ada)?)
        .with_cookies_from(&common::with_sudo(&app, &vera, "password").await)
        .acting_as(&vera)
        .json(json!({
            "name": "Ada Lovelace",
            "email": "ada@lovelace.example",
            "roles": [billing.id, support.id],
            "roles_seen": roles_seen,
            "permissions": [],
            "permissions_seen": permissions_seen,
        }))
        .await
        .assert_redirect_to(route!(users::index)?);
    app.put(route!(users::update, &ada)?)
        .with_cookies_from(&common::with_sudo(&app, &wanda, "password").await)
        .acting_as(&wanda)
        .json(json!({
            "is_active": false,
            "roles": [billing.id, sales.id],
            "roles_seen": roles_seen,
            "permissions": [VIEW_AUDIT.name(), MANAGE_ROLES.name()],
            "permissions_seen": permissions_seen,
        }))
        .await
        .assert_redirect_to(route!(users::index)?);

    app.assert_database_has(
        "users",
        json!({ "id": ada.id, "name": "Ada Lovelace", "email": "ada@lovelace.example", "is_active": false }),
    )
    .await;
    let roles: Vec<String> = ada.roles().await?.into_iter().map(|role| role.name).collect();
    assert_eq!(roles, ["Billing", "Sales", "Support"]);
    assert_eq!(names(&ada.direct_permissions().await?), [MANAGE_ROLES.name()]);
    let wandas: Vec<_> = audit_trail(&root, "user", ada.id)
        .await?
        .into_iter()
        .take(2)
        .flat_map(|entry| entry.changes)
        .map(|change| (change.field, change.old, change.new))
        .collect();
    assert_eq!(
        wandas,
        [
            (
                "roles".to_owned(),
                Some(json!(["Billing", "Support"])),
                Some(json!(["Billing", "Sales", "Support"]))
            ),
            (
                "direct_permissions".to_owned(),
                Some(json!([])),
                Some(json!([MANAGE_ROLES.name()]))
            ),
            ("is_active".to_owned(), Some(json!(true)), Some(json!(false))),
        ]
    );

    Ok(())
}

// What the form leaves out stays; what it sends must not be empty.
#[laravel::test(app = app::testing::in_german)]
async fn a_change_leaves_out_what_stays_and_sends_no_empty_name_or_address(app: Application) -> laravel::Result<()> {
    let root = User::factory().super_admin().create().await?;
    let admin = administrator().await?;
    let ada = create!(User::factory() { name: "Ada", email: "ada@example.com" }).await?;

    app.put(route!(users::update, &ada)?)
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_redirect_to(route!(users::index)?);
    app.assert_database_has(
        "users",
        json!({ "id": ada.id, "name": "Ada", "email": "ada@example.com" }),
    )
    .await;
    assert!(
        audit_trail(&root, "user", ada.id)
            .await?
            .iter()
            .all(|entry| entry.action != "updated")
    );

    for (locale, name, email) in [
        (
            "de",
            "Das Feld Name ist erforderlich.",
            "Das Feld E-Mail-Adresse ist erforderlich.",
        ),
        (
            "en",
            "The name field is required.",
            "The email address field is required.",
        ),
    ] {
        app.put(route!(users::update, &ada)?)
            .acting_as(&admin)
            .header("accept-language", locale)
            .json(json!({ "name": "", "email": " " }))
            .await
            .assert_invalid_messages(&[("name", name), ("email", email)]);
    }
    app.assert_database_has(
        "users",
        json!({ "id": ada.id, "name": "Ada", "email": "ada@example.com" }),
    )
    .await;

    Ok(())
}

// What the form showed is a claim of the request: malformed it is refused, sent alone it changes nothing, and it takes
// neither the confirmation of a change of access away nor what one must keep oneself.
#[laravel::test]
async fn what_the_form_claims_to_have_shown_opens_no_way_around_the_rules(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let sales = create!(Role { name: "Sales" }).await?;
    let ada = User::factory().create().await?;
    ada.assign_role(&sales).await?;
    let confirmed = common::with_sudo(&app, &admin, "password").await;

    let too_many_roles: Vec<i64> = (1..=51).collect();
    for (field, seen) in [
        ("roles_seen", json!([sales.id, sales.id])),
        ("roles_seen", json!(too_many_roles)),
        ("permissions_seen", json!([VIEW_AUDIT.name(), VIEW_AUDIT.name()])),
    ] {
        app.put(route!(users::update, &ada)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .json(json!({ field: seen }))
            .await
            .assert_invalid(&[field]);
    }

    app.put(route!(users::update, &ada)?)
        .with_cookies_from(&confirmed)
        .acting_as(&admin)
        .json(json!({ "roles_seen": [sales.id], "permissions_seen": ["no.such"] }))
        .await
        .assert_redirect_to(route!(users::index)?);

    for body in [
        json!({ "roles": [], "roles_seen": [sales.id] }),
        json!({ "permissions": [MANAGE_USERS.name()], "permissions_seen": [] }),
    ] {
        app.put(route!(users::update, &ada)?)
            .acting_as(&admin)
            .json(body)
            .await
            .assert_invalid(&["confirmation"]);
    }

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&confirmed)
        .acting_as(&admin)
        .header("accept-language", "en")
        .json(json!({ "permissions": [], "permissions_seen": [MANAGE_USERS.name()] }))
        .await
        .assert_invalid_messages(&[("permissions", "You cannot take this permission from yourself.")]);

    assert_eq!(ada.roles().await?.len(), 1);
    assert!(ada.direct_permissions().await?.is_empty());
    assert_eq!(names(&admin.direct_permissions().await?), [MANAGE_USERS.name()]);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn nobody_deactivates_themselves_or_takes_a_used_address(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let other = User::factory().create().await?;

    app.put(route!(users::update, &admin)?)
        .acting_as(&admin)
        .form([
            ("name", admin.name.as_str()),
            ("email", admin.email.as_str()),
            ("is_active", "0"),
        ])
        .await
        .assert_invalid_messages(&[("is_active", "Du kannst dich nicht selbst deaktivieren.")]);

    app.post(route!(users::store)?)
        .acting_as(&admin)
        .form([("name", "Kopie"), ("email", other.email.as_str())])
        .await
        .assert_invalid_messages(&[("email", "Ein anderes Konto nutzt diese E-Mail-Adresse schon.")]);

    // Typed with capitals, it's still the other's address, and keeping your own isn't taking one.
    let shouting = other.email.to_uppercase();
    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form([
            ("name", admin.name.as_str()),
            ("email", shouting.as_str()),
            ("is_active", "1"),
        ])
        .await
        .assert_invalid_messages(&[("email", "Another account already uses this email address.")]);
    app.put(route!(users::update, &admin)?)
        .acting_as(&admin)
        .form([
            ("name", "Ada"),
            ("email", admin.email.to_uppercase().as_str()),
            ("is_active", "1"),
        ])
        .await
        .assert_redirect();
    assert_eq!(User::find_or_fail(admin.id).await?.email, admin.email);

    // Reported under the list, where the form shows it, and not as roles.0.
    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([("name", "New"), ("email", "new@example.com"), ("roles[]", "999999")])
        .await
        .assert_invalid_messages(&[("roles", "Die gewählte Rolle gibt es nicht.")]);

    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form([("name", "New"), ("email", "new@example.com"), ("roles[]", "999999")])
        .await
        .assert_invalid_messages(&[("roles", "The selected role does not exist.")]);

    app.assert_database_count("users", 2).await;

    assert!(User::find_or_fail(admin.id).await?.is_active);

    Ok(())
}

#[laravel::test]
async fn guests_and_users_without_the_permission_change_nobody(app: Application) -> laravel::Result<()> {
    let bob = User::factory().create().await?;
    let outsider = User::factory().create().await?;
    let changed = [("name", "Taken over"), ("email", "new@example.com")];

    app.get(route!(users::create)?).await.assert_redirect_to("/login");
    app.get(route!(users::edit, &bob)?).await.assert_redirect_to("/login");
    app.post(route!(users::store)?)
        .form(changed)
        .await
        .assert_redirect_to("/login");
    app.put(route!(users::update, &bob)?)
        .form(changed)
        .await
        .assert_redirect_to("/login");

    app.get(route!(users::create)?)
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(route!(users::edit, &bob)?)
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.post(route!(users::store)?)
        .acting_as(&outsider)
        .form(changed)
        .await
        .assert_not_found();
    app.put(route!(users::update, &bob)?)
        .acting_as(&outsider)
        .form(changed)
        .await
        .assert_not_found();

    app.assert_database_count("users", 2).await;
    app.assert_database_has("users", json!({ "id": bob.id, "name": bob.name, "email": bob.email }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_form_for_a_new_user_starts_empty(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    create!(Role { name: "Vertrieb" }).await?;

    app.get(route!(users::create)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("users/Form")
        .equals("user", json!(null))
        .equals("action", route!(users::store)?)
        .equals("back", route!(users::index)?)
        .equals("access.roles.0.name", "Administrator")
        .equals("access.roles.1.name", "Vertrieb")
        .equals("access.assigned", json!([]))
        .equals("access.direct", json!([]));

    app.get("/administration/users/999999/edit")
        .acting_as(&admin)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn wrong_input_creates_nobody_and_is_explained_in_both_languages(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let wrong = [("name", ""), ("email", "broken")];

    app.post(route!(users::store)?)
        .acting_as(&admin)
        .form(wrong)
        .await
        .assert_invalid_messages(&[
            ("name", "Das Feld Name ist erforderlich."),
            (
                "email",
                "Das Feld E-Mail-Adresse muss eine gültige E-Mail-Adresse sein.",
            ),
        ]);

    app.post(route!(users::store)?)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form(wrong)
        .await
        .assert_invalid_messages(&[
            ("name", "The name field is required."),
            ("email", "The email address field must be a valid email address."),
        ]);

    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", "Ada"),
            ("email", "ada@example.com"),
            ("permissions[]", "billing.everything"),
        ])
        .await
        .assert_invalid_messages(&[("permissions", "Das gewählte Recht gibt es nicht.")]);

    app.put(route!(users::update, &admin)?)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form([
            ("name", admin.name.as_str()),
            ("email", admin.email.as_str()),
            ("is_active", "0"),
        ])
        .await
        .assert_invalid_messages(&[("is_active", "You cannot deactivate yourself.")]);

    app.assert_database_count("users", 1).await;

    Ok(())
}

// The owner's password and sessions are the owner's: saving the account leaves both, whatever the request sends.
#[laravel::test]
async fn saving_an_account_leaves_its_password_and_sessions(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "bob@example.com", password: "das-alte-passwort" }).await?;
    let old_session = app
        .post(route!(sessions::store::<User>)?)
        .form([("email", "bob@example.com"), ("password", "das-alte-passwort")])
        .await;
    let bob = User::query()
        .filter(User::email.eq("bob@example.com"))
        .first_or_fail()
        .await?;

    app.get(route!(profile::edit)?)
        .with_cookies_from(&old_session)
        .await
        .assert_ok();

    // The checkbox of the form sends "1" while ticked.
    app.put(route!(users::update, &bob)?)
        .acting_as(&administrator().await?)
        .form([
            ("name", "Bob"),
            ("email", "bob@example.com"),
            ("password", "das-neue-passwort"),
            ("is_active", "1"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(User::find_or_fail(bob.id).await?.is_active);

    app.get(route!(profile::edit)?)
        .with_cookies_from(&old_session)
        .await
        .assert_ok();

    app.post(route!(sessions::store::<User>)?)
        .form([("email", "bob@example.com"), ("password", "das-alte-passwort")])
        .await
        .assert_authenticated_as(&bob);

    Ok(())
}

#[laravel::test]
async fn the_menu_entry_for_users_speaks_english_too(app: Application) -> laravel::Result<()> {
    app.get(route!(users::index)?)
        .acting_as(&administrator().await?)
        .header("accept-language", "en")
        .await
        .assert_inertia()
        .equals("navigation.0.title", "Users")
        .says("Users", "Users")
        .says("deactivated", "deactivated")
        .says("Manage users", "Manage users");

    Ok(())
}

#[laravel::test]
async fn super_admins_stay_out_of_reach_of_administrators(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let operator = create!(User::factory() {
        name: "Operator",
        email: "operator@example.com",
        is_super_admin: true,
    })
    .await?;
    app::testing::with_second_factor(&operator).await?;
    let takeover = [
        ("name", "Taken over"),
        ("email", "mine-now@example.com"),
        ("is_active", "1"),
    ];

    app.get(route!(users::index)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("users", 1)
        .equals("users.0.email", admin.email.as_str());

    app.get(route!(users::edit, &operator)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    app.put(route!(users::update, &operator)?)
        .acting_as(&admin)
        .form(takeover)
        .await
        .assert_not_found();

    // Wrong input must not give away that the account exists either.
    app.put(route!(users::update, &operator)?)
        .acting_as(&admin)
        .form([("name", ""), ("email", "broken")])
        .await
        .assert_not_found();

    app.assert_database_has(
        "users",
        json!({ "id": operator.id, "name": "Operator", "email": "operator@example.com" }),
    )
    .await;

    // Whoever runs the installation sees and edits everyone, without the permission of their own.
    app.get(route!(users::index)?)
        .acting_as(&operator)
        .await
        .assert_inertia()
        .has_count("users", 2);

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &operator, "password").await)
        .acting_as(&operator)
        .form([
            ("name", "Member"),
            ("email", admin.email.as_str()),
            ("is_active", "1"),
            ("permissions[]", "administration.users"),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);

    app.assert_database_has("users", json!({ "id": admin.id, "name": "Member" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn deactivating_someone_ends_the_sessions_they_have(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "bob@example.com", password: "das-passwort" }).await?;
    let old_session = app
        .post(route!(sessions::store::<User>)?)
        .form([
            ("email", "bob@example.com"),
            ("password", "das-passwort"),
            ("remember", "1"),
        ])
        .await;
    let bob = User::query()
        .filter(User::email.eq("bob@example.com"))
        .first_or_fail()
        .await?;

    app.get(route!(profile::edit)?)
        .with_cookies_from(&old_session)
        .await
        .assert_ok();

    app.put(route!(users::update, &bob)?)
        .acting_as(&administrator().await?)
        .form([("name", "Bob"), ("email", "bob@example.com"), ("is_active", "0")])
        .await
        .assert_redirect_to(route!(users::index)?);

    app.get(route!(profile::edit)?)
        .with_cookies_from(&old_session)
        .follow_redirects()
        .await
        .assert_guest()
        .assert_inertia()
        .component("vendor/authentication/Login");

    app.assert_database_has("users", json!({ "id": bob.id, "is_active": false }))
        .await;

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn nobody_takes_the_user_management_from_themselves(app: Application) -> laravel::Result<()> {
    let leads = create!(Role { name: "Leitung" }).await?;
    leads.grant(&MANAGE_USERS).await?;
    let admin = User::factory().create().await?;
    admin.assign_role(&leads).await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    app::testing::with_second_factor(&admin).await?;

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({
            "name": "Umbenannt", "email": admin.email, "roles": [], "permissions": ["administration.roles"] }))
        .await
        .assert_invalid_messages(&[("permissions", "Dieses Recht kannst du dir nicht selbst entziehen.")]);

    // Nothing of the request is kept, not even the new name.
    app.assert_database_has("users", json!({ "id": admin.id, "name": admin.name }))
        .await;
    assert_eq!(admin.roles().await?.len(), 1);
    assert!(admin.has_permission(&MANAGE_USERS).await?);

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .header("accept-language", "en")
        .json(json!({ "name": admin.name, "email": admin.email, "roles": [], "permissions": [] }))
        .await
        .assert_invalid_messages(&[("permissions", "You cannot take this permission from yourself.")]);

    // Holding it directly instead of through the role is fine.
    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({
            "name": admin.name, "email": admin.email, "roles": [],
            "permissions": ["administration.users", "administration.roles"] }))
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(admin.roles().await?.is_empty());
    assert!(admin.has_permission(&MANAGE_USERS).await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn nobody_takes_the_role_management_from_themselves(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", admin.name.as_str()),
            ("email", admin.email.as_str()),
            ("is_active", "1"),
            ("permissions[]", "administration.users"),
        ])
        .await
        .assert_invalid_messages(&[("permissions", "Dieses Recht kannst du dir nicht selbst entziehen.")]);

    assert!(admin.has_all_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?);

    let other = User::factory().create().await?;
    other.give_permission(&MANAGE_ROLES).await?;

    app.put(route!(users::update, &other)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({ "name": other.name, "email": other.email, "permissions": [] }))
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(!other.has_permission(&MANAGE_ROLES).await?);

    Ok(())
}

// Whoever oversees MCP keeps that too: without it, nobody might see or end tokens any more.
#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::in_german)]
async fn nobody_takes_the_mcp_management_from_themselves(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    admin.give_permission(&MANAGE_MCP).await?;

    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", admin.name.as_str()),
            ("email", admin.email.as_str()),
            ("is_active", "1"),
            ("permissions[]", "administration.users"),
        ])
        .await
        .assert_invalid_messages(&[("permissions", "Dieses Recht kannst du dir nicht selbst entziehen.")]);

    assert!(admin.has_all_permissions(&[MANAGE_USERS, MANAGE_MCP]).await?);

    let other = User::factory().create().await?;
    other.give_permission(&MANAGE_MCP).await?;

    app.put(route!(users::update, &other)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({ "name": other.name, "email": other.email, "permissions": [] }))
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(!other.has_permission(&MANAGE_MCP).await?);

    Ok(())
}

#[laravel::test]
async fn a_rejected_user_form_confirms_nothing(app: Application) -> laravel::Result<()> {
    app.post(route!(users::store)?)
        .acting_as(&administrator().await?)
        .from(&route!(users::create)?)
        .form([("name", "Ada Lovelace"), ("email", "keine-adresse")])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("users/Form")
        .has("errors.email")
        .missing_flash("toast");

    app.assert_database_count("users", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_deactivated_account_is_signed_out_on_its_next_request(app: Application) -> laravel::Result<()> {
    let bob = create!(User::factory() { email: "bob@example.com", password: "das-passwort" }).await?;
    let bobs_browser = app
        .post(route!(sessions::store::<User>)?)
        .form([("email", "bob@example.com"), ("password", "das-passwort")])
        .await;
    app.get(route!(profile::edit)?)
        .with_cookies_from(&bobs_browser)
        .await
        .assert_ok();

    app.put(route!(users::update, &bob)?)
        .acting_as(&administrator().await?)
        .form([("name", "Bob"), ("email", "bob@example.com"), ("is_active", "0")])
        .await
        .assert_redirect_to(route!(users::index)?);

    let signed_out = app.get(route!(profile::edit)?).with_cookies_from(&bobs_browser).await;
    signed_out.assert_redirect_to(route!(sessions::create)?);

    // ...and the login says why.
    app.get(route!(sessions::create)?)
        .with_cookies_from(&signed_out)
        .await
        .assert_inertia()
        .equals("deactivated", true);

    Ok(())
}

#[laravel::test]
async fn a_super_admin_is_marked_and_only_super_admins_get_the_switch(app: Application) -> laravel::Result<()> {
    let operator = create!(User::factory() {
        name: "Operator",
        is_super_admin: true,
    })
    .await?;
    app::testing::with_second_factor(&operator).await?;
    let admin = administrator().await?;

    app.get(route!(users::index)?)
        .acting_as(&operator)
        .await
        .assert_inertia()
        .satisfies("users", |users: Vec<serde_json::Value>| {
            users
                .iter()
                .all(|user| (user["name"] == "Operator") == (user["is_super_admin"] == true))
        });

    app.get(route!(users::edit, &operator)?)
        .acting_as(&operator)
        .await
        .assert_inertia()
        .equals(
            "super_admin",
            json!({
                "granted": true,
                "own": true,
                "action": route!(users::super_admin::store, &operator)?,
            }),
        );

    app.get(route!(users::edit, &admin)?)
        .acting_as(&operator)
        .await
        .assert_inertia()
        .equals("super_admin.granted", false)
        .equals("super_admin.own", false);

    app.get(route!(users::edit, &admin)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("super_admin", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_administrator_role_brings_every_permission_to_the_user_form(app: Application) -> laravel::Result<()> {
    app::testing::with_fixture().await?;
    let administrators = app::testing::administrator_role().await?;
    let ada = User::factory().create().await?;
    // Only who holds everything hands out the role that brings everything.
    let root = create!(User::factory() { is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;

    app.put(route!(users::update, &ada)?)
        .with_cookies_from(&common::with_sudo(&app, &root, "password").await)
        .acting_as(&root)
        .form([
            ("name", ada.name.as_str()),
            ("email", ada.email.as_str()),
            ("is_active", "1"),
            ("roles[]", &administrators.id.to_string()),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(ada.has_all_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?);

    // Managing others now, she sets up her second factor first, on a page that opens for her.
    app.get(route!(users::edit, &ada)?)
        .acting_as(&ada)
        .await
        .assert_redirect_to("/profile/security");
    app.get("/profile/security")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/authentication/Security");
    app::testing::with_second_factor(&ada).await?;
    let mut every = vec![
        "administration.users",
        "administration.roles",
        #[cfg(feature = "mcp")]
        "administration.service_accounts",
        #[cfg(feature = "mcp")]
        "mcp.use",
        #[cfg(feature = "mcp")]
        "mcp.manage",
        "audit.view",
    ];
    for module in app.scope(app::modules::enabled).await? {
        every.extend(names(
            module.permission_group.iter().flat_map(PermissionGroup::permissions),
        ));
    }
    app.get(route!(users::edit, &ada)?)
        .acting_as(&ada)
        .await
        .assert_inertia()
        .equals("access.assigned", json!([administrators.id]))
        .equals("access.roles.0.name", "Administrator")
        .equals("access.roles.0.permissions", json!(every));

    Ok(())
}

#[laravel::test]
async fn saving_a_never_verified_account_without_switching_it_on_leaves_it_unverified(
    app: Application,
) -> laravel::Result<()> {
    let bob = User::factory().unverified().inactive().create().await?;

    app.put(route!(users::update, &bob)?)
        .acting_as(&administrator().await?)
        .form([("name", "Bob New"), ("email", bob.email.as_str())])
        .await
        .assert_redirect();

    let bob = User::find_or_fail(bob.id).await?;
    assert!(!bob.is_active);
    assert!(bob.email_verified_at.is_none());

    Ok(())
}

#[laravel::test(app = app::testing::working_in_german)]
async fn nobody_grants_more_than_they_hold_on_the_page(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let admin = administrator().await?;
    let administrators = app::testing::administrator_role().await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    sales.grant(&MANAGE_USERS).await?;

    // Not to themselves, through a role that brings everything.
    app.put(route!(users::update, &admin)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", admin.name.as_str()),
            ("email", admin.email.as_str()),
            ("is_active", "1"),
            ("permissions[]", "administration.users"),
            ("roles[]", &administrators.id.to_string()),
        ])
        .await
        .assert_invalid_messages(&[("roles", "Du kannst nur vergeben, was du selbst hast.")]);
    assert!(admin.roles().await?.is_empty());

    // ...nor to a new account, directly.
    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form([
            ("name", "Eve"),
            ("email", "eve@example.com"),
            ("permissions[]", MANAGE_ROLES.name()),
        ])
        .await
        .assert_invalid_messages(&[("permissions", "You can only grant what you hold yourself.")]);
    app.assert_database_missing("users", json!({ "email": "eve@example.com" }))
        .await;

    // What they hold themselves, they may hand on.
    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .form([
            ("name", "Bob"),
            ("email", "bob@example.com"),
            ("roles[]", &sales.id.to_string()),
        ])
        .await
        .assert_redirect();
    app.assert_database_has("users", json!({ "email": "bob@example.com" }))
        .await;

    Ok(())
}

#[laravel::test(app = app::testing::racing)]
async fn an_address_taken_at_the_same_moment_is_a_field_error(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let admin = administrator().await?;
    let index = route!(users::index)?;
    let confirmed = common::with_sudo(&app, &admin, "password").await;

    let answers = laravel::task::map(0..4, 4, async |n| {
        let response = app
            .post(route!(users::store)?)
            .with_cookies_from(&confirmed)
            .acting_as(&admin)
            .header("referer", "https://example.com/users/create")
            .form([("name", format!("Eve {n}").as_str()), ("email", "eve@example.com")])
            .await;
        let location = response
            .headers()
            .get("location")
            .and_then(|location| location.to_str().ok())
            .map(str::to_owned);

        Ok::<_, laravel::Error>((response.status().as_u16(), location))
    })
    .await?;

    // One account, and every other save sent back to the form, never an error page.
    assert_eq!(
        User::query().filter(User::email.eq("eve@example.com")).count().await?,
        1
    );
    assert!(answers.iter().all(|(status, _)| *status < 500), "{answers:?}");
    assert_eq!(
        answers
            .iter()
            .filter(|(_, location)| location.as_deref() == Some(index.as_str()))
            .count(),
        1,
        "{answers:?}"
    );

    Ok(())
}

#[laravel::test]
async fn a_change_without_the_switch_leaves_the_account_on_or_off(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let bob = User::factory().create().await?;
    let carl = User::factory().inactive().create().await?;

    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .form([("name", "Bob"), ("email", bob.email.as_str())])
        .await
        .assert_redirect_to(route!(users::index)?);
    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(json!({ "name": "Bob", "email": bob.email }))
        .await
        .assert_redirect_to(route!(users::index)?);
    app.put(route!(users::update, &carl)?)
        .acting_as(&admin)
        .json(json!({ "name": "Carl", "email": carl.email }))
        .await
        .assert_redirect_to(route!(users::index)?);
    app.assert_database_has("users", json!({ "id": bob.id, "is_active": true }))
        .await;
    app.assert_database_has("users", json!({ "id": carl.id, "is_active": false }))
        .await;

    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(json!({ "name": "Bob", "email": bob.email, "is_active": "vielleicht" }))
        .await
        .assert_invalid(&["is_active"]);
    app.assert_database_has("users", json!({ "id": bob.id, "is_active": true }))
        .await;

    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(json!({ "name": "Bob", "email": bob.email, "is_active": false }))
        .await
        .assert_redirect_to(route!(users::index)?);
    app.assert_database_has("users", json!({ "id": bob.id, "is_active": false }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_change_without_the_lists_leaves_roles_and_permissions(app: Application) -> laravel::Result<()> {
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = User::factory().create().await?;
    bob.assign_role(&sales).await?;
    bob.give_permission(&MANAGE_ROLES).await?;
    let admin = administrator().await?;
    admin.give_permission(&MANAGE_ROLES).await?;

    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .form([("name", "Bob"), ("email", bob.email.as_str())])
        .await
        .assert_redirect_to(route!(users::index)?);
    app.put(route!(users::update, &bob)?)
        .acting_as(&admin)
        .json(json!({ "name": "Bob", "email": bob.email }))
        .await
        .assert_redirect_to(route!(users::index)?);
    assert_eq!(bob.roles().await?.len(), 1);
    assert_eq!(names(&bob.direct_permissions().await?), [MANAGE_ROLES.name()]);

    // Your own name, without a word about what you hold, takes nothing from you either.
    app.put(route!(users::update, &admin)?)
        .acting_as(&admin)
        .json(json!({ "name": "Ada", "email": admin.email }))
        .await
        .assert_redirect_to(route!(users::index)?);
    app.assert_database_has("users", json!({ "id": admin.id, "name": "Ada" }))
        .await;
    assert!(admin.has_all_permissions(&[MANAGE_USERS, MANAGE_ROLES]).await?);

    app.put(route!(users::update, &bob)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({ "name": "Bob", "email": bob.email, "roles": "alle" }))
        .await
        .assert_invalid(&["roles"]);
    assert_eq!(bob.roles().await?.len(), 1);

    Ok(())
}

// A user manager still learns that an address is taken, by a super admin hidden from them too: an answer that hid it
// would claim a save that didn't happen. Running into a hidden account is written down for the super admins, and after
// ten taken addresses in an hour the manager checks no further one.
#[laravel::test(app = app::testing::in_german)]
async fn running_into_a_hidden_account_is_written_down_and_guessing_stops(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let root = User::factory().super_admin().create().await?;
    let visible = User::factory().create().await?;
    let taken = "Ein anderes Konto nutzt diese E-Mail-Adresse schon.";
    let tried = async || audit_trail(&root, "address", "hidden").await.map(|trail| trail.len());

    app.post(route!(users::store)?)
        .acting_as(&admin)
        .form([("name", "Kopie"), ("email", visible.email.as_str())])
        .await
        .assert_invalid_messages(&[("email", taken)])
        .assert_not_reported::<HiddenAddressTried>();
    assert_eq!(tried().await?, 0);

    app.post(route!(users::store)?)
        .acting_as(&admin)
        .form([("name", "Kopie"), ("email", root.email.as_str())])
        .await
        .assert_invalid_messages(&[("email", taken)])
        .assert_reported::<HiddenAddressTried>();
    app.put(route!(users::update, &visible)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .header("accept-language", "en")
        .form([
            ("name", visible.name.as_str()),
            ("email", root.email.as_str()),
            ("is_active", "1"),
        ])
        .await
        .assert_invalid_messages(&[("email", "Another account already uses this email address.")])
        .assert_reported::<HiddenAddressTried>();
    assert_eq!(tried().await?, 2);

    for _ in 0..7 {
        app.post(route!(users::store)?)
            .acting_as(&admin)
            .form([("name", "Kopie"), ("email", visible.email.as_str())])
            .await
            .assert_invalid(&["email"]);
    }
    // With none of the ten left, a free address fails as a taken one does, so it tells nothing either; one more comes
    // back every six minutes.
    app.post(route!(users::store)?)
        .acting_as(&admin)
        .form([("name", "New"), ("email", "free@example.com")])
        .await
        .assert_status(429);
    app.post(route!(users::store)?)
        .acting_as(&admin)
        .header("X-Inertia", "true")
        .from(&route!(users::create)?)
        .form([("name", "New"), ("email", "free@example.com")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "error", "message": "Too many requests. Please wait a moment." }),
        );
    app.assert_database_missing("users", json!({ "email": "free@example.com" }))
        .await;
    assert_eq!(tried().await?, 2);

    // Another manager has ten of their own.
    let other = administrator().await?;
    app.post(route!(users::store)?)
        .acting_as(&other)
        .form([("name", "Kopie"), ("email", visible.email.as_str())])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

/// Whether the address was checked and found taken, rather than the request throttled.
fn was_checked(answer: &TestResponse) -> bool {
    let status = answer.status().as_u16();
    assert!([302, 303, 429].contains(&status), "answered {status}");

    status != 429
}

#[laravel::test(app = app::testing::in_german)]
async fn addresses_tried_at_once_count_one_after_the_other(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    let visible = User::factory().create().await?;

    let tries = (0..40).map(|_| {
        app.post(route!(users::store).unwrap_or_else(|error| panic!("{error}")))
            .acting_as(&admin)
            .form([("name", "Kopie"), ("email", visible.email.as_str())])
            .into_future()
    });
    let answers = futures::future::join_all(tries).await;

    // One that waits too long for its turn is throttled without being counted, so on a busy machine some of the ten are
    // left: whoever asks one after the other gets exactly those.
    let mut checked = answers.iter().filter(|answer| was_checked(answer)).count();
    for _ in 0..10 {
        let answer = app
            .post(route!(users::store)?)
            .acting_as(&admin)
            .form([("name", "Kopie"), ("email", visible.email.as_str())])
            .await;
        checked += usize::from(was_checked(&answer));
    }
    assert_eq!(checked, 10);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn waiting_too_long_for_ones_own_checks_reads_as_throttled(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    // Another request of the same administrator is checking, and goes on checking.
    let checking = laravel::cache::lock(
        &format!("taken-addresses:user_roles:{}:checking", admin.id),
        1.minutes(),
    )?;
    assert!(checking.acquire().await?);

    for language in ["de", "en"] {
        app.post(route!(users::store)?)
            .acting_as(&admin)
            .header("X-Inertia", "true")
            .header("accept-language", language)
            .from(&route!(users::create)?)
            .form([("name", "New"), ("email", "free@example.com")])
            .follow_redirects()
            .await
            .assert_inertia()
            .flash(
                "toast",
                json!({ "type": "error", "message": "Too many requests. Please wait a moment." }),
            );
    }
    checking.release().await?;
    app.assert_database_missing("users", json!({ "email": "free@example.com" }))
        .await;

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::in_german)]
async fn a_service_account_counts_apart_from_the_person_with_its_number(app: Application) -> laravel::Result<()> {
    let admin = administrator().await?;
    admin.give_permission(&USE_MCP).await?;
    let visible = User::factory().create().await?;
    let robot = create!(ServiceAccount::factory() { id: admin.id, name: "Robot" }).await?;
    robot.give_permission(&USE_MCP).await?;
    robot.give_permission(&MANAGE_USERS).await?;
    let robots = mcp_token(&robot, &[Area::Users], false).await?;

    for _ in 0..10 {
        app.post(route!(users::store)?)
            .acting_as(&admin)
            .form([("name", "Kopie"), ("email", visible.email.as_str())])
            .await
            .assert_invalid(&["email"]);
    }
    app.post(route!(users::store)?)
        .acting_as(&admin)
        .form([("name", "Kopie"), ("email", visible.email.as_str())])
        .await
        .assert_status(429);

    let checked = mcp_call(
        &app,
        &robots,
        "users_create",
        json!({ "name": "Kopie", "email": visible.email }),
    )
    .await;
    assert_eq!(
        checked["structuredContent"]["errors"]["email"],
        json!(["Ein anderes Konto nutzt diese E-Mail-Adresse schon."]),
        "{checked}"
    );

    Ok(())
}
