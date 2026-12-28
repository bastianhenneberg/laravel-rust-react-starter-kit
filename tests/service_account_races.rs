//! Changes of a service account, of its tokens and of its OAuth clients while the account is being deleted. Each
//! holds the account's row first and decides there: what comes second waits, nothing made for the account outlives
//! it, no two of them wait for each other, and whether one may change the account is decided on the account as it is
//! once its turn comes.

#![cfg(feature = "oauth")]

mod common;
mod races;

use app::http::handlers::service_accounts::{self, mcp_tokens, oauth_client_secrets, oauth_clients};
use app::mcp::Area;
use app::models::{SERVICE_ACCOUNT, ServiceAccount, User};
use app::permissions::{MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use app::testing::{mcp_call, mcp_token};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::McpAction;
use laravel_rust_oauth::Client;
use laravel_rust_permissions::{HasPermissions, Role};
use races::{Race, database_server, hold_until, on_fresh_database};

const PASSWORD: &str = "mein-langes-passwort";

// The deletion has taken the account's tokens and clients and waits to delete its row: a new token and a new client
// wait for the account and are refused, as for one that doesn't exist.
#[laravel::test(app = database_server)]
async fn what_is_made_while_the_account_goes_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_refused", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;
        let race = Race::with_second_side(2);

        let entry = role_entry_of(&robot);
        let held = hold_until(&entry, &race);
        let deleting = async {
            race.holding.wait().await?;
            deletion(own, &olga, &robot).await
        };
        let making = async {
            race.waited_for.wait().await?;
            let made = laravel::task::join!(
                race.second_side(new_client(own, &browser, &olga, &robot)),
                race.second_side(new_token(own, &browser, &olga, &robot))
            );

            Ok::<_, laravel::Error>(made)
        };
        let (held, deleted, made) = laravel::task::join!(held, deleting, making);
        held?;
        let (client, token) = made?;

        deleted?.assert_redirect();
        client?.assert_not_found();
        token?.assert_not_found();
        assert_nothing_left_of(own, &robot).await;

        Ok(())
    })
    .await
}

// A new client holds the account and waits to note what it did in the log: the deletion waits for it, then takes the
// client along.
#[laravel::test(app = database_server)]
async fn a_deletion_waits_for_a_client_being_made_and_takes_it_along(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_waits", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;
        let race = Race::with_second_side(1);

        let held = hold_until("LOCK TABLE mcp_actions IN SHARE ROW EXCLUSIVE MODE", &race);
        let making = async {
            race.holding.wait().await?;
            new_client(own, &browser, &olga, &robot).await
        };
        let deleting = async {
            race.waited_for.wait().await?;
            race.second_side(deletion(own, &olga, &robot)).await
        };
        let (held, client, deleted) = laravel::task::join!(held, making, deleting);
        held?;

        client?.assert_redirect();
        deleted?.assert_redirect();
        assert_nothing_left_of(own, &robot).await;

        Ok(())
    })
    .await
}

// A client of the account is removed while the account goes. The client has a token, so both reach its grant: the
// removal holds the client before the grant and the token, the deletion the token before the client. Both hold the
// account first, so the deletion waits for the removal instead of for each other.
#[laravel::test(app = database_server)]
async fn a_client_removed_while_the_account_is_deleted_goes_first(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_removed", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let client = client_with_a_token(own, &robot).await?;
        let race = Race::with_second_side(1);

        let grant = grant_of(&client);
        let held = hold_until(&grant, &race);
        let removing = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.delete(route!(oauth_clients::destroy, &robot, &client)?)
                    .acting_as(&olga)
                    .await,
            )
        };
        let deleting = async {
            race.waited_for.wait().await?;
            race.second_side(deletion(own, &olga, &robot)).await
        };
        let (held, removed, deleted) = laravel::task::join!(held, removing, deleting);
        held?;

        removed?.assert_redirect();
        deleted?.assert_redirect();
        assert_nothing_left_of(own, &robot).await;

        Ok(())
    })
    .await
}

// As above, with the client's secret made anew, which ends its token as well.
#[laravel::test(app = database_server)]
async fn a_secret_made_anew_while_the_account_is_deleted_goes_first(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_rotated", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let client = client_with_a_token(own, &robot).await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;
        let race = Race::with_second_side(1);

        let grant = grant_of(&client);
        let held = hold_until(&grant, &race);
        let rotating = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.put(route!(oauth_client_secrets::update, &robot, &client)?)
                    .with_cookies_from(&browser)
                    .acting_as(&olga)
                    .await,
            )
        };
        let deleting = async {
            race.waited_for.wait().await?;
            race.second_side(deletion(own, &olga, &robot)).await
        };
        let (held, rotated, deleted) = laravel::task::join!(held, rotating, deleting);
        held?;

        rotated?.assert_redirect();
        deleted?.assert_redirect();
        assert_nothing_left_of(own, &robot).await;

        Ok(())
    })
    .await
}

