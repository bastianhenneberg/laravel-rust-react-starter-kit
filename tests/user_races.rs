//! Someone made super admin while a manager of users changes and deletes their account: whether the manager may is
//! decided on the account as it is once it is theirs to change.

mod common;
mod races;

use app::http::handlers::users;
use app::models::User;
use app::permissions::MANAGE_USERS;
use laravel::model::create;
use laravel::testing::prelude::*;
use races::{Race, database_server, hold_until, on_fresh_database};

const PASSWORD: &str = "mein-langes-passwort";

// Ada's row is held by whoever makes her a super admin. Wanda's save and her deletion come while Ada still is an
// account like any other, wait for the row, and find an account hidden from Wanda.
#[laravel::test(app = database_server)]
async fn a_new_super_admin_is_neither_moved_nor_deleted_by_a_manager(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_promoted", async |own| {
        let wanda = create!(
            User::factory()
                .with_permissions([MANAGE_USERS])
                .with_second_factor() { name: "Wanda", password: PASSWORD }
        )
        .await?;
        let ada = create!(User::factory() { name: "Ada", email: "ada@example.com" }).await?;
        let browser = common::with_sudo(own, &wanda, PASSWORD).await;
        let race = Race::with_second_side(1);

        let promotion = format!(
            "SELECT id FROM users WHERE id = {id} FOR UPDATE; UPDATE users SET is_super_admin = true WHERE id = {id}",
            id = ada.id
        );
        let held = hold_until(&promotion, &race);
        let moving = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.put(route!(users::update, &ada)?)
                    .with_cookies_from(&browser)
                    .acting_as(&wanda)
                    .form([("name", "Ada"), ("email", "wanda+ada@example.com")])
                    .await,
            )
        };
        let deleting = async {
            race.waited_for.wait().await?;
            let request = own
                .delete(route!(users::destroy, &ada)?)
                .with_cookies_from(&browser)
                .acting_as(&wanda);
            Ok::<_, laravel::Error>(race.second_side(request.into_future()).await)
        };
        let (held, moved, deleted) = laravel::task::join!(held, moving, deleting);
        held?;

        moved?.assert_not_found();
        deleted?.assert_not_found();
        own.assert_database_has(
            "users",
            json!({ "id": ada.id, "email": "ada@example.com", "is_super_admin": true }),
        )
        .await;

        Ok(())
    })
    .await
}
