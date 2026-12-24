#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::{StoredLocale, User};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, names};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role, roles};

/// A role manager without a language of their own, so `accept-language` picks the messages' language.
async fn admin() -> laravel::Result<User> {
    User::factory()
        .with_permissions([MANAGE_USERS, MANAGE_ROLES])
        .with_second_factor()
        .create()
        .await
}

/// "Vertrieb", granting nothing yet, and Bob, who holds it.
async fn sales_held_by_bob() -> laravel::Result<(Role, User)> {
    let sales = create!(Role { name: "Vertrieb" }).await?;
    let bob = create!(User::factory() { name: "Bob", email: "bob@example.com" }).await?;
    bob.assign_role(&sales).await?;

    Ok((sales, bob))
}

fn granting_users(password: Option<&str>) -> serde_json::Value {
    json!({ "name": "Vertrieb", "permissions": [MANAGE_USERS.name()], "current_password": password })
}

#[laravel::test]
async fn the_role_page_asks_for_the_password_before_changing_what_people_hold(app: Application) -> laravel::Result<()> {
    let admin = create!(User::factory() { locale: StoredLocale::stored("de") }).await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    admin.give_permission(&MANAGE_ROLES).await?;
    let (sales, bob) = sales_held_by_bob().await?;

    app.put(format!("/administration/roles/{}", sales.id))
        .acting_as(&admin)
        .json(json!({ "name": "Vertrieb", "permissions": [MANAGE_USERS.name(), MANAGE_ROLES.name()] }))
        .await
        .assert_invalid_messages(&[(
            "current_password",
            "Bestätige Änderungen an Zugriffsrechten mit deinem Passwort.",
        )]);

    assert!(!bob.has_permission(&MANAGE_USERS).await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_role_people_hold_changes_only_with_the_right_password(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let (sales, bob) = sales_held_by_bob().await?;
    let url = route!(roles::update, &sales)?;

    app.put(&url)
        .acting_as(&admin)
        .header("accept-language", "en")
        .json(granting_users(None))
        .await
        .assert_invalid_messages(&[("current_password", "Confirm changes to access with your password.")]);
    app.put(&url)
        .acting_as(&admin)
        .json(granting_users(Some("falsch")))
        .await
        .assert_invalid_messages(&[("current_password", "Das Passwort stimmt nicht.")]);
    app.put(&url)
        .acting_as(&admin)
        .header("accept-language", "en")
        .json(granting_users(Some("falsch")))
        .await
        .assert_invalid_messages(&[("current_password", "The password is incorrect.")]);
    assert_eq!(names(&sales.permissions().await?), Vec::<String>::new());

    app.put(&url)
        .acting_as(&admin)
        .form([
            ("name", "Vertrieb"),
            ("permissions[]", MANAGE_USERS.name()),
            ("current_password", "password"),
        ])
        .await
        .assert_redirect_to(&route!(roles::index)?);

    assert_eq!(names(&sales.permissions().await?), [MANAGE_USERS.name()]);
    assert!(bob.has_permission(&MANAGE_USERS).await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn deleting_a_role_people_hold_takes_the_password(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let (sales, bob) = sales_held_by_bob().await?;
    sales.grant(&MANAGE_USERS).await?;
    let url = route!(roles::destroy, &sales)?;

    app.delete(&url).acting_as(&admin).await.assert_invalid_messages(&[(
        "current_password",
        "Bestätige Änderungen an Zugriffsrechten mit deinem Passwort.",
    )]);
    app.delete(&url)
        .acting_as(&admin)
        .form([("current_password", "falsch")])
        .await
        .assert_invalid_messages(&[("current_password", "Das Passwort stimmt nicht.")]);
    app.assert_model_exists(&sales).await;

    app.delete(&url)
        .acting_as(&admin)
        .form([("current_password", "password")])
        .await
        .assert_redirect_to(&route!(roles::index)?);

    app.assert_model_missing(&sales).await;
    assert!(!bob.has_permission(&MANAGE_USERS).await?);

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn wrong_passwords_on_the_role_page_count_against_the_same_limit_as_everywhere(
    app: Application,
) -> laravel::Result<()> {
    // The throttle gives tries back as time passes, which a slow run would otherwise reach.
    app.freeze_time();
    let admin = admin().await?;
    let (sales, _) = sales_held_by_bob().await?;

    // Six wrong tries in a minute from one address use up what the throttle allows.
    for _ in 0..6 {
        app.put(route!(roles::update, &sales)?)
            .acting_as(&admin)
            .json(granting_users(Some("falsch")))
            .await
            .assert_invalid(&["current_password"]);
    }

    // Confirming who one is for the security page waits as well, even with the right password.
    app.post("/profile/confirm-password")
        .acting_as(&admin)
        .json(json!({ "password": "password" }))
        .await
        .assert_status(429);
    app.put(route!(roles::update, &sales)?)
        .acting_as(&admin)
        .json(granting_users(Some("password")))
        .await
        .assert_invalid_messages(&[("current_password", "Zu viele falsche Passwörter. Bitte in ")]);

    assert_eq!(names(&sales.permissions().await?), Vec::<String>::new());

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app::testing::in_german)]
async fn a_role_only_a_service_account_holds_changes_only_with_the_password(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let machines = create!(Role { name: "Maschinen" }).await?;
    let robo = create!(ServiceAccount::factory() { name: "Robo" }).await?;
    robo.assign_role(&machines).await?;
    let url = route!(roles::update, &machines)?;
    let granting = |password: Option<&str>| json!({ "name": "Maschinen", "permissions": [MANAGE_USERS.name()], "current_password": password });

    app.put(&url)
        .acting_as(&admin)
        .json(granting(None))
        .await
        .assert_invalid_messages(&[(
            "current_password",
            "Bestätige Änderungen an Zugriffsrechten mit deinem Passwort.",
        )]);
    app.delete(route!(roles::destroy, &machines)?)
        .acting_as(&admin)
        .await
        .assert_invalid_messages(&[(
            "current_password",
            "Bestätige Änderungen an Zugriffsrechten mit deinem Passwort.",
        )]);
    assert!(!robo.has_permission(&MANAGE_USERS).await?);

    app.put(&url)
        .acting_as(&admin)
        .json(granting(Some("password")))
        .await
        .assert_ok();
    assert_eq!(names(&machines.permissions().await?), [MANAGE_USERS.name()]);

    Ok(())
}
