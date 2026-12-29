#![cfg(feature = "mcp")]

use std::sync::atomic::Ordering;

use app::features::MailStatus;
use app::mail::SetPassword;
use app::mcp::Area;
use app::models::{ServiceAccount, StoredLocale, User};
use app::permissions::{MANAGE_MCP, MANAGE_USERS, USE_MCP, names};
use app::testing::{count_queries, mcp, mcp_call, mcp_call_in, mcp_token, mcp_tools};
use laravel::mail;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_authentication::security_log::{Kind, SecurityEvent};
use laravel_rust_mcp_access::{McpAction, Outcome};
use laravel_rust_permissions::{HasPermissions, Role};
use serde_json::Value;

async fn manager(locale: &str) -> laravel::Result<User> {
    create!(
        User::factory()
            .with_permissions([USE_MCP, MANAGE_USERS])
            .with_second_factor() { name: "Ada", email: "ada@example.com", locale: StoredLocale::stored(locale) }
    )
    .await
}

fn outcomes(log: &[McpAction]) -> Vec<(&str, Outcome)> {
    log.iter()
        .map(|action| (action.tool.as_str(), action.outcome))
        .collect()
}

fn refusal(result: &Value) -> (Value, Value) {
    (result["isError"].clone(), result["content"][0]["text"].clone())
}

async fn logged() -> laravel::Result<Vec<McpAction>> {
    McpAction::query().order_by(McpAction::id).get().await
}

#[laravel::test]
async fn only_user_managers_see_the_user_tools(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let reading = mcp_token(&ada, &[Area::Users], true).await?;

    assert_eq!(
        mcp_tools(&app, &token).await,
        [
            "users_list",
            "users_get",
            "users_create",
            "users_update",
            "users_delete",
            "users_avatar_remove",
            "users_password_link_send",
            "security_log_all"
        ]
    );
    assert_eq!(
        mcp_tools(&app, &reading).await,
        ["users_list", "users_get", "security_log_all"]
    );

    ada.revoke_permission(&MANAGE_USERS).await?;
    assert_eq!(mcp_tools(&app, &token).await, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn users_read_as_on_the_user_pages(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], true).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    bob.assign_role(&sales).await?;
    bob.give_permission(&USE_MCP).await?;
    create!(User::factory() { name: "Root", is_super_admin: true }).await?;

    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    let queries = count_queries();
    let listed = mcp_call(&app, &token, "users_list", json!({})).await;
    let one_page = queries.swap(0, Ordering::SeqCst);
    assert_eq!(
        listed["structuredContent"],
        json!({
            "users": [
                {
                    "id": ada.id, "name": "Ada", "email": "ada@example.com", "is_active": true, "verified": true,
                    "awaiting_password": false, "two_factor": true, "roles": [],
                },
                {
                    "id": bob.id, "name": "Bob", "email": "bob@example.com", "is_active": true, "verified": true,
                    "awaiting_password": false, "two_factor": false,
                    "roles": [{ "id": sales.id, "name": "Vertrieb" }],
                },
            ],
            "page": 1,
            "last_page": 1,
        })
    );

    // A full page costs what one user does: the roles come in one go, however many different ones they hold.
    let others = [
        create!(Role { name: "Lager" }).await?,
        create!(Role { name: "Einkauf" }).await?,
    ];
    for (index, user) in User::factory().count(30).create().await?.iter().enumerate() {
        for role in others.iter().take(index % 3) {
            user.assign_role(role).await?;
        }
    }
    queries.store(0, Ordering::SeqCst);
    mcp_call(&app, &token, "users_list", json!({ "page": 1 })).await;
    assert_eq!(queries.swap(0, Ordering::SeqCst), one_page);
    let second = mcp_call(&app, &token, "users_list", json!({ "page": 2 })).await;
    assert_eq!(
        (
            second["structuredContent"]["page"].clone(),
            second["structuredContent"]["last_page"].clone(),
            second["structuredContent"]["users"].as_array().map(Vec::len)
        ),
        (json!(2), json!(2), Some(7))
    );

    let got = mcp_call(&app, &token, "users_get", json!({ "user": bob.id })).await;
    assert_eq!(
        (
            got["structuredContent"]["direct_permissions"].clone(),
            got["structuredContent"]["permissions"].clone(),
            got["structuredContent"]["has_avatar"].clone(),
            got["structuredContent"].get("is_super_admin"),
        ),
        (json!(["mcp.use"]), json!(["mcp.use"]), json!(false), None)
    );

    Ok(())
}

