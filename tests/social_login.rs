//! Signing in with a provider such as Google, as the application wires the sign-in package's: off until the super admin
//! switches it on, which the audit log and a mail tell of, for the application's own accounts, and by MCP as far as a
//! token may.

mod common;

use app::features::MailStatus;
use app::mail::SignInSettingOpened;
use app::models::{StoredLocale, User};
use app::testing::{audit_trail, working_with};
use laravel::auth::social::{self, FakeUser, User as Person};
use laravel::db::{self, col};
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_audit::AuditEntry;
use laravel_rust_authentication::{Methods, SocialLogin, SocialSignUpCode};
use serde_json::Value;

/// The application with a client at Google; GitHub's lines are empty, as `.env.example` has them.
fn with_google() -> Application {
    working_with([
        ("GOOGLE_CLIENT_ID", "google-id"),
        ("GOOGLE_CLIENT_SECRET", "google-secret"),
        ("GITHUB_CLIENT_ID", ""),
        ("GITHUB_CLIENT_SECRET", ""),
    ])
}

fn person(id: &str, email: &str) -> FakeUser {
    Person::fake(id).name("Ada at Google").verified_email(email)
}

/// Stores the settings `change` makes, as if a super admin had saved them: opening one needs their sudo.
async fn stored(app: &Application, change: impl FnOnce(Methods) -> Methods) -> laravel::Result<()> {
    let methods = change(app.scope(Methods::current).await?);
    db::table("features")
        .filter(col("name").eq("authentication_methods"))
        .update(db::values! { value: serde_json::to_string(&methods)? })
        .await?;

    Ok(())
}

async fn social_login(app: &Application, provider: &str) -> laravel::Result<SocialLogin> {
    Ok(app.scope(Methods::current).await?.social_login(provider))
}

/// Signs in with Google in a browser of its own.
async fn sign_in(app: &Application) -> TestResponse {
    let left = app.post("/login/social/google").form(json!({})).await;

    app.get("/auth/google/callback").with_cookies_from(&left).await
}

/// How often `email` has an account linked at a provider.
async fn links_of(email: &str) -> laravel::Result<u64> {
    let user = User::query().filter(User::email.eq(email)).first_or_fail().await?;

    db::table("authentication_identities")
        .filter(col("user_id").eq(user.id))
        .count()
        .await
}

fn changes(entry: &AuditEntry) -> Vec<(&str, Option<&Value>, Option<&Value>)> {
    entry
        .changes
        .iter()
        .map(|change| (change.field.as_str(), change.old.as_ref(), change.new.as_ref()))
        .collect()
}

// A client ID and secret alone offer nobody anything.
#[laravel::test(app = with_google)]
async fn no_provider_is_on_out_of_the_box(app: Application) -> laravel::Result<()> {
    let _google = social::fake().with("google", person("1", "ada@example.com"));

    MailStatus::passed_test().await?;
    stored(&app, |methods| methods.with_registration(true)).await?;

    for page in ["/login", "/register"] {
        app.get(page).await.assert_inertia().equals("providers", json!([]));
    }
    app.post("/login/social/google")
        .form(json!({}))
        .await
        .assert_not_found();
    app.get("/auth/google/callback").await.assert_not_found();
    app.get("/register/social").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test(app = with_google)]
async fn the_super_admin_switches_a_provider_on_and_the_log_and_a_mail_say_so(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let root = create!(
        User::factory().super_admin().with_second_factor() { locale: StoredLocale::stored("de") }
    )
    .await?;
    let ada = create!(User::factory() {}).await?;
    let mut opened = serde_json::to_value(app.scope(Methods::current).await?)?;
    opened["social"] = json!({ "google": "with_second_factor" });

    app.put("/super-admin/authentication")
        .json(opened.clone())
        .await
        .assert_not_found();
    app.put("/super-admin/authentication")
        .acting_as(&ada)
        .json(opened.clone())
        .await
        .assert_not_found();
    app.put("/super-admin/authentication")
        .acting_as(&root)
        .json(opened.clone())
        .await
        .assert_status(423);
    let sudo = common::with_sudo(&app, &root, "password").await;
    let save = async |settings: &Value| {
        app.put("/super-admin/authentication")
            .with_cookies_from(&sudo)
            .acting_as(&root)
            .json(settings.clone())
            .await
    };
    // Without its client ID and secret, a provider can't be switched on.
    let mut without_client = opened.clone();
    without_client["social"] = json!({ "github": "trusted" });
    save(&without_client).await.assert_invalid(&["social"]);
    assert_eq!(social_login(&app, "google").await?, SocialLogin::Off);
    assert_eq!(social_login(&app, "github").await?, SocialLogin::Off);
    mail.assert_queued_times::<SignInSettingOpened>(0);

    save(&opened).await.assert_no_content();
    assert_eq!(social_login(&app, "google").await?, SocialLogin::WithSecondFactor);
    opened["social"]["google"] = json!("trusted");
    save(&opened).await.assert_no_content();
    assert_eq!(social_login(&app, "google").await?, SocialLogin::Trusted);

    let told: Vec<&str> = mail
        .queued::<SignInSettingOpened>()
        .iter()
        .map(|queued| queued.mailable().what.english())
        .collect();
    assert_eq!(
        told,
        [
            "People may now sign in with their account at another provider.",
            "A provider is trusted now: the second factor isn't asked for after signing in there.",
        ]
    );
    let entries = audit_trail(&root, "feature", "authentication").await?;
    let [trusted, on] = entries.as_slice() else {
        panic!("{entries:?}");
    };
    assert_eq!(
        changes(on),
        [("social_google", Some(&json!("off")), Some(&json!("with_second_factor")))]
    );
    assert_eq!(
        changes(trusted),
        [(
            "social_google",
            Some(&json!("with_second_factor")),
            Some(&json!("trusted"))
        )]
    );

    Ok(())
}

