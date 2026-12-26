mod common;

use app::features::MailStatus;
use app::http::handlers::{profile, users};
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::{StoredLocale, User};
use app::permissions::MANAGE_USERS;
#[cfg(feature = "mcp")]
use app::permissions::USE_MCP;
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token, mcp_tools};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::HasPermissions;

async fn super_admin() -> laravel::Result<User> {
    User::factory().super_admin().with_second_factor().create().await
}

async fn is_super_admin(user: &User) -> laravel::Result<bool> {
    Ok(User::find_or_fail(user.id).await?.is_super_admin)
}

#[laravel::test]
async fn a_super_admin_makes_someone_super_admin_and_takes_it_back(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let ada = User::factory().create().await?;
    let page = route!(users::edit, &ada)?;
    let switch = route!(users::super_admin::store, &ada)?;

    app.post(&switch)
        .with_cookies_from(&common::with_sudo(&app, &operator, "password").await)
        .acting_as(&operator)
        .from(&page)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("users/Form")
        .equals("super_admin.granted", true)
        .flash(
            "toast",
            json!({ "type": "success", "message": "The user is now a super admin." }),
        );

    assert!(is_super_admin(&ada).await?);

    app.delete(&switch)
        .with_cookies_from(&common::with_sudo(&app, &operator, "password").await)
        .acting_as(&operator)
        .from(&page)
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("super_admin.granted", false)
        .flash(
            "toast",
            json!({ "type": "success", "message": "The user is no longer a super admin." }),
        );

    assert!(!is_super_admin(&ada).await?);

    Ok(())
}

// Giving or taking access in the browser needs whoever does it to have confirmed who they are.
#[laravel::test]
async fn switching_needs_the_operators_sudo(app: Application) -> laravel::Result<()> {
    let ada = User::factory().create().await?;
    let bob = super_admin().await?;

    for (locale, required) in [
        ("de", "Bestätige zuerst dein Passwort."),
        ("en", "Confirm your password first."),
    ] {
        let operator = create!(User::factory().super_admin() { locale: StoredLocale::stored(locale) }).await?;
        app::testing::with_second_factor(&operator).await?;
        for (target, granting) in [(&ada, true), (&bob, false)] {
            let switch = route!(users::super_admin::store, target)?;
            let request = if granting {
                app.post(&switch)
            } else {
                app.delete(&switch)
            };

            request
                .acting_as(&operator)
                .await
                .assert_invalid_messages(&[("confirmation", required)]);
        }
    }

    assert!(!is_super_admin(&ada).await?);
    assert!(is_super_admin(&bob).await?);

    Ok(())
}

#[laravel::test]
async fn guests_and_everyone_but_super_admins_find_no_switch(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let ada = User::factory().create().await?;
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;

    for target in [&ada, &operator] {
        let switch = route!(users::super_admin::store, target)?;

        app.post(&switch).await.assert_redirect_to("/login");
        app.delete(&switch).await.assert_redirect_to("/login");

        for someone in [&admin, &ada] {
            app.post(&switch).acting_as(someone).await.assert_not_found();
            app.delete(&switch).acting_as(someone).await.assert_not_found();
        }
    }

    assert!(!is_super_admin(&ada).await?);
    assert!(!is_super_admin(&admin).await?);
    assert!(is_super_admin(&operator).await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn nobody_switches_their_own_account_in_either_language(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let switch = route!(users::super_admin::store, &operator)?;

    app.delete(&switch)
        .acting_as(&operator)
        .await
        .assert_invalid_messages(&[("super_admin", "Du kannst dein eigenes Super-Admin-Recht nicht ändern.")]);

    app.post(&switch)
        .acting_as(&operator)
        .header("accept-language", "en")
        .await
        .assert_invalid_messages(&[("super_admin", "You cannot change your own super admin right.")]);

    // A refused switch confirms nothing.
    app.delete(&switch)
        .acting_as(&operator)
        .from(&route!(users::edit, &operator)?)
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("toast");

    assert!(is_super_admin(&operator).await?);

    Ok(())
}

#[laravel::test]
async fn an_unknown_user_is_not_found(app: Application) -> laravel::Result<()> {
    app.post("/administration/users/999999/super-admin")
        .acting_as(&super_admin().await?)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn no_other_form_hands_out_super_admin(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    let _mail = mail::fake();
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;

    app.put(route!(users::update, &admin)?)
        .acting_as(&admin)
        .json(json!({
            "name": admin.name,
            "email": admin.email,
            "is_active": true,
            "is_super_admin": true,
            "permissions": [MANAGE_USERS.name()],
        }))
        .await
        .assert_redirect_to(route!(users::index)?);

    app.post(route!(users::store)?)
        .with_cookies_from(&common::with_sudo(&app, &admin, "password").await)
        .acting_as(&admin)
        .json(json!({
            "name": "New",
            "email": "new@example.com",
            "is_super_admin": true,
        }))
        .await
        .assert_redirect_to(route!(users::index)?);

    app.put(route!(profile::update)?)
        .acting_as(&admin)
        .json(json!({ "name": "Ich", "email": admin.email, "is_super_admin": true }))
        .await
        .assert_redirect();

    assert!(!is_super_admin(&admin).await?);
    app.assert_database_has("users", json!({ "email": "new@example.com", "is_super_admin": false }))
        .await;

    Ok(())
}

#[laravel::test]
async fn saving_a_super_admins_page_keeps_the_right(app: Application) -> laravel::Result<()> {
    let operator = super_admin().await?;
    let other = super_admin().await?;

    app.put(route!(users::update, &other)?)
        .acting_as(&operator)
        .json(json!({ "name": "Andere", "email": other.email, "is_active": true, "is_super_admin": false }))
        .await
        .assert_redirect_to(route!(users::index)?);

    assert!(is_super_admin(&other).await?);

    Ok(())
}

// A token can't grant the super admin right: no MCP tool reaches the switch, and the action refuses a token too. A
// token comes only with a real MCP call, so the call is where to look.
#[cfg(feature = "mcp")]
#[laravel::test]
async fn no_token_makes_a_super_admin(app: Application) -> laravel::Result<()> {
    let sam = super_admin().await?;
    sam.give_permission(&USE_MCP).await?;
    sam.give_permission(&MANAGE_USERS).await?;
    let ada = User::factory().create().await?;
    let token = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;

    let saved = mcp_call(
        &app,
        &token,
        "users_update",
        json!({ "user": ada.id, "name": "Ada", "is_super_admin": true }),
    )
    .await;

    assert_eq!(
        saved["structuredContent"]["errors"],
        json!({ "is_super_admin": ["The tool has no such field."] }),
        "{saved}"
    );
    assert!(!is_super_admin(&ada).await?);
    assert!(
        mcp_tools(&app, &token)
            .await
            .iter()
            .all(|tool| !tool.contains("super_admin_grant") && !tool.contains("super_admin_switch")),
    );

    Ok(())
}
