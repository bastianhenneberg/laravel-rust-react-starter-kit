use laravel::config::app::Environment;
use laravel::cookie::EncryptCookies;
use laravel::crypt::Encrypter;
use laravel::errors::Errors;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::TokenMismatch;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use laravel::{inertia, model};
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
use laravel_rust_devtools::DevtoolsServiceProvider;
use laravel_rust_localization::{LocalizationExt, Scope, ValidationTranslator};
#[cfg(feature = "monitor")]
use laravel_rust_monitor::MonitorServiceProvider;
#[cfg(feature = "oauth")]
use laravel_rust_oauth::OAuthServiceProvider;
use laravel_rust_permissions::{PermissionsServiceProvider, roles};
use laravel_rust_wayfinder::WayfinderServiceProvider;

use laravel_rust_authentication::AuthenticationServiceProvider;

use crate::actions::current_password::RolePasswords;
use crate::config::proxies::Proxies;
use crate::features::{Devtools, MailStatus};
use crate::http::handlers::home;
use crate::http::middleware::{
    HandleInertiaRequests, LoadFeaturesFirst, cache_built_assets, find_no_page_in_the_visitors_language, user_locale,
};
use crate::http::security_headers;
use crate::http::toast::Toast;
#[cfg(feature = "mcp")]
use crate::mcp;
#[cfg(feature = "mcp")]
use crate::models::SERVICE_ACCOUNT_TABLES;
#[cfg(feature = "oauth")]
use crate::models::ServiceAccount;
use crate::models::User;
use crate::permissions::KEPT_FOR_SELF;
use crate::routes;
use crate::support::printable::CONTROL_CHARACTERS;
use crate::support::smtp::{self, SmtpTransport};
use crate::{modules, permissions};

laravel::db::migrations!(fn migrations = "database/migrations");

/// What every API token of this app starts with, so that secret scanners tell them apart from other apps' tokens.
/// Changing it ends no token: each keeps the prefix it was issued with.
pub const TOKEN_PREFIX: &str = "app";

/// The text sets under `lang/<locale>/` this build loads: each the texts of a part a build may leave out, which a
/// build without it doesn't have.
pub const TEXT_SETS: &[&str] = &[
    #[cfg(feature = "mcp")]
    "mcp",
    #[cfg(feature = "monitor")]
    "monitor",
    #[cfg(feature = "notes")]
    "notes",
    #[cfg(feature = "oauth")]
    "oauth",
    #[cfg(feature = "passkeys")]
    "passkeys",
    #[cfg(feature = "tenancy")]
    "tenancy",
    #[cfg(feature = "testing")]
    "testing",
];

/// Every message translated under `validation.<name>`: the app's own and those the packages name themselves.
pub fn validation_templates() -> impl Iterator<Item = (&'static str, &'static str)> {
    [("control_characters", CONTROL_CHARACTERS)]
        .into_iter()
        .chain(laravel_rust_permissions::MESSAGES.iter().copied())
        .chain(MCP_MESSAGES.iter().flat_map(|messages| messages.iter().copied()))
        .chain(laravel_rust_authentication::MESSAGES.iter().copied())
}

/// The messages of MCP's packages, which a build without MCP doesn't have.
#[cfg(feature = "mcp")]
const MCP_MESSAGES: &[&[(&str, &str)]] = &[laravel_rust_mcp_access::MESSAGES, laravel_rust_api_tokens::MESSAGES];
#[cfg(not(feature = "mcp"))]
const MCP_MESSAGES: &[&[(&str, &str)]] = &[];

