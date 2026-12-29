//! Someone made super admin or given a permission while a manager of users changes and deletes their account: whether
//! the manager may is decided on the account as it is once it is theirs to change, and their save changes only what
//! they changed on the account they saw. The super admin switch, clicked twice at once, switches once.

mod common;
mod races;

use app::http::handlers::users;
#[cfg(feature = "mcp")]
use app::mcp::Area;
use app::models::User;
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, VIEW_AUDIT};
use app::testing::audit_trail;
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role};
use races::{Race, database_server, hold_after, hold_until, on_fresh_database};

const PASSWORD: &str = "mein-langes-passwort";

/// Wanda, who manages users, gives Ada another address and deletes her while `raise`, given Ada's ID, changes what Ada
/// is and holds her row. Both requests come while Ada still is an account Wanda may change, and wait for the row. What
/// each answers, once Ada is seen to be there still, with her address.
async fn changed_and_deleted_during(
    own: &Application,
    raise: impl Fn(i64) -> String,
) -> laravel::Result<[TestResponse; 2]> {
    let wanda = create!(
        User::factory()
            .with_permissions([MANAGE_USERS])
            .with_second_factor() { name: "Wanda", password: PASSWORD }
    )
    .await?;
    let ada = create!(User::factory() { name: "Ada", email: "ada@example.com" }).await?;
    let browser = common::with_sudo(own, &wanda, PASSWORD).await;
    let race = Race::with_second_side(1);

    let raising = format!(
        "SELECT id FROM users WHERE id = {} FOR UPDATE; {}",
        ada.id,
        raise(ada.id)
    );
    let held = hold_until(&raising, &race);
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
    own.assert_database_has("users", json!({ "id": ada.id, "email": "ada@example.com" }))
        .await;

    Ok([moved?, deleted?])
}

#[laravel::test(app = database_server)]
async fn a_new_super_admin_is_neither_moved_nor_deleted_by_a_manager(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_promoted", async |own| {
        let answers = changed_and_deleted_during(own, |ada| {
            format!("UPDATE users SET is_super_admin = true WHERE id = {ada}")
        })
        .await?;

        // Hidden from Wanda, as every super admin is.
        for answer in answers {
            answer.assert_not_found();
        }

        Ok(())
    })
    .await
}

#[laravel::test(app = database_server)]
async fn an_account_given_more_than_its_manager_holds_is_neither_moved_nor_deleted(
    _server: Application,
) -> laravel::Result<()> {
    on_fresh_database("user_races_granted", async |own| {
        let answers = changed_and_deleted_during(own, |ada| {
            let permission = MANAGE_ROLES.name();
            format!("INSERT INTO user_permissions (user_id, permission) VALUES ({ada}, '{permission}')")
        })
        .await?;

        for answer in answers {
            answer.assert_forbidden();
        }

        Ok(())
    })
    .await
}

// Sam sees super admins, so what stops Sam's token isn't the policy: only a person in the browser switches a super
// admin off or deletes one.
#[cfg(feature = "mcp")]
#[laravel::test(app = database_server)]
async fn a_token_neither_switches_off_nor_deletes_a_new_super_admin(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_token", async |own| {
        let sam = User::factory().super_admin().with_second_factor().create().await?;
        let token = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;

        for (tool, change) in [("users_update", json!({ "name": "Ada", "is_active": false })), ("users_delete", json!({}))] {
            let ada = create!(User::factory() { name: "Ada" }).await?;
            let mut arguments = change;
            arguments["user"] = json!(ada.id);
            let race = Race::with_second_side(0);
            let promotion = format!(
                "SELECT id FROM users WHERE id = {id} FOR UPDATE; UPDATE users SET is_super_admin = true WHERE id = {id}",
                id = ada.id
            );
            let held = hold_until(&promotion, &race);
            let calling = async {
                race.holding.wait().await?;
                Ok::<_, laravel::Error>(mcp_call(own, &token, tool, arguments).await)
            };
            let (held, answer) = laravel::task::join!(held, calling);
            held?;

            let answer = answer?;
            assert_eq!(answer["isError"], json!(true), "{tool}: {answer}");
            own.assert_database_has("users", json!({ "id": ada.id, "is_active": true })).await;
        }

        Ok(())
    })
    .await
}

/// What the audit log says was changed on `user` after it was made, field by field.
async fn changes_logged(
    reader: &User,
    user: &User,
) -> laravel::Result<Vec<(String, Option<serde_json::Value>, Option<serde_json::Value>)>> {
    Ok(audit_trail(reader, "user", user.id)
        .await?
        .into_iter()
        .filter(|entry| entry.action == "updated")
        .flat_map(|entry| entry.changes)
        .map(|change| (change.field, change.old, change.new))
        .collect())
}

