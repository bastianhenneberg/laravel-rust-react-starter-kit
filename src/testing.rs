#[cfg(feature = "tenancy")]
use std::ffi::OsString;
use std::sync::Arc;
#[cfg(feature = "tenancy")]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::Application;
use laravel::config::database::Source;
use laravel::crypt;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia::AssertablePage;
use laravel::lang;
use laravel::lottery::Lottery;
use laravel::mail::{MailFake, QueuedEmail};
use laravel::prelude::ToSpan;
use laravel::routing::Router;
use laravel::testing::{MakesConsoleRequests, TestResponse};
use laravel_rust_audit::{AuditEntry, AuditFilter};
use laravel_rust_authentication::ResetPasswordLink;
use laravel_rust_permissions::{HasPermissions, Permission, Role};
use serde_json::{Map, Value};
use totp_rs::{Builder, Secret};

use crate::http::toast::INERTIA_FLASH;
use crate::models::{User, UserFactory};
use crate::modules::fixture::{self, USE_FIXTURE};
#[cfg(feature = "notes")]
use crate::modules::notes;
use crate::modules::{self, Module};
#[cfg(feature = "notes")]
use crate::permissions::MANAGE_NOTES;

mod budgets;
#[cfg(feature = "mcp")]
mod mcp;
#[cfg(feature = "mcp")]
pub use budgets::assert_mcp_budgets;
pub use budgets::{assert_budgets, assert_json_budgets};
#[cfg(feature = "mcp")]
pub use mcp::{Agents, mcp, mcp_at, mcp_by_agent, mcp_call, mcp_call_in, mcp_token, mcp_tools, mcp_tools_at};

/// What a test program's tenants run as their process instead of the test program itself, which takes no commands.
#[cfg(feature = "tenancy")]
static TENANT_PROGRAM: OnceLock<Vec<OsString>> = OnceLock::new();

/// Runs this test program's tenants with `program` and its first arguments, followed by the command.
#[cfg(feature = "tenancy")]
pub fn run_tenants_with(program: Vec<OsString>) {
    TENANT_PROGRAM.get_or_init(|| program);
}

#[cfg(feature = "tenancy")]
pub(crate) fn tenant_program() -> Option<Vec<OsString>> {
    TENANT_PROGRAM.get().cloned()
}

/// The texts a page shows, by their English, which is their key: `props.translations` holds them flat, and an English
/// page only those English says otherwise than the key.
pub trait PageTexts {
    /// Asserts that the page shows `text` for `key`.
    fn says(&self, key: &str, text: &str) -> &Self;

    /// Asserts that the page brings a translation of `key`.
    fn has_text(&self, key: &str) -> &Self;

    /// Asserts that the page brings no translation of `key`.
    fn lacks_text(&self, key: &str) -> &Self;
}

impl PageTexts for AssertablePage {
    fn says(&self, key: &str, text: &str) -> &Self {
        let shown = texts(self).get(key).cloned().unwrap_or_else(|| Value::from(key));
        assert_eq!(shown, Value::from(text), "the page's text {key}");
        self
    }

    fn has_text(&self, key: &str) -> &Self {
        assert!(texts(self).contains_key(key), "the page has no text {key}");
        self
    }

    fn lacks_text(&self, key: &str) -> &Self {
        assert!(!texts(self).contains_key(key), "the page has the text {key}");
        self
    }
}

/// The props of `page` as JSON, without its texts, which are the same for everyone.
pub fn props_without_texts(page: &AssertablePage) -> String {
    let mut props = page.page().props.clone();
    props.remove("translations");

    Value::Object(props).to_string()
}

fn texts(page: &AssertablePage) -> Map<String, Value> {
    let texts = page.prop("translations").and_then(Value::as_object).cloned();
    assert!(texts.is_some(), "the page brings no translations");

    texts.unwrap_or_default()
}

/// What `app` says for `key` in `language`: the key itself, which is English, when it has no text for it.
pub async fn text(app: &Application, language: &str, key: &str) -> String {
    app.scope(async || {
        lang::set_locale(language);
        lang::get!(key)
    })
    .await
}

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

/// The app as a server runs it, on the database the running test borrowed, outside the test's transaction.
///
/// What it writes stays, as the framework refreshes a database only under `testing`, and what it locks, others wait
/// for.
pub async fn in_production_on_this_database() -> laravel::Result<Application> {
    let database: String = db::query!("SELECT current_database()")
        .scalar()
        .await?
        .unwrap_or_default();
    let url = url_of_database(&database)?;
    let key = crypt::Encrypter::generate_key(crypt::Cipher::Aes256Cbc);

    Ok(installed()
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_DEBUG", "false"),
            ("APP_KEY", key.as_str()),
            ("DATABASE_URL", url.as_str()),
        ])
        .create())
}