#[laravel::test]
async fn super_admins_stay_hidden_from_administrators(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let root = create!(User::factory() { name: "Root", is_super_admin: true }).await?;
    app::testing::with_second_factor(&root).await?;

    let listed = mcp_call(&app, &token, "users_list", json!({})).await;
    assert_eq!(listed["structuredContent"]["users"].as_array().map(Vec::len), Some(1));
    for tool in ["users_get", "users_avatar_remove"] {
        let refused = mcp_call(&app, &token, tool, json!({ "user": root.id })).await;
        assert_eq!(refusal(&refused), (json!(true), json!("Nicht gefunden.")), "{tool}");
    }
    let refused = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": root.id, "name": "Mallory", "email": "mallory@example.com", "is_active": true }),
    )
    .await;
    assert_eq!(refusal(&refused), (json!(true), json!("Nicht gefunden.")));
    assert_eq!(User::find_or_fail(root.id).await?.name, "Root");

    // A super admin's token with the area `super_admin` sees them, and that they are.
    let super_admin = create!(User::factory() { name: "Sam", is_super_admin: true }).await?;
    app::testing::with_second_factor(&super_admin).await?;
    super_admin.give_permission(&USE_MCP).await?;
    let theirs = mcp_token(&super_admin, &[Area::Users, Area::SuperAdmin], true).await?;
    let got = mcp_call(&app, &theirs, "users_get", json!({ "user": root.id })).await;
    assert_eq!(got["structuredContent"]["is_super_admin"], json!(true));

    Ok(())
}

// A service account never touches a super admin who is a person, not even one that may act as a super
// admin and whose token has the area: it neither sees them, nor their tokens, nor changes their name or picture.
#[laravel::test]
async fn a_service_account_never_touches_a_super_admin(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    disk.put("avatars/root.webp", b"picture".to_vec()).await?;
    let root = create!(User::factory() {
        name: "Root",
        is_super_admin: true,
        avatar: Some("root.webp".to_owned())
    })
    .await?;
    root.give_permission(&USE_MCP).await?;
    mcp_token(&root, &[Area::Profile], false).await?;

    mcp(&app, &format!("{}_1_guess", app::TOKEN_PREFIX), "tools/list", json!({}))
        .await
        .assert_unauthorized();

    let wartung = create!(ServiceAccount::factory().acting_as_super_admin() { name: "Wartung" }).await?;
    let import = create!(ServiceAccount::factory() { name: "Import" }).await?;
    for (account, areas) in [
        (&wartung, &[Area::Users, Area::Mcp, Area::SuperAdmin][..]),
        (&import, &[Area::Users, Area::Mcp][..]),
    ] {
        account.give_permission(&MANAGE_USERS).await?;
        account.give_permission(&MANAGE_MCP).await?;
        let token = mcp_token(account, areas, false).await?;
        let call = |tool: &'static str, arguments: Value| mcp_call_in(&app, &token, "de", tool, arguments);

        let listed = call("users_list", json!({})).await.to_string();
        assert!(!listed.contains("Root"), "{}: {listed}", account.name);
        let tokens = call("mcp_tokens_list", json!({})).await.to_string();
        assert!(!tokens.contains("Root"), "{}: {tokens}", account.name);
        for tool in ["users_get", "users_avatar_remove"] {
            let refused = call(tool, json!({ "user": root.id })).await;
            assert_eq!(
                refusal(&refused),
                (json!(true), json!("Nicht gefunden.")),
                "{} {tool}",
                account.name
            );
        }
        let refused = call("users_update", json!({ "user": root.id, "name": "Mallory" })).await;
        assert_eq!(
            refusal(&refused),
            (json!(true), json!("Nicht gefunden.")),
            "{}",
            account.name
        );
    }
    let kept = User::find_or_fail(root.id).await?;
    assert_eq!(
        (kept.name.as_str(), kept.avatar.as_deref()),
        ("Root", Some("root.webp"))
    );
    assert!(disk.exists("avatars/root.webp").await?);

    // ...while it keeps its super powers elsewhere, and a person who is a super admin still reaches them.
    let token = mcp_token(&wartung, &[Area::SuperAdmin], true).await?;
    assert!(mcp_tools(&app, &token).await.contains(&"modules_list".to_owned()));
    let sam = create!(User::factory() { name: "Sam", is_super_admin: true }).await?;
    app::testing::with_second_factor(&sam).await?;
    sam.give_permission(&USE_MCP).await?;
    let theirs = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;
    let renamed = mcp_call(
        &app,
        &theirs,
        "users_update",
        json!({ "user": root.id, "name": "Root Admin" }),
    )
    .await;
    assert_eq!(renamed["isError"], json!(false), "{renamed}");
    assert_eq!(User::find_or_fail(root.id).await?.name, "Root Admin");

    Ok(())
}