// The account is deleted by its MCP tool, which holds the account and waits to take the token it had: a new token
// and a new client wait for the account and are refused, as for one that doesn't exist.
#[laravel::test(app = database_server)]
async fn what_is_made_while_the_tool_deletes_the_account_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_tool_refused", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        mcp_token(&robot, &[Area::Users], true).await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;
        let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
        let race = Race::with_second_side(2);

        let entry = format!(
            "SELECT * FROM api_tokens WHERE holder_type = '{SERVICE_ACCOUNT}' AND holder_id = {} FOR UPDATE",
            robot.id
        );
        let held = hold_until(&entry, &race);
        let deleting = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                mcp_call(
                    own,
                    &token,
                    "service_accounts_delete",
                    json!({ "service_account": robot.id }),
                )
                .await,
            )
        };
        let making = async {
            race.waited_for.wait().await?;
            let made = laravel::task::join!(
                race.second_side(new_client(own, &browser, &olga, &robot)),
                race.second_side(new_token(own, &browser, &olga, &robot))
            );

            Ok::<_, laravel::Error>(made)
        };
        let (held, deleted, made) = laravel::task::join!(held, deleting, making);
        held?;
        let (client, token) = made?;

        assert_eq!(deleted?["isError"], json!(false));
        client?.assert_not_found();
        token?.assert_not_found();
        assert_nothing_left_of(own, &robot).await;

        Ok(())
    })
    .await
}

// As the removal of a client in the browser, with the client removed by its MCP tool.
#[laravel::test(app = database_server)]
async fn a_client_removed_by_the_tool_while_the_account_is_deleted_goes_first(
    _server: Application,
) -> laravel::Result<()> {
    on_fresh_database("service_account_races_tool_removed", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let client = client_with_a_token(own, &robot).await?;
        let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
        let race = Race::with_second_side(1);

        let grant = grant_of(&client);
        let held = hold_until(&grant, &race);
        let removing = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                mcp_call(
                    own,
                    &token,
                    "service_account_clients_delete",
                    json!({ "service_account": robot.id, "client": client.client_id }),
                )
                .await,
            )
        };
        let deleting = async {
            race.waited_for.wait().await?;
            race.second_side(deletion(own, &olga, &robot)).await
        };
        let (held, removed, deleted) = laravel::task::join!(held, removing, deleting);
        held?;

        assert_eq!(removed?["isError"], json!(false));
        deleted?.assert_redirect();
        assert_nothing_left_of(own, &robot).await;

        Ok(())
    })
    .await
}

// Two administrators remove the same client at once. The second reads the client once the account is its turn and
// finds it gone: one removal, one entry in the log.
#[laravel::test(app = database_server)]
async fn the_same_client_removed_twice_at_once_is_removed_and_logged_once(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_removed_twice", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let client = client_with_a_token(own, &robot).await?;
        let race = Race::with_second_side(1);

        let account = format!("SELECT * FROM service_accounts WHERE id = {} FOR UPDATE", robot.id);
        let held = hold_until(&account, &race);
        let removal = async || {
            Ok::<_, laravel::Error>(
                own.delete(route!(oauth_clients::destroy, &robot, &client)?)
                    .acting_as(&olga)
                    .await,
            )
        };
        let first = async {
            race.holding.wait().await?;
            removal().await
        };
        let second = async {
            race.waited_for.wait().await?;
            race.second_side(removal()).await
        };
        let (held, first, second) = laravel::task::join!(held, first, second);
        held?;

        first?.assert_redirect();
        second?.assert_not_found();
        own.assert_database_count("oauth_clients", 0).await;
        own.assert_database_count("mcp_actions", 1).await;

        Ok(())
    })
    .await
}

