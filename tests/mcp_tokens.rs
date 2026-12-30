#![cfg(feature = "mcp")]

mod common;

use app::http::handlers::{profile, users};
use app::mcp::Area;
use app::models::{ServiceAccount, User};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, USE_MCP};
use app::testing::{SESSION_READ, count_queries, flashed, mcp, mcp_at, mcp_call, mcp_token};
use laravel::hash::PasswordHash;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_authentication::sessions;
use laravel_rust_permissions::HasPermissions;
use serde_json::json;
use std::sync::atomic::Ordering;

const PASSWORD: &str = "mein-langes-passwort";

async fn mcp_user() -> laravel::Result<User> {
    let user = create!(User::factory() { password: PASSWORD }).await?;
    user.give_permission(&USE_MCP).await?;

    Ok(user)
}

async fn issue(app: &Application, user: &User, form: &[(&str, &str)]) -> laravel::Result<TestResponse> {
    Ok(app
        .post(route!(profile::mcp_tokens::store)?)
        .acting_as(user)
        .from(&route!(profile::edit)?)
        .form(form.to_vec())
        .await)
}

fn everyday(name: &str) -> Vec<(&str, &str)> {
    vec![
        ("name", name),
        ("expires_in_days", "90"),
        ("access", "read_write"),
        ("areas[]", "profile"),
        ("current_password", PASSWORD),
    ]
}

async fn tokens_of(holder: &impl HasApiTokens) -> laravel::Result<Vec<ApiToken>> {
    holder.tokens().await
}

