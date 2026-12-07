//! Everyone's security log in the browser, as the administration shows it: super admins stay hidden from those who
//! don't see them, as in the user list and through MCP.

use app::models::User;
use app::permissions::MANAGE_USERS;
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_permissions::HasPermissions;
use serde_json::{Value, json};

/// Mia manages users, with a second factor; Root, a super admin, signed in and reset Mia's second factor with token 5.
async fn root_and_mia() -> laravel::Result<(User, User)> {
    let root = create!(User::factory().super_admin() { name: "Root", email: "geheim-root@example.com" }).await?;
    app::testing::with_second_factor(&root).await?;
    let mia = create!(User::factory() { name: "Mia", email: "mia@example.com" }).await?;
    mia.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&mia).await?;
    db::query!(
        "INSERT INTO authentication_events (user_id, kind, ip, created_at) VALUES ({root.id}, 'signed_in', '203.0.113.9', now())"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO authentication_events (user_id, by_user_id, by_token_id, kind, created_at)
            VALUES ({mia.id}, {root.id}, 5, 'two_factor_reset', now())"
    )
    .update()
    .await?;

    Ok((root, mia))
}

fn user_ids(response: &TestResponse) -> Vec<i64> {
    response.json()["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["user_id"].as_i64())
        .collect()
}

#[laravel::test(app = app::testing::working)]
async fn a_customer_administrator_doesnt_see_the_super_admins_in_everyones_log(
    app: Application,
) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let (root, mia) = root_and_mia().await?;

    // The page lists Mia's entry, without who reset her factor, and names no super admin...
    let page = app.get("/administration/security-log").acting_as(&mia).await;
    page.assert_inertia()
        .component("vendor/authentication/admin/SecurityLog")
        .has_count("entries", 1)
        .equals("entries.0.email", "mia@example.com")
        .equals("entries.0.by_someone_else", true);
    page.assert_dont_see("geheim-root@example.com")
        .assert_dont_see("203.0.113.9");

    // ...the super admin's own entries aren't found...
    app.get(format!("/administration/security-log?user={}", root.id))
        .acting_as(&mia)
        .await
        .assert_not_found();

    // ...as little as an account that doesn't exist, so trying keys tells nothing...
    app.get("/administration/security-log?user=999999")
        .acting_as(&mia)
        .await
        .assert_not_found();

    // ...and JSON says the same.
    let listed = app
        .get("/administration/security-log")
        .acting_as(&mia)
        .header("accept", "application/json")
        .await;
    assert_eq!(user_ids(&listed), [mia.id]);
    let entry = &listed.json()["data"][0];
    assert_eq!(entry["by_user_id"], Value::Null);
    assert_eq!(entry["by_token_id"], Value::Null);
    assert_eq!(entry["by_someone_else"], json!(true));

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_super_admin_sees_every_account_and_who_acted(app: Application) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let (root, mia) = root_and_mia().await?;

    let page = app.get("/administration/security-log").acting_as(&root).await;
    page.assert_inertia()
        .has_count("entries", 2)
        .equals("entries.1.email", "geheim-root@example.com");
    app.get(format!("/administration/security-log?user={}", root.id))
        .acting_as(&root)
        .await
        .assert_inertia()
        .equals("account", "geheim-root@example.com");
    let listed = app
        .get("/administration/security-log")
        .acting_as(&root)
        .header("accept", "application/json")
        .await;
    assert_eq!(user_ids(&listed), [mia.id, root.id]);
    assert_eq!(listed.json()["data"][0]["by_user_id"], json!(root.id));

    Ok(())
}
