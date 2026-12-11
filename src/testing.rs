use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::Application;
use laravel::crypt;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::lottery::Lottery;
use laravel::mail::{MailFake, QueuedEmail};
use laravel::prelude::ToSpan;
use laravel::routing::Router;
use laravel::testing::{MakesHttpRequests, TestResponse};
use laravel_rust_audit::{AuditEntry, AuditFilter};
use laravel_rust_authentication::ResetPasswordLink;
use laravel_rust_mcp_access::{Access, McpHolder, NewToken, issue};
use laravel_rust_permissions::HasPermissions;
use serde_json::{Value, json};
use totp_rs::{Builder, Secret};

use crate::http::toast::INERTIA_FLASH;
use crate::mcp::Area;
use crate::models::User;
use crate::modules::fixture::{self, USE_FIXTURE};
#[cfg(feature = "notes")]
use crate::modules::notes;
use crate::modules::{self, Module};
#[cfg(feature = "notes")]
use crate::permissions::MANAGE_NOTES;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("APP_LOCALE", "en"),
            ("APP_FALLBACK_LOCALE", "en"),
            ("APP_LOCALES", "de,en"),
            // The tests compare absolute links, such as the policy's report address, whatever URL a local .env names.
            ("APP_URL", "http://localhost"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            // The tests reach the developer tools' switch as development does, where they run; they never run here.
            ("DEVTOOLS_ENABLED", "true"),
            // In the database as in production, where moving to the authentication package stored the sign-in
            // settings the installation had: in memory, the package's own defaults would apply...
            ("FEATURE_STORE", "database"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        // Cleaning up expired sessions on a random request would add a query to the counts the tests hold pages to.
        .with_config(|config, _| config.session.lottery = Lottery::odds(0, 1))
        .refresh_database()
}

/// An application whose switches and mail work as in production: switches in the database, where the tests
/// turn them on, and a mailer that can pass its test, so a switch takes effect.
pub fn working() -> Application {
    working_with([])
}

/// [`working`], with more settings.
pub fn working_with<const N: usize>(envs: [(&str, &str); N]) -> Application {
    configure_working().with_envs(envs).create()
}

/// [`working`], with sessions in the database as in production, so signing someone out everywhere finds them.
pub fn with_sessions() -> Application {
    working_with([("SESSION_DRIVER", "database")])
}

/// [`create`] for an installation that chose German: whatever follows the installation's
/// language (pages without a choice, the console, the log, MCP) speaks German there.
pub fn in_german() -> Application {
    configure().with_envs([("APP_LOCALE", "de")]).create()
}

/// [`working`] in German, as [`in_german`].
pub fn working_in_german() -> Application {
    working_with([("APP_LOCALE", "de")])
}

/// [`with_sessions`] in German, as [`in_german`].
pub fn with_sessions_in_german() -> Application {
    working_with([("SESSION_DRIVER", "database"), ("APP_LOCALE", "de")])
}

/// [`working`], with web routes of a test's own, such as one that signs in the way other code of the application could.
pub fn with_web_routes(routes: impl FnOnce(&mut Router) + 'static) -> Application {
    configure_working()
        .with_routing(|routing, _| {
            routing.web(routes);
        })
        .create()
}

/// [`working`], with the cache in the database as in production, so that parallel requests really overlap on the
/// throttle and the tokens kept there.
pub fn racing() -> Application {
    racing_with([])
}

/// [`racing`], with more settings.
pub fn racing_with<const N: usize>(envs: [(&str, &str); N]) -> Application {
    configure_working()
        .with_envs([("CACHE_STORE", "database")])
        .with_envs(envs)
        .create()
}

fn configure_working() -> ApplicationBuilder {
    configure().with_envs([("MAIL_MAILER", "smtp")])
}

/// The user as the database has them now, after a request changed them.
pub async fn fresh(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

/// Switches the example module on, where an app with modules of its own keeps it off, without a line in the audit
/// log that would differ between the two.
#[cfg(feature = "notes")]
pub async fn with_notes() -> laravel::Result<()> {
    laravel::feature::activate(notes::MODULE.switch_flag()?).await?;
    // Writing once more for everyone stores the same and forgets what the test remembers of it, so a check after
    // a request reads what the request left.
    laravel::feature::everyone()
        .activate(notes::MODULE.switch_flag()?)
        .await
}

/// A user who keeps notes, with the notes switched on.
#[cfg(feature = "notes")]
pub async fn note_keeper() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    user.give_permission(&MANAGE_NOTES).await?;
    // Last, since granting reads which modules are on, and the test would remember that from before...
    with_notes().await?;

    Ok(user)
}

/// Switches the tests' own module on, without a line in the audit log.
pub async fn with_fixture() -> laravel::Result<()> {
    laravel::feature::activate(fixture::MODULE.switch_flag()?).await?;
    laravel::feature::everyone()
        .activate(fixture::MODULE.switch_flag()?)
        .await
}

/// A user of the tests' own module, with the module switched on.
pub async fn fixture_user() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    user.give_permission(&USE_FIXTURE).await?;
    with_fixture().await?;

    Ok(user)
}