/// The tests' settings on a database of their own, named `name`, made and migrated now.
///
/// Requests at the same moment run on connections of their own there, where a test's database lets them take turns on
/// its one connection. Run it from a test whose app has no copy of the database, such as one of [`settings`], and end
/// with [`drop_database`].
pub async fn on_own_database(name: &str) -> laravel::Result<Application> {
    drop_database(name).await?;
    db::default_connection()?
        .outside_transaction()
        .query(db::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .unprepared()
        .await?;
    let url = url_of_database(name)?;
    // The sessions in the database as in an installation, where the console can end them.
    let app = settings()
        .with_envs([("DATABASE_URL", url.as_str()), ("SESSION_DRIVER", "database")])
        .create();
    app.command("migrate").await.assert_successful();

    Ok(app)
}

/// The URL of the tests' connection, `DATABASE_URL` in the environment or in `.env`, with `database` in place of its
/// database: the server, the credentials and the options, such as `sslmode`, stay.
fn url_of_database(database: &str) -> laravel::Result<String> {
    let config = laravel::config();
    let url = config
        .database
        .connections
        .get(&config.database.default)
        .and_then(|connection| match &connection.source {
            Source::Url(url) => Some(url.as_str()),
            _ => None,
        });

    url.and_then(|url| with_database(url, database)).ok_or_else(|| {
        laravel::Error::msg(
            "the tests need DATABASE_URL, such as postgres://postgres@127.0.0.1/laravel: the PostgreSQL server they \
             make their databases on",
        )
    })
}

/// `url` with `database` in place of its database, or `None` for one that is no URL.
fn with_database(url: &str, database: &str) -> Option<String> {
    let (address, options) = url
        .split_once('?')
        .map_or((url, None), |(address, options)| (address, Some(options)));
    let (scheme, rest) = address.split_once("://")?;
    let server = rest.split_once('/').map_or(rest, |(server, _)| server);

    Some(match options {
        Some(options) => format!("{scheme}://{server}/{database}?{options}"),
        None => format!("{scheme}://{server}/{database}"),
    })
}

/// Drops the database [`on_own_database`] made, also while connections to it are still open.
pub async fn drop_database(name: &str) -> laravel::Result<()> {
    db::default_connection()?
        .outside_transaction()
        .query(db::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
        )))
        .unprepared()
        .await?;

    Ok(())
}

/// How many statements on this database wait for a lock now. It clears the activity snapshot first, which a
/// transaction would otherwise keep from its first look.
pub async fn statements_waiting_for_a_lock() -> laravel::Result<i64> {
    db::query!("SELECT pg_stat_clear_snapshot()").statement().await?;
    let waiting = db::query!(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'"
    )
    .scalar::<i64>()
    .await?;

    Ok(waiting.unwrap_or_default())
}

/// The app with the stores of an installation: cache and sessions in the database.
///
/// The tests' fallbacks keep them in memory, which the sign-in package refuses for the cache outside `local` and
/// `testing`, and a build with tenants for every store.
pub fn installed() -> ApplicationBuilder {
    let app = crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("CACHE_STORE", "database"), ("SESSION_DRIVER", "database")]);
    #[cfg(feature = "tenancy")]
    let app = app.with_envs([("FEATURE_STORE", "database"), ("WORKFLOW_STORE", "database")]);

    app
}

pub fn configure() -> ApplicationBuilder {
    settings().refresh_database()
}

