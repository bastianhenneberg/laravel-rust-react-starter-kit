//! Changes of a service account, of its tokens and of its OAuth clients while the account is being deleted. Each
//! holds the account's row first and decides there: what comes second waits, nothing made for the account outlives
//! it, no two of them wait for each other, and whether one may change the account is decided on the account as it is
//! once its turn comes.

#![cfg(feature = "oauth")]

mod common;

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use app::http::handlers::service_accounts::{self, mcp_tokens, oauth_client_secrets, oauth_clients};
use app::models::{ServiceAccount, User};
use app::permissions::{MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};
use laravel::db::{self, AssertSqlSafe};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_oauth::Client;
use laravel_rust_permissions::{HasPermissions, Role};

const PASSWORD: &str = "mein-langes-passwort";

/// The test application without a copy of the database, whose connection makes and drops each race's own.
fn database_server() -> Application {
    app::testing::settings().create()
}

// The deletion has taken the account's tokens and clients and waits to delete its row: a new token and a new client
// wait for the account and are refused, as for one that doesn't exist.
#[laravel::test(app = database_server)]
async fn what_is_made_while_the_account_goes_is_refused(_server: Application) -> laravel::Result<()> {
    on_fresh_database("service_account_races_refused", async |own| {
        let (olga, robot) = olga_and_robot().await?;
        let browser = common::with_sudo(own, &olga, PASSWORD).await;
        let race = Race::with_second_side(2);

        // The account's entry of its role goes last, with its row.
        let entry = format!(
            "SELECT * FROM service_account_roles WHERE service_account_id = {} FOR UPDATE",
            robot.id
        );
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
async fn a_client_removed_while_the_account_goes_goes_first(_server: Application) -> laravel::Result<()> {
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
async fn a_secret_made_anew_while_the_account_goes_goes_first(_server: Application) -> laravel::Result<()> {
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

/// Runs `race` with the test application on a database of its own, where requests at the same moment run on
/// connections of their own, and drops it afterwards, whatever the race did.
async fn on_fresh_database(
    name: &str,
    race: impl AsyncFnOnce(&Application) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let name = format!("{name}_{}", std::process::id());
    let own = app::testing::on_own_database(&name).await?;
    let raced = own.scope(async || race(&own).await).await;
    app::testing::drop_database(&name).await?;

    raced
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
    own.assert_database_count("api_tokens", 0).await;
}

/// Where a race stands, for its sides to take turns: the first holds a lock and is waited for, then the requests of
/// the second side come.
struct Race {
    holding: Step,
    waited_for: Step,
    /// The second side's requests that haven't answered yet.
    under_way: AtomicI64,
}

impl Race {
    fn with_second_side(requests: i64) -> Self {
        Self {
            holding: Step::default(),
            waited_for: Step::default(),
            under_way: AtomicI64::new(requests),
        }
    }

    async fn second_side<T>(&self, request: impl Future<Output = T>) -> T {
        let answered = request.await;
        self.under_way.fetch_sub(1, Ordering::SeqCst);

        answered
    }

    /// Whether each of the second side's requests has answered or waits for a lock, besides the first side's one.
    fn is_settled(&self, waiting: i64) -> bool {
        waiting == 1 + self.under_way.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Step(AtomicBool);

impl Step {
    fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn is_done(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Fails when the step isn't done within five seconds, rather than waiting for a race that went another way.
    async fn wait(&self) -> laravel::Result<()> {
        for _ in 0..250 {
            if self.is_done() {
                return Ok(());
            }
            laravel::task::sleep(20.milliseconds()).await;
        }

        Err(laravel::Error::msg(
            "the other side of the race didn't come within five seconds",
        ))
    }
}

/// Holds what `lock` locks until each request of the race's second side has answered or waits as well. Tells the race
/// once it holds the lock, and once the first statement waits for it; checks every 20 milliseconds and fails when the
/// race doesn't settle within five seconds.
async fn hold_until(lock: &str, race: &Race) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::default_connection()?
            .query(AssertSqlSafe(lock))
            .unprepared()
            .await?;
        race.holding.set();
        for _ in 0..250 {
            let waiting = app::testing::statements_waiting_for_a_lock().await?;
            if waiting > 0 {
                race.waited_for.set();
            }
            if race.waited_for.is_done() && race.is_settled(waiting) {
                return Ok(());
            }
            laravel::task::sleep(20.milliseconds()).await;
        }

        Err(laravel::Error::msg("the race didn't settle within five seconds"))
    })
    .await
}