// A token creates a person without a password and without access; the person
// chooses the password through the link, and access is given in the browser.
#[laravel::test(app = app::testing::with_sessions)]
async fn users_are_created_without_access_and_choose_their_password_through_a_link(
    app: Application,
) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let sales = create!(Role { name: "Vertrieb" }).await?;

    let created = mcp_call(
        &app,
        &token,
        "users_create",
        json!({ "name": "Bob", "email": "Bob@Example.com" }),
    )
    .await;
    // The link goes out with Ada's own token, which may write among the users, as her sudo would in the browser.
    assert_eq!(
        created["structuredContent"]["message"],
        json!("Benutzer angelegt. Ein Link zum Festlegen des Passworts ging an die Adresse.")
    );
    assert_eq!(created["structuredContent"]["user"]["awaiting_password"], json!(true));
    let bob = User::query()
        .filter(User::email.eq("bob@example.com"))
        .first()
        .await?
        .expect("Bob was created");
    assert!(bob.is_active);
    assert!(bob.email_verified_at.is_none());
    assert!(bob.roles().await?.is_empty());
    assert_eq!(names(&bob.direct_permissions().await?), Vec::<String>::new());
    // No password matches what it stores, and storing it hashed nothing: its owner's own comes through the link.
    assert!(bob.password.as_str().starts_with('!'), "a bcrypt hash");
    assert!(!laravel::hash::check(bob.password.as_str().trim_start_matches('!'), &bob.password).await);
    mail.assert_queued_where::<SetPassword>(|queued| queued.has_to("bob@example.com"));
    let adas_token = ApiToken::query()
        .filter(ApiToken::holder_id.eq(ada.id))
        .first_or_fail()
        .await?;
    let logged_link = SecurityEvent::query()
        .filter(SecurityEvent::user_id.eq(bob.id))
        .filter(SecurityEvent::kind.eq(Kind::FirstPasswordLinkSent))
        .first_or_fail()
        .await?;
    assert_eq!(
        (logged_link.by_user_id, logged_link.by_token_id),
        (Some(ada.id), Some(adas_token.id))
    );

    bob.assign_role(&sales).await?;
    bob.give_permission(&USE_MCP).await?;
    let queries = count_queries();
    let saved = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "Robert", "is_active": false }),
    )
    .await;
    let updating = queries.load(Ordering::SeqCst);
    assert_eq!(saved["structuredContent"]["message"], json!("Benutzer gespeichert."));
    // Token, user and permissions, the account and what it holds, the checks, and the save in a transaction that holds
    // the account and reads its permissions again, with the log; switching off, it ends sessions, links and tokens too.
    assert!(updating <= 31, "users_update: {updating} queries");
    let robert = User::find_or_fail(bob.id).await?;
    assert_eq!(
        (robert.name.as_str(), robert.email.as_str(), robert.is_active),
        ("Robert", "bob@example.com", false)
    );
    // ...and what the browser gave stays.
    assert_eq!(robert.roles().await?.len(), 1);
    assert_eq!(names(&robert.direct_permissions().await?), ["mcp.use"]);

    let robert = User::find_or_fail(bob.id).await?;

    let disk = storage::fake("local")?;
    disk.put("avatars/bild.webp", b"picture".to_vec()).await?;
    let mut pictured = robert;
    update!(pictured {
        avatar: Some("bild.webp".to_owned())
    })
    .await?;
    let removed = mcp_call(&app, &token, "users_avatar_remove", json!({ "user": bob.id })).await;
    assert_eq!(removed["structuredContent"]["message"], json!("Profilbild entfernt."));
    assert_eq!(User::find_or_fail(bob.id).await?.avatar, None);
    assert!(!disk.exists("avatars/bild.webp").await?);

    let log = logged().await?;
    assert_eq!(
        outcomes(&log),
        [
            ("users_create", Outcome::Done),
            ("users_update", Outcome::Done),
            ("users_avatar_remove", Outcome::Done)
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn wrong_input_changes_nobody_and_is_explained_in_both_languages(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mut ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;

    let errors = |result: Value| result["structuredContent"]["errors"].clone();
    assert_eq!(
        errors(
            mcp_call(
                &app,
                &token,
                "users_create",
                json!({ "name": "Kopie", "email": "BOB@example.com" }),
            )
            .await
        ),
        json!({ "email": ["Ein anderes Konto nutzt diese E-Mail-Adresse schon."] })
    );
    assert_eq!(
        errors(
            mcp_call(
                &app,
                &token,
                "users_create",
                json!({ "name": "", "email": "keine-adresse" }),
            )
            .await
        )
        .as_object()
        .map(|errors| errors.keys().cloned().collect::<Vec<_>>()),
        Some(vec!["name".to_owned(), "email".to_owned()])
    );
    assert_eq!(
        errors(
            mcp_call(
                &app,
                &token,
                "users_update",
                json!({ "user": ada.id, "name": "Ada", "is_active": false }),
            )
            .await
        ),
        json!({ "is_active": ["Du kannst dich nicht selbst deaktivieren."] })
    );
    assert_eq!(
        (
            errors(mcp_call(&app, &token, "users_get", json!({})).await),
            errors(mcp_call(&app, &token, "users_list", json!({ "page": 0 })).await),
        ),
        (
            json!({ "user": ["Das Feld Benutzer ist erforderlich."] }),
            json!({ "page": ["Das Feld Seite muss mindestens 1 sein."] })
        )
    );
    // Refused and undone, the request reads the permission afresh.
    assert!(ada.has_permission(&MANAGE_USERS).await?);

    update!(ada {
        locale: StoredLocale::stored("en")
    })
    .await?;
    assert_eq!(
        errors(
            mcp_call(
                &app,
                &token,
                "users_update",
                json!({ "user": bob.id, "name": "Bob", "email": "bobby@example.com", "password": "a-fresh-new-password", "is_active": true }),
            )
            .await
        ),
        json!({ "email": ["Only in the browser."] })
    );

    app.assert_database_count("users", 2).await;
    assert_eq!(User::find_or_fail(bob.id).await?.email, "bob@example.com");
    assert!(logged().await?.iter().all(|action| action.outcome == Outcome::Invalid));

    Ok(())
}

#[laravel::test]
async fn the_right_and_the_record_are_checked_before_the_input(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let missing = User::query().count().await? + 1000;
    let invalid = json!({ "user": missing, "name": "", "email": "keine-adresse", "is_active": "ja", "page": 0 });

    // An account that isn't there is not found before the changes to it are checked.
    for tool in ["users_get", "users_update", "users_delete", "users_avatar_remove"] {
        let refused = mcp_call(&app, &token, tool, invalid.clone()).await;
        assert_eq!(refusal(&refused), (json!(true), json!("Nicht gefunden.")), "{tool}");
    }

    // Without the right, no tool even reads the input.
    ada.revoke_permission(&MANAGE_USERS).await?;
    for tool in [
        "users_list",
        "users_get",
        "users_create",
        "users_update",
        "users_delete",
        "users_avatar_remove",
    ] {
        mcp(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": invalid }),
        )
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }
    assert_eq!(
        outcomes(&logged().await?),
        [
            ("users_update", Outcome::Denied),
            ("users_delete", Outcome::Denied),
            ("users_avatar_remove", Outcome::Denied)
        ]
    );

    Ok(())
}

#[laravel::test]
async fn an_update_without_the_switch_leaves_the_account_on_or_off(app: Application) -> laravel::Result<()> {
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let bob = User::factory().create().await?;
    let carl = User::factory().inactive().create().await?;

    for (user, name) in [(&bob, "Robert"), (&carl, "Carl")] {
        let saved = mcp_call(&app, &token, "users_update", json!({ "user": user.id, "name": name })).await;
        assert_eq!(saved["structuredContent"]["message"], json!("Benutzer gespeichert."));
    }

    app.assert_database_has("users", json!({ "id": bob.id, "name": "Robert", "is_active": true }))
        .await;
    app.assert_database_has("users", json!({ "id": carl.id, "name": "Carl", "is_active": false }))
        .await;

    Ok(())
}

// A token that leaves the name out switches the account off without putting back a name someone gave it since; one that
// sends it must give one.
#[laravel::test]
async fn an_update_without_the_name_leaves_it_as_it_is(app: Application) -> laravel::Result<()> {
    let ada = manager("en").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;

    let refused = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "name": "", "is_active": false }),
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({ "name": ["The name field is required."] }),
        "{refused}"
    );
    let saved = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": bob.id, "is_active": false }),
    )
    .await;

    assert_eq!(saved["structuredContent"]["user"]["name"], json!("Bob"), "{saved}");
    app.assert_database_has("users", json!({ "id": bob.id, "name": "Bob", "is_active": false }))
        .await;

    Ok(())
}