/// The modules in the module bar of `user`, as a request sees them: the test itself remembers which modules were on
/// when it first asked, such as while granting.
pub async fn module_bar(app: &Application, user: &User) -> laravel::Result<Vec<&'static Module>> {
    app.scope(async || modules::open_to(user).await).await
}

/// Counts every query the application runs from now on, so a test can hold a page to its budget.
pub fn count_queries() -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&count);
    laravel::db::listen(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    count
}

/// Where the app's own transaction begins in `statements`, as `db::listen` recorded them in lower case, and the
/// statement that commits it. Inside the test's own transaction, the app's begins as a savepoint and commits by
/// releasing it.
pub fn app_transaction(statements: &[String]) -> Option<(usize, String)> {
    statements.iter().enumerate().find_map(|(at, statement)| {
        if statement == "begin" {
            return Some((at, "commit".to_owned()));
        }
        statement
            .strip_prefix("savepoint ")
            .map(|savepoint| (at, format!("release savepoint {savepoint}")))
    })
}

/// What a redirect flashed for the next page, such as its `toast`, for a test that checks the redirect itself
/// rather than following it to the page and asserting the page's `flash`.
pub fn flashed(response: &TestResponse, key: &str) -> Option<Value> {
    response
        .session(INERTIA_FLASH)
        .and_then(|flash| flash.get(key))
        .cloned()
}

/// A new MCP token of `holder` for these areas, in plain text.
pub async fn mcp_token(
    holder: &impl McpHolder<Area = Area>,
    areas: &[Area],
    read_only: bool,
) -> laravel::Result<String> {
    let new = NewToken {
        name: "Laptop".to_owned(),
        access: if read_only { Access::Read } else { Access::ReadWrite },
        areas: areas.to_vec(),
        expires_in_days: None,
    };

    Ok(issue(holder, new).await?.plain_text_token.expose().to_owned())
}

/// A JSON-RPC request to `/mcp` with the token, as a client of MCP 2026-07-28 sends it: its version and capabilities
/// in `_meta`, the version, method and tool mirrored in headers.
pub async fn mcp(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
    request(app, token, None, method, params).await
}

/// What the tool answers with these arguments: its `result`, such as `structuredContent` and `isError`.
///
/// # Panics
///
/// When the request itself fails, such as for an unknown tool.
pub async fn mcp_call(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
    call(app, token, None, tool, arguments).await
}

/// [`mcp_call`] from a client that asks for this language, as a service account, which has none of its own, gets
/// its answers in.
///
/// # Panics
///
/// When the request itself fails, such as for an unknown tool.
pub async fn mcp_call_in(app: &Application, token: &str, language: &str, tool: &str, arguments: Value) -> Value {
    call(app, token, Some(language), tool, arguments).await
}

async fn call(app: &Application, token: &str, language: Option<&str>, tool: &str, arguments: Value) -> Value {
    let response = request(
        app,
        token,
        language,
        "tools/call",
        json!({ "name": tool, "arguments": arguments }),
    )
    .await;
    response.assert_ok();
    let answer = response.json();
    assert!(answer.get("error").is_none(), "{tool}: {answer}");

    answer["result"].clone()
}

async fn request(
    app: &Application,
    token: &str,
    language: Option<&str>,
    method: &str,
    mut params: Value,
) -> TestResponse {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let mut request = app
        .post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if let Some(tool) = params["name"].as_str() {
        request = request.header("mcp-name", tool);
    }
    if let Some(language) = language {
        request = request.header("accept-language", language);
    }

    request
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .await
}