// The form sends Ada as Wanda saw her, switched on and with her old address, while someone switches her off, renames
// her and moves her address: Wanda's new name replaces theirs, and the rest stays as they left it.
#[laravel::test(app = database_server)]
async fn a_form_changes_only_the_name_of_an_account_changed_meanwhile(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_form", async |own| {
        let sam = User::factory().super_admin().create().await?;
        let wanda = User::factory()
            .with_permissions([MANAGE_USERS])
            .with_second_factor()
            .create()
            .await?;
        let ada = create!(User::factory() { name: "Ada", email: "ada@example.com" }).await?;
        let race = Race::with_second_side(0);
        let change = format!(
            "UPDATE users SET is_active = false, name = 'Ada Lovelace', email = 'lovelace@example.com' WHERE id = {}",
            ada.id
        );

        let held = hold_until(&change, &race);
        let saving = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.put(route!(users::update, &ada)?)
                    .acting_as(&wanda)
                    .form([("name", "Ada Byron"), ("email", "ada@example.com"), ("is_active", "1")])
                    .await,
            )
        };
        let (held, saved) = laravel::task::join!(held, saving);
        held?;

        saved?.assert_redirect_to(route!(users::index)?);
        own.assert_database_has(
            "users",
            json!({ "id": ada.id, "name": "Ada Byron", "email": "lovelace@example.com", "is_active": false }),
        )
        .await;
        assert_eq!(
            changes_logged(&sam, &ada).await?,
            [("name".to_owned(), Some(json!("Ada Lovelace")), Some(json!("Ada Byron")))]
        );

        Ok(())
    })
    .await
}

// Meanwhile Ada is switched off, renamed and made super admin. Sam's token sends her as it saw her, with a new name or
// the one it saw: it changes only the name, and only when it gives another, and answers with Ada as she is saved.
#[cfg(feature = "mcp")]
#[laravel::test(app = database_server)]
async fn a_token_changes_only_what_it_changed_and_answers_with_the_account_as_saved(
    _server: Application,
) -> laravel::Result<()> {
    on_fresh_database("user_races_answer", async |own| {
        let sam = User::factory().super_admin().with_second_factor().create().await?;
        let token = mcp_token(&sam, &[Area::Users, Area::SuperAdmin], false).await?;

        for (sent, saved) in [("Ada Byron", "Ada Byron"), ("Ada", "Ada Lovelace")] {
            let ada = create!(User::factory() { name: "Ada" }).await?;
            let race = Race::with_second_side(0);
            let change = format!(
                "UPDATE users SET is_active = false, name = 'Ada Lovelace', is_super_admin = true WHERE id = {}",
                ada.id
            );
            let held = hold_until(&change, &race);
            let calling = async {
                race.holding.wait().await?;
                let arguments = json!({ "user": ada.id, "name": sent, "is_active": true });
                Ok::<_, laravel::Error>(mcp_call(own, &token, "users_update", arguments).await)
            };
            let (held, answer) = laravel::task::join!(held, calling);
            held?;

            let answer = answer?;
            assert_eq!(answer["isError"], json!(false), "{sent}: {answer}");
            let user = &answer["structuredContent"]["user"];
            assert_eq!(
                (&user["name"], &user["is_active"], &user["is_super_admin"]),
                (&json!(saved), &json!(false), &json!(true)),
                "{sent}: {answer}"
            );
            own.assert_database_has(
                "users",
                json!({ "id": ada.id, "name": saved, "is_active": false, "is_super_admin": true }),
            )
            .await;
            let renamed = (sent != "Ada").then(|| ("name".to_owned(), Some(json!("Ada Lovelace")), Some(json!(sent))));
            assert_eq!(changes_logged(&sam, &ada).await?, Vec::from_iter(renamed), "{sent}");
        }

        Ok(())
    })
    .await
}