/// `errors` in the language of the current scope, where no request's middleware translates them: an MCP call or a
/// console command.
pub(crate) fn translate_errors(errors: InvalidInput) -> InvalidInput {
    let Some(scope) = Scope::current() else {
        return errors;
    };

    ValidationTranslator::with_templates(scope.translator().clone(), validation_templates())
        .translate(&errors, scope.locale())
        .unwrap_or(errors)
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
            // The package's login page is where a guest is sent.
            auth.discover("laravel_rust_authentication");
        })
        // The default language is APP_LOCALE, so each installation can choose its own.
        .with_localization_config(|localization| {
            for set in TEXT_SETS {
                localization.include(*set);
            }
            for (name, english) in validation_templates() {
                localization.add_validation_template(name, english);
            }
            // The texts are most of what a page change sends; the language form flushes the prefetched pages.
            localization.translations_once = true;
        })
        .with_errors(|errors, _| answer_errors(errors))
        .with_services(|app| {
            app.mail().extend(smtp::DRIVER, async |_app, mailer| {
                SmtpTransport::new(mailer.settings::<smtp::Settings>()?)
            });
            // Replaces the permissions package's catalog of everything declared with one that switches off the
            // modules that are off, built for each request.
            app.bind(async |_app| permissions::catalog().await);
        })
        .with_providers(|providers| {
            // First: a tenant's process checks its connection before any provider reads the database.
            #[cfg(feature = "tenancy")]
            providers.add(crate::tenancy::provider());
            providers.add(LoadFeaturesFirst);
            let authentication = AuthenticationServiceProvider::<User>::new()
                .home(home::show)
                .two_factor_setup(laravel_rust_authentication::security::show::<User>)
                .mail_works(|| async { Ok(MailStatus::current().await?.is_working()) });
            // No test asks Have I Been Pwned over the network; the sign-in still takes the way through it.
            #[cfg(feature = "testing")]
            let authentication = authentication.fake_breach_service();
            providers.add(authentication);
            let permissions = PermissionsServiceProvider::new::<User>(permissions::declared())
                .keep_for_self(KEPT_FOR_SELF.iter().copied())
                .confirm_passwords_with(RolePasswords);
            #[cfg(feature = "mcp")]
            let permissions = permissions.other_holders([SERVICE_ACCOUNT_TABLES]);
            providers.add(permissions);
            #[cfg(feature = "mcp")]
            add_mcp(providers);
            #[cfg(feature = "monitor")]
            providers.add(MonitorServiceProvider::<User>::new());
            providers.add(crate::audit::provider());
            modules::register(providers);
            providers.add(DevtoolsServiceProvider::new().with_admitting_gate(Devtools));
            let wayfinder = WayfinderServiceProvider::new().with_page_without_props("Error");
            // The parts of pages that come with MCP and OAuth, which `BuildPart` finds among the page modules.
            #[cfg(feature = "mcp")]
            let wayfinder = wayfinder
                .with_page_without_props("parts/ProfileMcp")
                .with_page_without_props("parts/UserMcpTokens");
            #[cfg(feature = "oauth")]
            let wayfinder = wayfinder
                .with_page_without_props("parts/ProfileAgents")
                .with_page_without_props("parts/ServiceAccountClients");
            providers.add(wayfinder);
            providers.add(security_headers::provider());
        })
        .with_routing(|routing, _| {
            // The packages' addresses for clients, `/mcp`, `/oauth/token` and `/csp-reports`, without `/api` before them.
            routing.web(routes::web::routes).api_prefix("").health("/up");
            #[cfg(feature = "mcp")]
            routing.api(|route| {
                // A tenant's agents sign in with a personal token: OAuth is the operator's, at its own hosts.
                route
                    .middleware(crate::http::middleware::mcp_without_oauth_at_tenants)
                    .group(laravel_rust_mcp_access::routes::<mcp::Actor>);
                #[cfg(feature = "oauth")]
                laravel_rust_oauth::client_routes(route);
            });
        })
        .booted(async |_| {
            ensure_key_works()?;
            ensure_no_debug_mode()
        })
        .with_middleware(|middleware, config| {
            middleware.trust_proxies(config.section::<Proxies>().trusted.as_slice());
            // The sidebar writes this cookie itself in the browser, so it stays unencrypted.
            middleware.replace(EncryptCookies::except(["sidebar_state"]));
            middleware.append(cache_built_assets);
            // Before routing and the sign-in, so that a tenant's host doesn't even send a guest to the login.
            #[cfg(feature = "mcp")]
            middleware.append(crate::http::middleware::oauth_only_central);
            middleware.append(find_no_page_in_the_visitors_language);

            middleware.web(|web| {
                // Before Inertia, so the shared props already speak the user's language.
                web.append(user_locale)
                    .append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

/// The MCP endpoint, the tokens it takes and, in a build with OAuth, the agents' sign-in, with the service accounts as
/// holders of both, and the migrations of the service accounts' tables.
#[cfg(feature = "mcp")]
fn add_mcp(providers: &mut laravel::foundation::Providers) {
    providers.add(
        ApiTokensServiceProvider::new::<User>()
            .prefix(TOKEN_PREFIX)
            .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<mcp::Area>())),
    );
    #[cfg(feature = "oauth")]
    providers.add(
        OAuthServiceProvider::new::<User>(laravel_rust_mcp_access::resource)
            .scopes(laravel_rust_mcp_access::abilities::<mcp::Area>())
            .service_accounts::<ServiceAccount>(),
    );
    providers.add(mcp::McpProvider);
}

/// How an error answers a visit from a page: where it can, the page stays, with a toast that says what happened.
fn answer_errors(errors: &mut Errors) {
    // Only where the browser doesn't vouch for its own origin (plain HTTP, older browsers) does a
    // form whose session expired fail the CSRF check; elsewhere the login page tells them.
    errors.render(|_: &TokenMismatch, request, status| {
        if request.header("X-Inertia").is_some() {
            return Some(
                Toast::info("app.page_expired")
                    .with(Redirect::back().status(303))
                    .into_response(),
            );
        }
        // A form sent without Inertia gets a page in the visitor's language instead of the framework's English one,
        // and a JSON client keeps the framework's answer.
        (!request.expects_json()).then(|| (status, view("errors.page-expired", ())).into_response())
    });
    errors.respond(|response, _error, request| {
        // Too many tries in a row, such as of taken addresses: the form stays, and a toast says to wait.
        if response.status() == 429 && request.header("X-Inertia").is_some() {
            return Toast::error("app.errors.429")
                .with(Redirect::back().status(303))
                .into_response();
        }
        // A role deleted meanwhile, from another tab or by someone else: back to the list, not a dead end.
        if response.status() == 404
            && request.header("X-Inertia").is_some()
            && (request.route_is(roles::edit) || request.route_is(roles::update) || request.route_is(roles::destroy))
            && let Ok(list) = route!(roles::index)
        {
            return Toast::error("app.roles.gone")
                .with(Redirect::to(list).status(303))
                .into_response();
        }

        response
    });
}

/// Without a key that works, every session, signed link and queued mail fails, while `/up`, which a deploy trusts,
/// would still answer: the app doesn't boot. A fresh checkout runs `key:generate` first, so it may boot without one.
fn ensure_key_works() -> laravel::Result<()> {
    let app = &laravel::config().app;
    if !matches!(app.env, Environment::Local | Environment::Testing) {
        // `key:generate`, which the framework's message names, can't boot here either.
        Encrypter::from_config(app).context(
            "outside local and testing the app needs a working APP_KEY to start, `key:generate` included: set it to \
             `base64:` followed by what `openssl rand -base64 32` prints",
        )?;
    }

    Ok(())
}

/// Debug mode answers a failing request with its source, configuration and stack, to whoever sent it: outside local
/// and testing the app doesn't boot with it, as with a key that doesn't work.
fn ensure_no_debug_mode() -> laravel::Result<()> {
    let app = &laravel::config().app;
    if app.debug && !matches!(app.env, Environment::Local | Environment::Testing) {
        return Err(laravel::Error::msg(
            "outside local and testing the app doesn't start with APP_DEBUG=true, which shows every visitor the \
             details of a failing request: set APP_DEBUG=false",
        ));
    }

    Ok(())
}

pub fn create() -> Application {
    configure().create()
}
