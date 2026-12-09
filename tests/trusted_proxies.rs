use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;

async fn guess(app: &Application, peer: [u8; 4], forwarded_for: &str) -> laravel::Result<String> {
    let response = app
        .post(route!(sessions::store::<User>)?)
        .with_ip(peer)
        .header("x-forwarded-for", forwarded_for)
        .json(json!({ "email": "anna@example.com", "password": "falsch" }))
        .await;

    // A wrong password names the field, a throttled try answers 429 with a message...
    let body = response.json();
    Ok(body["errors"]["email"][0]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_owned())
}

// Pentest P1: a client that is no trusted proxy can't choose its address, so the limit per address and IP holds.
#[laravel::test(app = app::testing::in_german)]
async fn a_client_names_no_address_of_its_choosing(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "anna@example.com" }).await?;

    for attempt in 1..=5 {
        guess(&app, [172, 23, 0, 9], &format!("203.0.113.{attempt}")).await?;
    }

    assert!(
        guess(&app, [172, 23, 0, 9], "203.0.113.6")
            .await?
            .starts_with("Zu viele Anmeldeversuche.")
    );

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn a_proxy_on_the_same_machine_names_the_client(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "anna@example.com" }).await?;

    for _ in 1..=5 {
        guess(&app, [127, 0, 0, 1], "198.51.100.1").await?;
    }

    assert!(
        guess(&app, [127, 0, 0, 1], "198.51.100.2")
            .await?
            .contains("passen zu keinem Konto")
    );

    Ok(())
}

fn behind_a_docker_network() -> Application {
    app::testing::configure()
        .with_envs([("TRUSTED_PROXIES", "172.23.0.0/16"), ("APP_LOCALE", "de")])
        .create()
}

#[laravel::test(app = behind_a_docker_network)]
async fn the_installation_names_its_proxies(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "anna@example.com" }).await?;

    for _ in 1..=5 {
        guess(&app, [172, 23, 0, 7], "198.51.100.1").await?;
    }

    assert!(
        guess(&app, [172, 23, 0, 7], "198.51.100.2")
            .await?
            .contains("passen zu keinem Konto")
    );

    Ok(())
}

// Behind a trusted proxy the budget over every account counts the client it names, not the proxy: a client that tries
// account after account runs out, the next one behind the same proxy doesn't.
#[laravel::test(app = app::testing::in_german)]
async fn behind_a_proxy_each_client_gets_its_own_thirty_accounts(app: Application) -> laravel::Result<()> {
    // The budgets refill as time goes by: a slow run would get a try back before the last one.
    app.freeze_second();
    let login = route!(sessions::store::<User>)?;
    let guess = |email: String, client: &'static str| {
        app.post(&login)
            .with_ip([127, 0, 0, 1])
            .header("x-forwarded-for", client)
            .json(json!({ "email": email, "password": "falsch" }))
    };
    for number in 0..30 {
        guess(format!("person{number}@example.com"), "198.51.100.1")
            .await
            .assert_unprocessable();
    }

    guess("anna@example.com".to_owned(), "198.51.100.1")
        .await
        .assert_status(429);
    guess("anna@example.com".to_owned(), "198.51.100.2")
        .await
        .assert_unprocessable();

    Ok(())
}