// Sam's token only gives Ada another name while someone switches her off: it doesn't switch her back on, so nothing
// stops it, and she stays off, as the answer says and without the log naming Sam's token for it.
#[cfg(feature = "mcp")]
#[laravel::test(app = database_server)]
async fn a_token_renames_an_account_switched_off_meanwhile(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_renamed", async |own| {
        let sam = User::factory().super_admin().with_second_factor().create().await?;
        let token = mcp_token(&sam, &[Area::Users], false).await?;
        let ada = create!(User::factory() { name: "Ada" }).await?;
        let race = Race::with_second_side(0);
        let switching_off = format!("UPDATE users SET is_active = false WHERE id = {}", ada.id);

        let held = hold_until(&switching_off, &race);
        let calling = async {
            race.holding.wait().await?;
            let arguments = json!({ "user": ada.id, "name": "Ada Byron" });
            Ok::<_, laravel::Error>(mcp_call(own, &token, "users_update", arguments).await)
        };
        let (held, answer) = laravel::task::join!(held, calling);
        held?;

        let answer = answer?;
        assert_eq!(answer["isError"], json!(false), "{answer}");
        assert_eq!(
            answer["structuredContent"]["user"]["is_active"],
            json!(false),
            "{answer}"
        );
        own.assert_database_has(
            "users",
            json!({ "id": ada.id, "name": "Ada Byron", "is_active": false }),
        )
        .await;
        assert_eq!(
            changes_logged(&sam, &ada).await?,
            [("name".to_owned(), Some(json!("Ada")), Some(json!("Ada Byron")))]
        );

        Ok(())
    })
    .await
}

// Wanda's form switches Ada off and leaves out what Wanda didn't change, while someone renames Ada and moves her
// address: their name and address stay, and the audit log names only what Wanda changed.
#[laravel::test(app = database_server)]
async fn a_form_leaves_a_name_and_address_changed_meanwhile_as_they_are(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_left_out", async |own| {
        let sam = User::factory().super_admin().create().await?;
        let wanda = User::factory()
            .with_permissions([MANAGE_USERS])
            .with_second_factor()
            .create()
            .await?;
        let ada = create!(User::factory() { name: "Ada", email: "ada@example.com" }).await?;
        let race = Race::with_second_side(0);
        let change = format!(
            "UPDATE users SET name = 'Ada Lovelace', email = 'lovelace@example.com' WHERE id = {}",
            ada.id
        );

        let held = hold_until(&change, &race);
        let saving = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.put(route!(users::update, &ada)?)
                    .acting_as(&wanda)
                    .json(json!({ "is_active": false }))
                    .await,
            )
        };
        let (held, saved) = laravel::task::join!(held, saving);
        held?;

        saved?.assert_redirect_to(route!(users::index)?);
        own.assert_database_has(
            "users",
            json!({ "id": ada.id, "name": "Ada Lovelace", "email": "lovelace@example.com", "is_active": false }),
        )
        .await;
        assert_eq!(
            changes_logged(&sam, &ada).await?,
            [("is_active".to_owned(), Some(json!(true)), Some(json!(false)))]
        );

        Ok(())
    })
    .await
}

// Wanda's form gives Ada Sales and takes Ops, gives her a permission and takes one, against what it showed. Meanwhile
// someone gives Ada Support and another permission and takes Billing, holding her access until the save waits: the save
// applies only Wanda's changes, to what Ada holds by then, and logs only them.
#[laravel::test(app = database_server)]
async fn a_form_changes_only_the_roles_and_permissions_it_changed(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_access", async |own| {
        let sam = User::factory().super_admin().create().await?;
        let wanda = create!(
            User::factory()
                .with_permissions([MANAGE_USERS, MANAGE_ROLES, VIEW_AUDIT])
                .with_second_factor() { password: PASSWORD }
        )
        .await?;
        let sales = create!(Role { name: "Sales" }).await?;
        let support = create!(Role { name: "Support" }).await?;
        let billing = create!(Role { name: "Billing" }).await?;
        let ops = create!(Role { name: "Ops" }).await?;
        let ada = create!(User::factory() { name: "Ada" }).await?;
        ada.sync_access(&[billing.clone(), ops.clone()], &[VIEW_AUDIT]).await?;
        let browser = common::with_sudo(own, &wanda, PASSWORD).await;
        let race = Race::with_second_side(0);

        let held = hold_after(
            async || {
                ada.assign_role(&support).await?;
                ada.remove_role(&billing).await?;
                ada.give_permission(&MANAGE_USERS).await
            },
            &race,
        );
        let saving = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.put(route!(users::update, &ada)?)
                    .with_cookies_from(&browser)
                    .acting_as(&wanda)
                    .json(json!({
                        "roles": [billing.id, sales.id],
                        "roles_seen": [billing.id, ops.id],
                        "permissions": [MANAGE_ROLES.name()],
                        "permissions_seen": [VIEW_AUDIT.name()],
                    }))
                    .await,
            )
        };
        let (held, saved) = laravel::task::join!(held, saving);
        held?;

        saved?.assert_redirect_to(route!(users::index)?);
        let roles: Vec<String> = ada.roles().await?.into_iter().map(|role| role.name).collect();
        assert_eq!(roles, ["Sales", "Support"]);
        assert_eq!(
            ada.direct_permissions().await?,
            [MANAGE_USERS, MANAGE_ROLES].into_iter().collect()
        );
        // The newest entry first: Wanda's, one for both.
        let logged = changes_logged(&sam, &ada).await?;
        assert_eq!(
            logged[..2],
            [
                (
                    "roles".to_owned(),
                    Some(json!(["Ops", "Support"])),
                    Some(json!(["Sales", "Support"]))
                ),
                (
                    "direct_permissions".to_owned(),
                    Some(json!([MANAGE_USERS.name(), VIEW_AUDIT.name()])),
                    Some(json!([MANAGE_ROLES.name(), MANAGE_USERS.name()]))
                ),
            ],
            "{logged:?}"
        );

        Ok(())
    })
    .await
}