// As for a client, with a token of the account revoked twice at once: the second reads the token once the account is
// its turn and finds it gone.
#[laravel::test(app = database_server)]
async fn the_same_token_revoked_twice_at_once_is_revoked_and_logged_once(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_token_twice", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        mcp_token(&robot, &[Area::Users], false).await?;
        let revoking = route!(mcp_tokens::destroy, &robot, robot.tokens().await?[0].id)?;
        let race = Race::with_second_side(1);

        let account = format!("SELECT * FROM service_accounts WHERE id = {} FOR UPDATE", robot.id);
        let held = hold_until(&account, &race);
        let first = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(own.delete(&revoking).acting_as(&olga).await)
        };
        let second = async {
            race.waited_for.wait().await?;
            let request = own.delete(&revoking).acting_as(&olga);
            Ok::<_, laravel::Error>(race.second_side(request.into_future()).await)
        };
        let (held, first, second) = laravel::task::join!(held, first, second);
        held?;

        first?.assert_redirect();
        second?.assert_not_found();
        own.assert_database_count("api_tokens", 0).await;
        own.assert_database_count("mcp_actions", 1).await;

        Ok(())
    })
    .await
}

// One administrator removes a client while another gives it a new secret. The new secret reads the client once the
// account is its turn and finds it gone: the client stays removed, and the log names only the removal.
#[laravel::test(app = database_server)]
async fn a_secret_made_anew_for_a_client_removed_meanwhile_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_secret_of_removed", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let client = client_with_a_token(own, &robot).await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;
        let race = Race::with_second_side(1);

        let account = format!("SELECT * FROM service_accounts WHERE id = {} FOR UPDATE", robot.id);
        let held = hold_until(&account, &race);
        let removing = async {
            race.holding.wait().await?;
            Ok::<_, laravel::Error>(
                own.delete(route!(oauth_clients::destroy, &robot, &client)?)
                    .acting_as(&olga)
                    .await,
            )
        };
        let rotating = async {
            race.waited_for.wait().await?;
            let request = own
                .put(route!(oauth_client_secrets::update, &robot, &client)?)
                .with_cookies_from(&browser)
                .acting_as(&olga);
            Ok::<_, laravel::Error>(race.second_side(request.into_future()).await)
        };
        let (held, removed, rotated) = laravel::task::join!(held, removing, rotating);
        held?;

        removed?.assert_redirect();
        rotated?.assert_not_found();
        own.assert_database_count("oauth_clients", 0).await;
        own.assert_database_count("mcp_actions", 1).await;

        Ok(())
    })
    .await
}

// Someone gives the account a right Wanda lacks and holds its row while Wanda deletes it. Whether she may is decided
// once the row is hers, on what the account holds then: she may no longer change it.
#[laravel::test(app = database_server)]
async fn whether_one_may_delete_is_decided_on_the_account_as_it_is_then(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_decided", async |own| {
        let wanda = create!(
            User::factory()
                .with_permissions([MANAGE_SERVICE_ACCOUNTS, USE_MCP])
                .with_second_factor() { name: "Wanda", password: PASSWORD }
        )
        .await?;
        let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
        robot.give_permission(&USE_MCP).await?;
        let race = Race::with_second_side(0);

        let stronger = format!(
            "SELECT id FROM service_accounts WHERE id = {robot} FOR UPDATE; \
             INSERT INTO service_account_permissions (service_account_id, permission) VALUES ({robot}, '{users}')",
            robot = robot.id,
            users = MANAGE_USERS.name()
        );
        let held = hold_until(&stronger, &race);
        let deleting = async {
            race.holding.wait().await?;
            deletion(own, &wanda, &robot).await
        };
        let (held, deleted) = laravel::task::join!(held, deleting);
        held?;

        deleted?.assert_forbidden();
        own.assert_database_has("service_accounts", json!({ "id": robot.id }))
            .await;

        Ok(())
    })
    .await
}