// The link to a first password goes out with the token of a person who may look after the account and confirmed who
// they are by holding a token that may write among the users; one that only reads, or a service account, sends none.
#[laravel::test(app = app::testing::working)]
async fn a_persons_writing_token_sends_the_link_again(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let ada = manager("de").await?;
    let writing = mcp_token(&ada, &[Area::Users], false).await?;
    let reading = mcp_token(&ada, &[Area::Users], true).await?;
    let newcomer = create!(User::factory().unverified() { name: "New", email: "new@example.com" }).await?;
    let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    robot.give_permission(&USE_MCP).await?;
    robot.give_permission(&MANAGE_USERS).await?;
    let robots = mcp_token(&robot, &[Area::Users], false).await?;

    // A reading token doesn't even see the tool.
    let refused = mcp(
        &app,
        &reading,
        "tools/call",
        json!({ "name": "users_password_link_send", "arguments": { "user": newcomer.id } }),
    )
    .await
    .json();
    assert!(
        refused.get("error").is_some() || refused["result"]["isError"] == json!(true),
        "{refused}"
    );
    let refused = mcp_call(
        &app,
        &robots,
        "users_password_link_send",
        json!({ "user": newcomer.id }),
    )
    .await;
    assert_eq!(refused["isError"], json!(true), "{refused}");
    mail.assert_queued_times::<SetPassword>(0);

    let sent = mcp_call(
        &app,
        &writing,
        "users_password_link_send",
        json!({ "user": newcomer.id }),
    )
    .await;
    assert_eq!(
        sent["structuredContent"]["message"],
        json!("Ein neuer Link zum Festlegen des Passworts ging an die Adresse.")
    );
    mail.assert_queued_times::<SetPassword>(1);
    let again = mcp_call(
        &app,
        &writing,
        "users_password_link_send",
        json!({ "user": newcomer.id }),
    )
    .await;
    assert!(
        again["structuredContent"]["errors"]["password_link"][0]
            .as_str()
            .is_some_and(|message| message.starts_with("Gerade erst gesendet.")),
        "{again}"
    );
    mail.assert_queued_times::<SetPassword>(1);
    assert_eq!(
        SecurityEvent::query()
            .filter(SecurityEvent::kind.eq(Kind::FirstPasswordLinkSent))
            .filter(SecurityEvent::by_user_id.eq(ada.id))
            .count()
            .await?,
        1
    );

    // An account that has its password waits for no link.
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    let refused = mcp_call(&app, &writing, "users_password_link_send", json!({ "user": bob.id })).await;
    assert!(
        refused["structuredContent"]["errors"].get("password_link").is_some(),
        "{refused}"
    );

    // Nor does one that holds more than Ada: her token proves who she is, not that she may look after everyone.
    let keeper = create!(User::factory().unverified() { name: "Keeper", email: "keeper@example.com" }).await?;
    keeper.give_permission(&MANAGE_MCP).await?;
    let refused = mcp_call(&app, &writing, "users_password_link_send", json!({ "user": keeper.id })).await;
    assert_eq!(refused["isError"], json!(true), "{refused}");
    mail.assert_queued_times::<SetPassword>(1);
    assert!(
        !SecurityEvent::query()
            .filter(SecurityEvent::user_id.eq(keeper.id))
            .exists()
            .await?
    );

    Ok(())
}