// Wanda's form adds Billing, which Ada already holds: no change of access, so it saves without the confirmation. When
// someone takes Billing while the save waits, the same form would give it back: then it needs the confirmation, and
// without one nothing is saved.
#[laravel::test(app = database_server)]
async fn a_form_that_becomes_a_change_of_access_meanwhile_needs_the_confirmation(
    _server: Application,
) -> laravel::Result<()> {
    on_fresh_database("user_races_confirmation", async |own| {
        let wanda = User::factory()
            .with_permissions([MANAGE_USERS])
            .with_second_factor()
            .create()
            .await?;
        let billing = create!(Role { name: "Billing" }).await?;
        let ada = create!(User::factory() { name: "Ada" }).await?;
        ada.assign_role(&billing).await?;
        let unconfirmed = async |name: &str| -> laravel::Result<TestResponse> {
            Ok(own
                .put(route!(users::update, &ada)?)
                .acting_as(&wanda)
                .header("accept-language", "en")
                .json(json!({ "name": name, "roles": [billing.id], "roles_seen": [] }))
                .await)
        };

        unconfirmed("Ada Lovelace")
            .await?
            .assert_redirect_to(route!(users::index)?);

        let race = Race::with_second_side(0);
        let held = hold_after(async || ada.remove_role(&billing).await, &race);
        let saving = async {
            race.holding.wait().await?;
            unconfirmed("Ada Byron").await
        };
        let (held, refused) = laravel::task::join!(held, saving);
        held?;

        refused?.assert_invalid_messages(&[("confirmation", "Confirm your password first.")]);
        assert!(ada.roles().await?.is_empty());
        own.assert_database_has("users", json!({ "id": ada.id, "name": "Ada Lovelace" }))
            .await;

        Ok(())
    })
    .await
}

// Sam and Tess click the super admin switch of Ada at the same moment, both on a page that showed the other state: the
// later click finds it done, and the log tells it once.
#[laravel::test(app = database_server)]
async fn a_super_admin_switched_twice_at_once_is_logged_once(_server: Application) -> laravel::Result<()> {
    on_fresh_database("user_races_switch", async |own| {
        let sam = create!(User::factory().super_admin().with_second_factor() { password: PASSWORD }).await?;
        let tess = create!(User::factory().super_admin().with_second_factor() { password: PASSWORD }).await?;
        let browser_of_sam = common::with_sudo(own, &sam, PASSWORD).await;
        let browser_of_tess = common::with_sudo(own, &tess, PASSWORD).await;
        let ada = create!(User::factory() { name: "Ada" }).await?;
        let switch = route!(users::super_admin::store, &ada)?;

        for granting in [true, false] {
            let race = Race::with_second_side(1);
            let row = format!("SELECT id FROM users WHERE id = {} FOR UPDATE", ada.id);
            let held = hold_until(&row, &race);
            let click = async |who: &User, browser: &TestResponse| {
                let request = if granting {
                    own.post(&switch)
                } else {
                    own.delete(&switch)
                };
                request.with_cookies_from(browser).acting_as(who).await
            };
            let first = async {
                race.holding.wait().await?;
                Ok::<_, laravel::Error>(click(&sam, &browser_of_sam).await)
            };
            let second = async {
                race.holding.wait().await?;
                Ok::<_, laravel::Error>(race.second_side(click(&tess, &browser_of_tess)).await)
            };
            let (held, first, second) = laravel::task::join!(held, first, second);
            held?;

            first?.assert_redirect().assert_valid(&["super_admin"]);
            second?.assert_redirect().assert_valid(&["super_admin"]);
            own.assert_database_has("users", json!({ "id": ada.id, "is_super_admin": granting }))
                .await;
            assert_eq!(
                changes_logged(&sam, &ada).await?.first(),
                Some(&(
                    "is_super_admin".to_owned(),
                    Some(json!(!granting)),
                    Some(json!(granting))
                ))
            );
        }
        assert_eq!(changes_logged(&sam, &ada).await?.len(), 2, "one for each switch");

        Ok(())
    })
    .await
}