// Someone switches the account off, renames it and swaps a role while Olga's save, on the page or through a token, waits
// for its row. The save starts from the row as it is then: what Olga left out stays, her role is added to those the
// account holds by then, and the answer or the log shows the account as it is saved.
#[laravel::test(app = database_server)]
async fn a_save_changes_only_what_it_sends_of_an_account_changed_meanwhile(
    _server: Application,
) -> laravel::Result<()> {
    for by_token in [false, true] {
        on_fresh_database("service_account_races_meanwhile", async |own| {
            let (olga, robot) = olga_and_robot().await?;
            let team = robot.roles().await?[0].id;
            let [sales, support] = [
                create!(Role { name: "Sales" }).await?.id,
                create!(Role { name: "Support" }).await?.id,
            ];
            let browser = common::with_sudo(own, &olga, PASSWORD).await;
            let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;
            let race = Race::with_second_side(0);
            let change = format!(
                "UPDATE service_accounts SET is_active = false, name = 'Robot 2' WHERE id = {robot}; \
                 DELETE FROM service_account_roles WHERE service_account_id = {robot}; \
                 INSERT INTO service_account_roles (service_account_id, role_id) VALUES ({robot}, {support})",
                robot = robot.id
            );
            let mut body = json!({ "description": "Orders", "roles": [team, sales], "roles_seen": [team] });

            let held = hold_until(&change, &race);
            let saving = async {
                race.holding.wait().await?;
                if by_token {
                    body["service_account"] = json!(robot.id);
                    let saved = mcp_call(own, &token, "service_accounts_update", body).await;
                    let account = &saved["structuredContent"]["service_account"];
                    assert_eq!(
                        (&account["name"], &account["is_active"]),
                        (&json!("Robot 2"), &json!(false)),
                        "{saved}"
                    );
                } else {
                    own.put(route!(service_accounts::update, &robot)?)
                        .with_cookies_from(&browser)
                        .acting_as(&olga)
                        .json(body)
                        .await
                        .assert_redirect_to(route!(service_accounts::index)?);
                    let logged = &McpAction::query().get().await?[0].arguments.0;
                    assert_eq!(
                        (&logged["name"], &logged["is_active"]),
                        (&json!("Robot 2"), &json!(false)),
                        "{logged}"
                    );
                }

                Ok::<_, laravel::Error>(())
            };
            let (held, saved) = laravel::task::join!(held, saving);
            held?;
            saved?;

            own.assert_database_has(
                "service_accounts",
                json!({ "id": robot.id, "name": "Robot 2", "description": "Orders", "is_active": false }),
            )
            .await;
            let mut roles: Vec<i64> = robot.roles().await?.iter().map(|role| role.id).collect();
            roles.sort_unstable();
            assert_eq!(roles, [sales, support], "by token: {by_token}");

            Ok(())
        })
        .await?;
    }

    Ok(())
}

// The deletion holds the account and waits at its role entry while another change comes. That change waits for the
// account, not for the role entry, and finds it gone: it is refused, as for an account that doesn't exist, and the log
// names only the deletion. Without the lock it would read the account as it was before, succeed, and log a change of
// an account that is no more.

#[laravel::test(app = database_server)]
async fn an_account_saved_while_it_goes_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_saved", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;

        let (deleted, saved) = while_it_goes(
            own,
            &olga,
            &robot,
            own.put(route!(service_accounts::update, &robot)?)
                .with_cookies_from(&browser)
                .acting_as(&olga)
                .form([("name", "Robot 2")]),
        )
        .await?;

        deleted.assert_redirect();
        saved.assert_not_found();
        assert_only_the_deletion_left_a_trace(own, &robot).await
    })
    .await
}

#[laravel::test(app = database_server)]
async fn an_account_saved_by_the_tool_while_it_goes_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_tool_saved", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;

        let (deleted, saved) = while_it_goes(
            own,
            &olga,
            &robot,
            mcp_call(
                own,
                &token,
                "service_accounts_update",
                json!({ "service_account": robot.id, "name": "Robot 2" }),
            ),
        )
        .await?;

        deleted.assert_redirect();
        assert_not_found_by_the_tool(&saved);
        assert_only_the_deletion_left_a_trace(own, &robot).await
    })
    .await
}

#[laravel::test(app = database_server)]
async fn a_client_removed_by_the_tool_while_the_account_goes_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_tool_client", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let client = client_with_a_token(own, &robot).await?;
        let token = mcp_token(&olga, &[Area::ServiceAccounts], false).await?;

        let (deleted, removed) = while_it_goes(
            own,
            &olga,
            &robot,
            mcp_call(
                own,
                &token,
                "service_account_clients_delete",
                json!({ "service_account": robot.id, "client": client.client_id }),
            ),
        )
        .await?;

        deleted.assert_redirect();
        assert_not_found_by_the_tool(&removed);
        assert_only_the_deletion_left_a_trace(own, &robot).await
    })
    .await
}

/// Olga looks after service accounts, and Robot is one, with a role and what a token for the users area needs.
async fn olga_and_robot() -> laravel::Result<(User, ServiceAccount)> {
    let olga = create!(
        User::factory()
            .with_permissions([MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP])
            .with_second_factor() { name: "Olga", password: PASSWORD }
    )
    .await?;
    let robot = create!(ServiceAccount::factory() { name: "Robot" }).await?;
    robot.give_permission(&USE_MCP).await?;
    robot.give_permission(&MANAGE_USERS).await?;
    robot.assign_role(&create!(Role { name: "Team" }).await?).await?;

    Ok((olga, robot))
}