// A service account looks after nobody's sign-in: it creates an account, but the link waits for a person.
#[laravel::test(app = app::testing::working)]
async fn a_service_account_creates_an_account_whose_link_a_person_sends(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let mail = mail::fake();
    let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    robot.give_permission(&USE_MCP).await?;
    robot.give_permission(&MANAGE_USERS).await?;
    let token = mcp_token(&robot, &[Area::Users], false).await?;

    let created = mcp_call_in(
        &app,
        &token,
        "en",
        "users_create",
        json!({ "name": "New", "email": "new@example.com" }),
    )
    .await;

    assert_eq!(
        created["structuredContent"]["message"],
        json!(
            "User created. A person who looks after users sends the link to the first password: in the browser or \
             with their own token."
        )
    );
    assert_eq!(created["structuredContent"]["user"]["awaiting_password"], json!(true));
    mail.assert_queued_times::<SetPassword>(0);

    Ok(())
}

// Without working email the link wouldn't arrive, so a token sends none, as the page doesn't.
#[laravel::test(app = app::testing::working)]
async fn a_token_sends_no_link_without_working_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let ada = manager("de").await?;
    let token = mcp_token(&ada, &[Area::Users], false).await?;
    let newcomer = create!(User::factory().unverified() { name: "New", email: "new@example.com" }).await?;

    let refused = mcp_call(&app, &token, "users_password_link_send", json!({ "user": newcomer.id })).await;

    assert_eq!(
        refused.pointer("/structuredContent/errors/password_link/0"),
        Some(&json!(
            "Ohne funktionierenden Mailversand lässt sich das Konto nicht freischalten: Der Link zum Festlegen des \
             Passworts käme nicht an."
        )),
        "{refused}"
    );
    mail.assert_queued_times::<SetPassword>(0);

    Ok(())
}