#[laravel::test]
async fn guests_and_users_without_the_right_get_no_token(app: Application) -> laravel::Result<()> {
    app.post(route!(profile::mcp_tokens::store)?)
        .form(everyday("Laptop"))
        .await
        .assert_redirect_to(route!(sessions::create)?);

    let user = create!(User::factory() { password: PASSWORD }).await?;
    issue(&app, &user, &everyday("Laptop")).await?.assert_not_found();
    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .missing("mcp");

    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_token_keeps_only_a_hash_of_its_secret_and_is_shown_once(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;

    let response = issue(&app, &user, &everyday("Claude Code Laptop")).await?;
    response.assert_redirect_to(route!(profile::edit)?);

    let mut tokens = tokens_of(&user).await?;
    assert_eq!(tokens.len(), 1);
    let token = tokens.remove(0);
    let shown = flashed(&response, "mcp_token").unwrap();
    let plain = shown["plain"].as_str().unwrap();

    assert_eq!(shown["name"], "Claude Code Laptop");
    assert!(shown["command"].as_str().is_some_and(|command| {
        // The agent names the server after the app, such as `my-app` for APP_NAME="My App".
        command.starts_with(&format!(
            "claude mcp add --transport http {} http",
            laravel::config().app.name.slug()
        )) && command.ends_with(&format!(
            r#"/mcp --header "Authorization: Bearer {}""#,
            shown["plain"].as_str().unwrap()
        ))
    }));
    assert!(plain.starts_with(&format!("{}_{}_", app::TOKEN_PREFIX, token.id)));
    // Only a hash is kept, of the secret the shown token carries: it opens the account, and with one character
    // of its secret changed it doesn't.
    let profile = mcp_call(&app, plain, "profile_get", json!({})).await;
    assert_eq!(profile["structuredContent"]["email"], json!(user.email), "{profile}");
    let prefix = format!("{}_{}_", app::TOKEN_PREFIX, token.id);
    let secret = &plain[prefix.len()..];
    let changed = if secret.starts_with('a') { 'b' } else { 'a' };
    let wrong = format!("{prefix}{changed}{}", &secret[1..]);
    mcp(&app, &wrong, "ping", json!({})).await.assert_unauthorized();
    assert_eq!(token.abilities.0, ["mcp:write", "profile"]);
    let days = (token.expires_at.as_second() - laravel::now().timestamp().as_second()) / 86_400;
    assert!((89..=90).contains(&days), "expires in {days} days");
    assert_eq!(
        flashed(&response, "toast"),
        Some(json!({ "type": "success", "message": "Token created." }))
    );

    issue(
        &app,
        &user,
        &[
            ("name", "Skript"),
            ("expires_in_days", "365"),
            ("access", "read"),
            ("areas[]", "profile"),
            ("current_password", PASSWORD),
        ],
    )
    .await?;
    let script = tokens_of(&user).await?.remove(0);
    assert_eq!(
        (script.name.as_str(), script.abilities.0.as_slice()),
        ("Skript", ["profile".to_owned()].as_slice())
    );
    let days = (script.expires_at.as_second() - laravel::now().timestamp().as_second()) / 86_400;
    assert!((364..=365).contains(&days), "expires in {days} days");

    Ok(())
}

// Left out, a token would quietly be allowed to write; whoever asks for one says which it is.
#[laravel::test]
async fn a_token_says_whether_it_may_write(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;

    issue(
        &app,
        &user,
        &[
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("areas[]", "profile"),
            ("current_password", PASSWORD),
        ],
    )
    .await?
    .assert_invalid(&["access"]);

    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_token_lives_only_as_long_as_the_form_offers(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;

    for days in ["0", "45", "366"] {
        issue(
            &app,
            &user,
            &[
                ("name", "Laptop"),
                ("expires_in_days", days),
                ("access", "read_write"),
                ("areas[]", "profile"),
                ("current_password", PASSWORD),
            ],
        )
        .await?
        .assert_invalid_messages(&[("expires_in_days", "Wähle eine Laufzeit, die die Anwendung erlaubt.")]);
    }
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .form(vec![
            ("name", "Laptop"),
            ("expires_in_days", "45"),
            ("access", "read_write"),
            ("areas[]", "profile"),
            ("current_password", PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("expires_in_days", "Choose a lifetime the application allows.")]);
    assert!(tokens_of(&user).await?.is_empty());

    // ...and the page sends the days as a number, as JSON.
    let form = |days: u16| {
        json!({
            "name": "Laptop",
            "expires_in_days": days,
            "access": "read_write",
            "areas": ["profile"],
            "current_password": PASSWORD,
        })
    };
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .json(form(45))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_invalid(&["expires_in_days"]);
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .json(form(30))
        .header("x-inertia", "true")
        .header("accept", "text/html, application/xhtml+xml")
        .await
        .assert_redirect_to(route!(profile::edit)?);
    let token = tokens_of(&user).await?.remove(0);
    let days = (token.expires_at.as_second() - laravel::now().timestamp().as_second()) / 86_400;
    assert!((29..=30).contains(&days), "expires in {days} days");

    Ok(())
}

// Six tries a minute issue a token, counted before the password is checked: guessing it through this form stops there.
#[laravel::test]
async fn the_seventh_try_in_a_minute_issues_nothing(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;
    let mut wrong = everyday("Laptop");
    wrong.retain(|(field, _)| *field != "current_password");
    wrong.push(("current_password", "falsch"));
    for _ in 0..6 {
        issue(&app, &user, &wrong).await?.assert_invalid(&["current_password"]);
    }

    let refused = issue(&app, &user, &everyday("Laptop")).await?;
    refused.assert_invalid(&["name"]);
    let errors = refused.session("errors").cloned().unwrap_or_default();
    assert!(
        errors
            .to_string()
            .contains("Too many tries to issue a token. Please try again in "),
        "{errors}"
    );
    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_token_needs_the_password_a_name_and_areas_its_owner_may_use(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;

    issue(
        &app,
        &user,
        &[
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("areas[]", "profile"),
        ],
    )
    .await?
    .assert_invalid_messages(&[("current_password", "Bestätige mit deinem Passwort.")]);
    issue(
        &app,
        &user,
        &[
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("areas[]", "profile"),
            ("current_password", "falsch"),
        ],
    )
    .await?
    .assert_invalid_messages(&[("current_password", "Das Passwort ist falsch.")]);
    issue(
        &app,
        &user,
        &[
            ("name", ""),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("current_password", PASSWORD),
        ],
    )
    .await?
    .assert_invalid(&["name"]);
    issue(
        &app,
        &user,
        &[
            ("name", "Laptop"),
            ("expires_in_days", "ewig"),
            ("access", "read_write"),
            ("current_password", PASSWORD),
        ],
    )
    .await?
    .assert_invalid(&["expires_in_days"]);
    issue(
        &app,
        &user,
        &[
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("current_password", PASSWORD),
        ],
    )
    .await?
    .assert_invalid_messages(&[("areas", "Wähle mindestens einen Bereich.")]);
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .form([
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read_write"),
            ("current_password", PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("areas", "Choose at least one area.")]);

    // Six tries a minute issue a token, whatever their input.
    app.travel(61.seconds());
    // Areas the owner can't use themselves, not even the super admin's, nor one this installation doesn't have.
    for area in ["users", "super_admin", "nope"] {
        issue(
            &app,
            &user,
            &[
                ("name", "Laptop"),
                ("expires_in_days", "90"),
                ("access", "read_write"),
                ("areas[]", area),
                ("current_password", PASSWORD),
            ],
        )
        .await?
        .assert_invalid_messages(&[("areas", "Du hast keinen Zugang zu diesem Bereich.")]);
    }

    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn nobody_holds_more_than_twenty_working_tokens(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;
    for _ in 0..20 {
        mcp_token(&user, &[Area::Profile], false).await?;
    }

    issue(&app, &user, &everyday("Einer zu viel"))
        .await?
        .assert_invalid_messages(&[(
            "name",
            "Es gibt schon so viele Tokens wie erlaubt. Widerrufe zuerst eines.",
        )]);
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .form(everyday("One too many"))
        .await
        .assert_invalid_messages(&[("name", "There are as many tokens as allowed. Revoke one first.")]);
    assert_eq!(tokens_of(&user).await?.len(), 20);

    Ok(())
}

#[laravel::test]
async fn a_person_and_a_service_account_with_the_same_id_count_apart(_app: Application) -> laravel::Result<()> {
    let ada = User::factory().create().await?;
    let import = create!(ServiceAccount::factory() { id: ada.id }).await?;
    ada.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&ada).await?;
    import.give_permission(&MANAGE_USERS).await?;
    for _ in 0..20 {
        mcp_token(&ada, &[Area::Users], false).await?;
    }

    mcp_token(&import, &[Area::Users], false).await?;

    assert_eq!(tokens_of(&import).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_profile_offers_the_areas_its_owner_may_use_with_the_super_admin_unticked(
    app: Application,
) -> laravel::Result<()> {
    let user = mcp_user().await?;
    user.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&user).await?;
    issue(&app, &user, &everyday("Laptop")).await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(
            "mcp.areas",
            json!([
                { "name": "profile", "label": "Profile", "preselected": true, "closed": false },
                { "name": "users", "label": "Users", "preselected": true, "closed": false },
            ]),
        )
        .equals("mcp.enabled", true)
        .equals("mcp.lifetimes", json!([90, 30, 365]))
        .has_count("mcp.tokens", 1)
        .equals("mcp.tokens.0.name", "Laptop")
        .equals("mcp.tokens.0.last_used_at", json!(null))
        .equals("mcp.tokens.0.expired", false)
        .missing("mcp.tokens.0.secret_hash");

    let boss = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&boss).await?;
    app.get(route!(profile::edit)?)
        .acting_as(&boss)
        .await
        .assert_inertia()
        .satisfies("mcp.areas", |areas: Vec<serde_json::Value>| {
            areas.contains(
                &json!({ "name": "super_admin", "label": "Super admin", "preselected": false, "closed": false }),
            )
        });

    Ok(())
}

#[laravel::test]
async fn owners_revoke_their_own_tokens_and_nobody_elses(app: Application) -> laravel::Result<()> {
    let anna = mcp_user().await?;
    let bob = mcp_user().await?;
    issue(&app, &anna, &everyday("Anna")).await?;
    issue(&app, &bob, &everyday("Bob")).await?;
    let annas = tokens_of(&anna).await?.remove(0);
    let bobs = tokens_of(&bob).await?.remove(0);

    app.delete(route!(profile::mcp_tokens::destroy, &annas)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);
    app.delete(route!(profile::mcp_tokens::destroy, &bobs)?)
        .acting_as(&anna)
        .await
        .assert_not_found();

    let response = app
        .delete(route!(profile::mcp_tokens::destroy, &annas)?)
        .acting_as(&anna)
        .from(&route!(profile::edit)?)
        .await;
    response.assert_redirect_to(route!(profile::edit)?);
    assert_eq!(
        flashed(&response, "toast"),
        Some(json!({ "type": "success", "message": "Token revoked." }))
    );

    app.assert_database_missing("api_tokens", json!({ "id": annas.id }))
        .await;
    app.assert_database_has("api_tokens", json!({ "id": bobs.id })).await;

    Ok(())
}

#[laravel::test]
async fn administrators_see_and_revoke_an_accounts_tokens(app: Application) -> laravel::Result<()> {
    // As strong as the accounts it manages, which may use MCP.
    let admin = mcp_user().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let anna = mcp_user().await?;
    let bob = mcp_user().await?;
    issue(&app, &anna, &everyday("Anna")).await?;
    issue(&app, &bob, &everyday("Bob")).await?;
    let annas = tokens_of(&anna).await?.remove(0);
    let bobs = tokens_of(&bob).await?.remove(0);

    let queries = count_queries();
    app.get(route!(users::edit, &anna)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("mcp_tokens.tokens", 1)
        .equals("mcp_tokens.tokens.0.name", "Anna")
        .satisfies("mcp_tokens.tokens.0.revoke", |url: String| {
            url.ends_with(&format!("/administration/users/{}/mcp-tokens/{}", anna.id, annas.id))
        });
    let page_queries = queries.swap(0, Ordering::SeqCst);
    // One of them asks whether the manager's second factor is on.
    assert!(page_queries <= 13 + SESSION_READ, "{page_queries} queries");
    // More tokens, for other areas, cost the same.
    for number in 2..=4 {
        issue(&app, &anna, &everyday(&format!("Anna {number}"))).await?;
    }
    queries.store(0, Ordering::SeqCst);
    app.get(route!(users::edit, &anna)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("mcp_tokens.tokens", 4);
    assert_eq!(queries.swap(0, Ordering::SeqCst), page_queries);

    app.delete(route!(users::mcp_tokens::destroy, &anna, &annas)?)
        .acting_as(&anna)
        .await
        .assert_not_found();
    // Bob's token, named under Anna's account, is not found either.
    app.delete(route!(users::mcp_tokens::destroy, &anna, &bobs)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    let response = app
        .delete(route!(users::mcp_tokens::destroy, &anna, &annas)?)
        .acting_as(&admin)
        .from(&route!(users::edit, &anna)?)
        .await;
    response.assert_redirect_to(route!(users::edit, &anna)?);
    assert_eq!(
        flashed(&response, "toast"),
        Some(json!({ "type": "success", "message": "Token revoked." }))
    );
    app.assert_database_missing("api_tokens", json!({ "id": annas.id }))
        .await;
    app.assert_database_has("api_tokens", json!({ "id": bobs.id })).await;

    Ok(())
}

#[laravel::test]
async fn administrators_cant_reach_a_super_admins_tokens(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let boss = create!(User::factory().super_admin() { password: PASSWORD }).await?;
    app::testing::with_second_factor(&boss).await?;
    issue(&app, &boss, &everyday("Chef")).await?;
    let token = tokens_of(&boss).await?.remove(0);

    app.delete(route!(users::mcp_tokens::destroy, &boss, &token)?)
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.assert_database_has("api_tokens", json!({ "id": token.id })).await;

    Ok(())
}

// Over an account she may only look at, a token that exists answers as one that doesn't: whose a token is comes
// before whether she may change the account, so its sequential id tells her nothing.
#[laravel::test]
async fn a_token_is_revoked_only_through_its_holders_account(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let stronger = User::factory().create().await?;
    stronger.give_permission(&MANAGE_USERS).await?;
    stronger.give_permission(&MANAGE_ROLES).await?;
    let bob = mcp_user().await?;
    issue(&app, &bob, &everyday("Bob")).await?;
    let bobs = tokens_of(&bob).await?.remove(0);

    app.get(route!(users::edit, &stronger)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.locked", true);
    for id in [bobs.id, bobs.id + 1000] {
        app.delete(route!(users::mcp_tokens::destroy, &stronger, id)?)
            .acting_as(&admin)
            .await
            .assert_not_found();
    }
    app.assert_database_has("api_tokens", json!({ "id": bobs.id })).await;

    Ok(())
}

#[laravel::test]
async fn a_new_password_ends_the_accounts_tokens(app: Application) -> laravel::Result<()> {
    let anna = mcp_user().await?;
    let bob = mcp_user().await?;
    let tokens_of = async |user: &User| tokens_of(user).await.map(|tokens| tokens.len());

    // A password changed on the security page ends the account's tokens.
    app::testing::mcp_token(&anna, &[Area::Profile], false).await?;
    app.put("/profile/password")
        .with_cookies_from(&common::with_sudo(&app, &anna, PASSWORD).await)
        .acting_as(&anna)
        .json(json!({
            "password": "a new and long password",
            "password_confirmation": "a new and long password",
        }))
        .await
        .assert_no_content();
    assert_eq!(tokens_of(&anna).await?, 0);

    // ...and only hers: an administrator sets no password, so a save of the account, whatever it sends, leaves
    // everyone's tokens alone. Her account as a request after her new password reads it.
    let anna = User::query()
        .find(anna.id)
        .await?
        .ok_or_else(|| laravel::Error::msg("Anna is gone"))?;
    let admin = mcp_user().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    app::testing::mcp_token(&admin, &[Area::Profile], false).await?;
    app::testing::mcp_token(&bob, &[Area::Profile], false).await?;
    app::testing::mcp_token(&anna, &[Area::Profile], false).await?;
    app.put(route!(users::update, &anna)?)
        .acting_as(&admin)
        .form([
            ("name", anna.name.as_str()),
            ("email", anna.email.as_str()),
            ("is_active", "1"),
            ("password", "yet-another-new-password"),
            ("permissions[]", USE_MCP.name()),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);
    assert_eq!(tokens_of(&anna).await?, 1);
    assert_eq!(tokens_of(&admin).await?, 1);
    assert_eq!(tokens_of(&bob).await?, 1);

    // ...as does any other change.
    app.put(route!(users::update, &anna)?)
        .acting_as(&admin)
        .form([
            ("name", "Anna B."),
            ("email", anna.email.as_str()),
            ("is_active", "1"),
            ("permissions[]", USE_MCP.name()),
        ])
        .await
        .assert_redirect_to(route!(users::index)?);
    assert_eq!(tokens_of(&anna).await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_deleted_account_takes_its_tokens_along(_app: Application) -> laravel::Result<()> {
    let anna = mcp_user().await?;
    let bob = mcp_user().await?;
    app::testing::mcp_token(&anna, &[Area::Profile], false).await?;
    app::testing::mcp_token(&bob, &[Area::Profile], false).await?;

    User::find_or_fail(anna.id).await?.delete().await?;

    assert!(anna.tokens().await?.is_empty());
    assert!(!bob.tokens().await?.is_empty());

    Ok(())
}

/// A delete by query fires no event, so the listener can't catch it: whatever deletes accounts that way, now none, must
/// delete their tokens itself.
#[test]
fn every_delete_of_accounts_by_query_revokes_their_tokens() {
    fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    let mut files = Vec::new();
    sources(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let deleting: Vec<_> = files
        .iter()
        .filter_map(|path| Some((path, std::fs::read_to_string(path).ok()?)))
        .filter(|(_, code)| code.to_uppercase().contains("DELETE FROM USERS") || code.contains("User::query().delete"))
        .collect();

    for (path, code) in deleting {
        assert!(
            code.contains("revoke_tokens_of("),
            "{} deletes accounts without their tokens",
            path.display()
        );
    }
}

#[laravel::test]
async fn a_token_of_another_kind_of_holder_never_acts_as_the_user_with_the_same_key(
    app: Application,
) -> laravel::Result<()> {
    let user = mcp_user().await?;
    let token = app::testing::mcp_token(&user, &[Area::Profile], false).await?;
    app::testing::mcp(&app, &token, "ping", json!({})).await.assert_ok();

    // Now held by a service account that shares the user's key, the token must not act as the user.
    laravel::db::query!("UPDATE api_tokens SET holder_type = 'service'")
        .update()
        .await?;

    app::testing::mcp(&app, &token, "ping", json!({}))
        .await
        .assert_unauthorized();

    Ok(())
}

/// Hashes with one round more than tests usually do, as after raising `BCRYPT_ROUNDS`.
fn stronger_hashing() -> Application {
    app::testing::working_with([("BCRYPT_ROUNDS", "5")])
}

#[laravel::test(app = stronger_hashing)]
async fn signing_in_rehashes_the_password_and_keeps_the_tokens(app: Application) -> laravel::Result<()> {
    let mut anna = mcp_user().await?;
    // The same password, hashed with fewer rounds, as an older setting or a Laravel (PHP) application left it.
    update!(anna {
        password: PasswordHash::from("$2y$04$ZIzfRd1VAjlZUJZY1hJEWOi7et4onnrP.W6gewCSi2XESYh3JWK6m")
    })
    .await?;
    let token = app::testing::mcp_token(&anna, &[Area::Profile], false).await?;

    app.post(route!(sessions::store::<User>)?)
        .form([("email", anna.email.as_str()), ("password", PASSWORD)])
        .await
        .assert_authenticated_as(&anna);

    let rehashed = User::find_or_fail(anna.id).await?;
    assert!(
        rehashed.password.as_str().starts_with("$2y$05$"),
        "{}",
        rehashed.password.as_str()
    );
    assert_eq!(tokens_of(&anna).await?.len(), 1);
    app::testing::mcp(&app, &token, "tools/list", json!({}))
        .await
        .assert_ok();

    Ok(())
}

// A name the list would show as something else, or not at all, is refused in the person's language, by the form's own
// rule before the package's.
#[laravel::test(app = app::testing::in_german)]
async fn a_token_name_holds_no_invisible_characters(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;

    issue(&app, &user, &everyday("Lap\u{200b}top"))
        .await?
        .assert_invalid_messages(&[(
            "name",
            "Das Feld Name darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.",
        )]);
    app.post(route!(profile::mcp_tokens::store)?)
        .acting_as(&user)
        .header("accept-language", "en")
        .form(everyday("Lap\u{202e}top"))
        .await
        .assert_invalid_messages(&[("name", "The name field can't contain control or invisible characters.")]);
    assert!(tokens_of(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_token_works_only_under_the_applications_own_name(app: Application) -> laravel::Result<()> {
    let user = mcp_user().await?;
    let token = mcp_token(&user, &[Area::Profile], true).await?;

    mcp_at(&app, "localhost", &token, "tools/list", json!({}))
        .await
        .assert_ok();
    // A page elsewhere that points its own name at this server sends that name.
    let elsewhere = mcp_at(&app, "rebound.example", &token, "tools/list", json!({})).await;
    // A build with tenants turns it away before the endpoint: no tenant answers at that name.
    if cfg!(feature = "tenancy") {
        elsewhere.assert_not_found();
    } else {
        elsewhere.assert_forbidden();
    }

    Ok(())
}