/// Deletes `robot` in the browser while `second` comes: the deletion holds the account and waits at its role entry,
/// which goes last, with its row, until `second` answers or waits as well. Answers with both.
async fn while_it_goes<T>(
    own: &Application,
    olga: &User,
    robot: &ServiceAccount,
    second: impl IntoFuture<Output = T>,
) -> laravel::Result<(TestResponse, T)> {
    let race = Race::with_second_side(1);

    let entry = role_entry_of(robot);
    let held = hold_until(&entry, &race);
    let deleting = async {
        race.holding.wait().await?;
        deletion(own, olga, robot).await
    };
    let coming = async {
        race.waited_for.wait().await?;
        Ok::<_, laravel::Error>(race.second_side(second.into_future()).await)
    };
    let (held, deleted, came) = laravel::task::join!(held, deleting, coming);
    held?;

    Ok((deleted?, came?))
}

/// Holds `robot`'s entry of its role, which its deletion takes last, with its row.
fn role_entry_of(robot: &ServiceAccount) -> String {
    format!(
        "SELECT * FROM service_account_roles WHERE service_account_id = {} FOR UPDATE",
        robot.id
    )
}

async fn deletion(own: &Application, olga: &User, robot: &ServiceAccount) -> laravel::Result<TestResponse> {
    Ok(own
        .delete(route!(service_accounts::destroy, robot)?)
        .acting_as(olga)
        .await)
}

async fn new_client(
    own: &Application,
    browser: &TestResponse,
    olga: &User,
    robot: &ServiceAccount,
) -> laravel::Result<TestResponse> {
    Ok(own
        .post(route!(oauth_clients::store, robot)?)
        .with_cookies_from(browser)
        .acting_as(olga)
        .form([("name", "Nightly")])
        .await)
}

async fn new_token(
    own: &Application,
    browser: &TestResponse,
    olga: &User,
    robot: &ServiceAccount,
) -> laravel::Result<TestResponse> {
    Ok(own
        .post(route!(mcp_tokens::store, robot)?)
        .with_cookies_from(browser)
        .acting_as(olga)
        .form([
            ("name", "Laptop"),
            ("expires_in_days", "90"),
            ("access", "read"),
            ("areas[]", "users"),
            ("current_password", PASSWORD),
        ])
        .await)
}

/// A client of `robot` that has fetched a token for itself, as a script does.
async fn client_with_a_token(own: &Application, robot: &ServiceAccount) -> laravel::Result<Client> {
    let new = Client::acting_for(robot, "Nightly")?.await?;
    let secret = new.secret.as_ref().map_or_default(|secret| secret.expose().to_owned());
    own.post("/oauth/token")
        .form([
            ("grant_type", "client_credentials"),
            ("client_id", new.client.client_id.as_str()),
            ("client_secret", secret.as_str()),
            ("scope", "users"),
            ("resource", "http://localhost/mcp"),
        ])
        .await
        .assert_ok();

    Ok(new.client)
}

/// Holds the grant behind `client`'s token, which both the client's removal and the account's deletion reach.
fn grant_of(client: &Client) -> String {
    format!(
        "SELECT * FROM oauth_grants WHERE oauth_client_id = {} FOR UPDATE",
        client.id
    )
}

async fn assert_nothing_left_of(own: &Application, robot: &ServiceAccount) {
    own.assert_database_missing("service_accounts", json!({ "id": robot.id }))
        .await;
    own.assert_database_count("oauth_clients", 0).await;
    own.assert_database_missing(
        "api_tokens",
        json!({ "holder_type": SERVICE_ACCOUNT, "holder_id": robot.id }),
    )
    .await;
}

/// [`assert_nothing_left_of`], and the MCP log names the account's deletion alone as done: a tool that was refused is
/// logged as well, with how it ended.
async fn assert_only_the_deletion_left_a_trace(own: &Application, robot: &ServiceAccount) -> laravel::Result<()> {
    assert_nothing_left_of(own, robot).await;
    let done = db::table("mcp_actions")
        .filter(db::col("outcome").eq("done"))
        .pluck::<String>("tool")
        .await?;
    assert_eq!(done, ["service_accounts_delete"], "only the deletion is logged as done");

    Ok(())
}

/// The tool's answer for an account that went first: it isn't found, rather than its arguments refused.
fn assert_not_found_by_the_tool(answer: &serde_json::Value) {
    assert_eq!(
        (&answer["isError"], &answer["content"][0]["text"]),
        (&json!(true), &json!("Not found.")),
        "{answer}"
    );
}