/// The tests' settings, on the database `DATABASE_URL` names, without a copy of it for each test.
pub fn settings() -> ApplicationBuilder {
    let app = crate::configure()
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
            // In the database as in production, where a migration stores the installation's sign-in settings: in
            // memory, the package's own defaults would apply.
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
        .with_config(|config, _| config.session.lottery = Lottery::odds(0, 1));
    // A build with tenants refuses every store the tenants would share: its tests keep them in the database too.
    #[cfg(feature = "tenancy")]
    let app = app.with_envs([
        ("CACHE_STORE", "database"),
        ("SESSION_DRIVER", "database"),
        ("WORKFLOW_STORE", "database"),
    ]);

    app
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

/// Refuses every new entry of the security log, as a full disk or a lost connection would.
pub async fn refuse_security_log_entries() -> laravel::Result<()> {
    refuse_rows_in("authentication_events").await
}

/// Refuses every new entry of the audit log.
pub async fn refuse_audit_entries() -> laravel::Result<()> {
    refuse_rows_in("audit_entries").await
}

async fn refuse_rows_in(table: &str) -> laravel::Result<()> {
    db::default_connection()?
        .query(db::AssertSqlSafe(format!(
            "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refused''; END';
         CREATE TRIGGER refuse_logging BEFORE INSERT ON {table} FOR EACH ROW EXECUTE FUNCTION refuse();"
        )))
        .unprepared()
        .await?;

    Ok(())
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
    // Last, since granting reads which modules are on, and the test would remember that from before.
    with_notes().await?;

    Ok(user)
}

/// The administrator role, which a migration gives every installation.
pub async fn administrator_role() -> laravel::Result<Role> {
    Role::query()
        .filter(Role::name.eq("Administrator"))
        .first_or_fail()
        .await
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
///
/// The cache's own statements don't count: the tests keep it in memory, but a build with tenants in the database,
/// where it would add the same reads to every page and MCP call of that build.
pub fn count_queries() -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&count);
    laravel::db::listen(move |query| {
        if !is_a_stores(&query.sql) {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });

    count
}

/// The queries a request's session reads with, in a build with tenants: one, and none in the tests of other builds.
///
/// A build with tenants keeps sessions in the database, where the tests of the other builds keep them in memory: a
/// read on each request, and a write when the request changes the session ([`SESSION_WRITE`]).
pub const SESSION_READ: usize = if cfg!(feature = "tenancy") { 1 } else { 0 };
/// See [`SESSION_READ`].
pub const SESSION_WRITE: usize = SESSION_READ;

/// Whether `sql` is a statement of the cache's store, which reaches only its own tables.
fn is_a_stores(sql: &str) -> bool {
    ["\"cache\"", "\"cache_locks\""].iter().any(|table| sql.contains(table))
}

/// Where the app's own transaction begins in `statements`, as `db::listen` recorded them in lower case, and the
/// statement that commits it.
///
/// Inside the test's own transaction, the app's begins as a savepoint and commits by releasing it.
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

/// The secret of the second factor [`with_second_factor`] sets up.
const SECOND_FACTOR: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

/// The accounts of the tests: what one holds, and the second factor the app asks of whoever manages others.
impl UserFactory {
    /// Holding `permissions`, each directly and through no role.
    #[must_use]
    pub fn with_permissions<const N: usize>(self, permissions: [Permission; N]) -> Self {
        self.after_creating(move |user| async move {
            for permission in permissions {
                user.give_permission(&permission).await?;
            }

            Ok(())
        })
    }

    /// With the second factor of [`with_second_factor`], whose codes [`second_factor_code`] makes.
    #[must_use]
    pub fn with_second_factor(self) -> Self {
        self.after_creating(|user| async move { with_second_factor(&user).await })
    }
}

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
/// test authenticator, which only the package's own tests sign with.
///
/// Without the `passkeys` feature it is one a build with them left behind, which counts for nothing but goes with a
/// reset of the second factor.
///
/// # Errors
///
/// When it can't be stored.
pub async fn with_passkey(user: &User, name: &str) -> laravel::Result<i64> {
    let now = laravel::now();
    let credential_hash = laravel_rust_support::random_token(64)?;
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

#[cfg(test)]
mod tests {
    use super::with_database;

    #[test]
    fn a_database_of_its_own_keeps_the_server_and_the_options() {
        assert_eq!(
            with_database(
                "postgres://app:secret@db.internal:5433/laravel?sslmode=require",
                "race_1"
            )
            .as_deref(),
            Some("postgres://app:secret@db.internal:5433/race_1?sslmode=require")
        );
        assert_eq!(
            with_database("postgres://postgres@127.0.0.1", "race_1").as_deref(),
            Some("postgres://postgres@127.0.0.1/race_1")
        );
        assert_eq!(
            with_database("postgres:///laravel?host=/run/postgresql", "race_1").as_deref(),
            Some("postgres:///race_1?host=/run/postgresql")
        );
    }

    #[test]
    fn what_is_no_url_names_no_database() {
        for url in ["", "laravel", "127.0.0.1/laravel"] {
            assert_eq!(with_database(url, "race_1"), None, "{url}");
        }
    }
}