// The page for a new account comes without the frame of someone signed in, and the account is one of the application's:
// its profile opens, and its only link stays, as it has no password.
#[laravel::test(app = with_google)]
async fn someone_new_signs_up_with_a_provider_and_reaches_their_profile(app: Application) -> laravel::Result<()> {
    let _google = social::fake().with("google", person("1", "ada@example.com"));
    let mails = mail::fake();
    MailStatus::passed_test().await?;
    stored(&app, |methods| {
        methods
            .with_registration(true)
            .with_social_login("google", SocialLogin::WithSecondFactor)
    })
    .await?;

    let waiting = sign_in(&app).await;
    waiting.assert_redirect_to("/register/social");
    app.get("/register/social")
        .with_cookies_from(&waiting)
        .await
        .assert_inertia()
        .component("vendor/authentication/RegisterSocial")
        .equals("suggested_name", "Ada at Google");
    assert_eq!(User::query().count().await?, 0);
    let sign_up = |code: Option<String>| {
        app.post("/register/social")
            .with_cookies_from(&waiting)
            .json(json!({ "name": "Ada Lovelace", "code": code }))
    };
    // Google doesn't host the address, so its mailbox confirms it first.
    sign_up(None).await.assert_status(202);
    assert_eq!(User::query().count().await?, 0);
    let mailed = mails.queued::<SocialSignUpCode>();
    let text = mailed.last().and_then(|mail| mail.text()).unwrap_or_default();
    let code = text
        .lines()
        .find(|line| line.len() == 8 && line.bytes().all(|byte| byte.is_ascii_digit()));
    let signed_in = sign_up(code.map(str::to_owned)).await;
    signed_in.assert_no_content();

    let ada = User::query().first_or_fail().await?;
    assert_eq!(
        (ada.name.as_str(), ada.email.as_str()),
        ("Ada Lovelace", "ada@example.com")
    );
    assert!(ada.email_verified_at.is_some());
    assert_eq!(links_of("ada@example.com").await?, 1);
    app.get("/profile").with_cookies_from(&signed_in).await.assert_ok();
    // The next sign-in finds the account by its link.
    sign_in(&app).await.assert_redirect_to("/");
    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = with_google)]
async fn an_equal_address_opens_no_account(app: Application) -> laravel::Result<()> {
    let _google = social::fake().with("google", person("1", "ada@example.com"));
    create!(User::factory() { email: "ada@example.com" }).await?;
    stored(&app, |methods| {
        methods.with_social_login("google", SocialLogin::Trusted)
    })
    .await?;

    sign_in(&app).await.assert_redirect_to("/login");
    assert_eq!(links_of("ada@example.com").await?, 0);

    Ok(())
}

#[cfg(feature = "mcp")]
mod by_mcp {
    use app::mcp::Area;
    use app::permissions::USE_MCP;
    use app::testing::{mcp, mcp_call, mcp_token, mcp_tools};
    use laravel::time::Timestamp;
    use laravel_rust_permissions::HasPermissions;

    use super::*;

    async fn mcp_user(name: &str) -> laravel::Result<User> {
        let email = format!("{}@example.com", name.to_lowercase());
        let user = create!(User::factory() { name: name, email: email, locale: StoredLocale::stored("de") }).await?;
        user.give_permission(&USE_MCP).await?;

        Ok(user)
    }

    /// An account at Google linked to `user`, as linking it in the browser stores it.
    async fn linked(user: &User, subject: &str) -> laravel::Result<i64> {
        db::table("authentication_identities")
            .insert_get_id(
                db::values! {
                    user_id: user.id, provider: "google", subject_hash: subject, shown_as: &user.email,
                    created_at: Timestamp::from(laravel::now()),
                },
                "id",
            )
            .await
    }