/// The names of the tools the token sees.
pub async fn mcp_tools(app: &Application, token: &str) -> Vec<String> {
    let response = mcp(app, token, "tools/list", json!({})).await.json();

    response["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

/// The secret of the second factor [`with_second_factor`] sets up.
const SECOND_FACTOR: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

/// `user` with a confirmed second factor, as every super admin and manager of users needs one before anything else.
///
/// # Errors
///
/// When the secret can't be encrypted or stored.
pub async fn with_second_factor(user: &User) -> laravel::Result<()> {
    let secret = crypt::encrypt_string(SECOND_FACTOR)?;
    let now = laravel::now();
    db::query!(
        "INSERT INTO authentication_two_factor (user_id, secret, confirmed_at, created_at, updated_at)
            VALUES ({user.id}, {secret}, {now}, {now}, {now})"
    )
    .update()
    .await?;

    Ok(())
}

/// A passkey of `user` named `name`, as the authentication package stores one its browser added: the public key of a
/// test authenticator, which only the package's own tests sign with. Without the `passkeys` feature it is one a build
/// with them left behind, which counts for nothing but goes with a reset of the second factor.
///
/// # Errors
///
/// When it can't be stored.
pub async fn with_passkey(user: &User, name: &str) -> laravel::Result<i64> {
    let now = laravel::now();
    let credential_hash = laravel::str::random(64);
    let id = db::query!(
        "INSERT INTO authentication_passkeys (user_id, credential_hash, passkey, counter, name, discoverable, created_at)
            VALUES ({user.id}, {credential_hash}, {PASSKEY}, 0, {name}, true, {now}) RETURNING id"
    )
    .insert_returning_id()
    .await?;

    Ok(id.unwrap_or_default())
}

const PASSKEY: &str = r#"{"cred":{"cred_id":"dGVzdC1wYXNza2V5LTc","cred":{"type_":"ES256","key":{"EC_EC2":{"curve":"SECP256R1","x":"HhhTL9R1TALzBB2cdc6zO4P_2BrHzk_ogsyxyYvFiW4","y":"pGwxHE4v9A3ZajZT5uRURdMt_khuztdcepDGoYiBwKM"}}},"counter":0,"transports":null,"user_verified":true,"backup_eligible":false,"backup_state":false,"registration_policy":"required","extensions":{"cred_protect":"Ignored","hmac_create_secret":"NotRequested","appid":"NotRequested","cred_props":{"Unsigned":{"rk":true}}},"attestation":{"data":"None","metadata":"None"},"attestation_format":"none"}}"#;

/// The code an authenticator app shows now for the second factor of [`with_second_factor`].
#[must_use]
pub fn second_factor_code() -> String {
    let now = u64::try_from(laravel::now().timestamp().as_second()).unwrap_or_default();

    Secret::try_from_base32(SECOND_FACTOR)
        .ok()
        .and_then(|secret| Builder::new().with_secret(secret).build().ok())
        .map_or_else(String::new, |totp| totp.generate(now).to_string())
}

/// The audit log's entries about one record, `kind:key` such as `user:5`, newest first, as `reader` sees them.
///
/// # Errors
///
/// When `reader` may not read the log, or it can't be read.
pub async fn audit_trail(reader: &User, kind: &str, key: impl std::fmt::Display) -> laravel::Result<Vec<AuditEntry>> {
    let filter = AuditFilter {
        subject: Some(format!("{kind}:{key}")),
        ..AuditFilter::default()
    };

    Ok(laravel_rust_audit::list(reader, &filter).await?.into_items())
}

/// The reset links queued so far, once there is one: `/forgot-password` sends its link after the answer, so the time
/// tells nothing about the address. Empty when none came within five seconds.
pub async fn reset_links(mail: &MailFake) -> Vec<QueuedEmail<ResetPasswordLink>> {
    for _ in 0..500 {
        let queued = mail.queued::<ResetPasswordLink>();
        if !queued.is_empty() {
            return queued;
        }
        laravel::task::sleep(10.milliseconds()).await;
    }

    Vec::new()
}

/// The token the first reset link carries, as `/reset-password` takes it.
///
/// # Panics
///
/// When no reset link with a token came.
pub async fn reset_token(mail: &MailFake) -> String {
    let links = reset_links(mail).await;
    let text = links.first().and_then(|link| link.text()).unwrap_or_default();
    let token = text
        .split("token=")
        .nth(1)
        .and_then(|rest| rest.split(['&', ' ', '\n']).next())
        .unwrap_or_default();
    assert!(!token.is_empty(), "no reset link with a token came");

    token.to_owned()
}