    #[laravel::test(app = with_google)]
    async fn a_token_lists_and_unlinks_its_holders_accounts_only(app: Application) -> laravel::Result<()> {
        let _mail = mail::fake();
        let (ada, bob) = (mcp_user("Ada").await?, mcp_user("Bob").await?);
        let (adas, bobs) = (linked(&ada, "1").await?, linked(&bob, "2").await?);
        let token = mcp_token(&ada, &[Area::Profile], false).await?;

        let listed = mcp_call(&app, &token, "identities_list", json!({})).await;
        let identities = &listed["structuredContent"]["identities"];
        assert_eq!(identities.as_array().map(Vec::len), Some(1), "{listed}");
        assert_eq!(identities[0]["id"], json!(adas));
        assert_eq!(identities[0]["signs_in"], json!(false), "Google is off: {listed}");

        // Another's answers as one that isn't there.
        for id in [bobs, bobs + 1000] {
            let refused = mcp_call(&app, &token, "identities_unlink", json!({ "identity": id })).await;
            assert_eq!(refused["content"][0]["text"], json!("Nicht gefunden."), "{refused}");
        }
        for left_out in [json!({}), json!({ "identity": null })] {
            let invalid = mcp_call(&app, &token, "identities_unlink", left_out).await;
            assert!(
                invalid["structuredContent"]["errors"]["identity"].is_array(),
                "{invalid}"
            );
        }
        assert_eq!(links_of("bob@example.com").await?, 1);
        assert_eq!(links_of("ada@example.com").await?, 1);

        let unlinked = mcp_call(&app, &token, "identities_unlink", json!({ "identity": adas })).await;
        assert_eq!(
            unlinked["structuredContent"]["message"],
            json!(
                "Konto getrennt. Du bist in jedem Browser abgemeldet, und alle deine Tokens und Agenten sind beendet, \
                 auch dieses."
            ),
            "{unlinked}"
        );
        assert_eq!(links_of("ada@example.com").await?, 0);
        assert_eq!(links_of("bob@example.com").await?, 1);
        mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();

        Ok(())
    }

    #[laravel::test(app = with_google)]
    async fn only_a_token_of_the_profile_that_may_write_unlinks(app: Application) -> laravel::Result<()> {
        let sam = create!(User::factory().super_admin().with_permissions([USE_MCP]).with_second_factor() {}).await?;
        let link = linked(&sam, "1").await?;
        let arguments = json!({ "name": "identities_unlink", "arguments": { "identity": link } });
        let unknown = json!({ "error": { "code": -32602, "message": "Unknown tool: identities_unlink" } });

        mcp(&app, "not-a-token", "tools/call", arguments.clone())
            .await
            .assert_unauthorized();
        for token in [
            mcp_token(&sam, &[Area::Profile], true).await?,
            mcp_token(&sam, &[Area::SuperAdmin], false).await?,
        ] {
            mcp(&app, &token, "tools/call", arguments.clone())
                .await
                .assert_json(unknown.clone());
        }
        let everything_else = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
        assert!(
            !mcp_tools(&app, &everything_else)
                .await
                .iter()
                .any(|tool| tool.starts_with("identities_"))
        );
        assert_eq!(links_of(&sam.email).await?, 1);

        Ok(())
    }

    // Switching a provider on, or trusting it, needs the super admin's sudo in the browser; asking for the second factor
    // again and switching it off don't.
    #[laravel::test(app = with_google)]
    async fn a_token_closes_a_provider_and_never_opens_one(app: Application) -> laravel::Result<()> {
        let sam = create!(User::factory().super_admin().with_permissions([USE_MCP]).with_second_factor() {}).await?;
        let token = mcp_token(&sam, &[Area::SuperAdmin], false).await?;
        let set = async |login: &str| {
            mcp_call(
                &app,
                &token,
                "authentication_update",
                json!({ "social": { "google": login } }),
            )
            .await
        };

        for opening in ["with_second_factor", "trusted"] {
            let refused = set(opening).await;
            assert_eq!(refused["isError"], json!(true), "{refused}");
        }
        assert_eq!(social_login(&app, "google").await?, SocialLogin::Off);

        stored(&app, |methods| {
            methods
                .with_social_login("google", SocialLogin::Trusted)
                .with_social_login("microsoft", SocialLogin::Trusted)
        })
        .await?;
        let invalid = set("sometimes").await;
        assert_eq!(invalid["isError"], json!(true), "{invalid}");
        assert_eq!(social_login(&app, "google").await?, SocialLogin::Trusted);
        for (login, now) in [
            ("with_second_factor", SocialLogin::WithSecondFactor),
            ("off", SocialLogin::Off),
        ] {
            let saved = set(login).await;
            assert_ne!(saved["isError"], json!(true), "{saved}");
            assert_eq!(social_login(&app, "google").await?, now);
        }
        // The provider the calls left out keeps its setting.
        assert_eq!(social_login(&app, "microsoft").await?, SocialLogin::Trusted);

        Ok(())
    }
}
