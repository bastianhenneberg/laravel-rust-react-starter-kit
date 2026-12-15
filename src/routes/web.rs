use laravel::auth::Authenticate;
use laravel::prelude::*;
use laravel::routing::{Action, resource};

#[cfg(feature = "mcp")]
use crate::http::handlers::service_accounts;
use crate::http::handlers::{avatars, home, profile, super_admin, users};
use crate::http::middleware::{OnlyWith, central_only, ensure_super_admin};
use crate::models::User;
use crate::permissions::MANAGE_USERS;
#[cfg(feature = "mcp")]
use crate::permissions::{MANAGE_SERVICE_ACCOUNTS, USE_MCP};
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::IssuingLimit;

pub fn routes(route: &mut Router) {
    // Signing in and out, the second factor, a forgotten password and registering, with their pages.
    laravel_rust_authentication::routes::<User>(route);

    route.middleware(Authenticate).group(|route| {
        route.get("/", home::show);

        route.get("/profile", profile::edit);
        route.put("/profile", profile::update);
        route.delete("/profile", profile::destroy);
        route.put("/profile/locale", profile::locale::update);
        route.put("/profile/appearance", profile::appearance::update);
        route.post("/profile/email", profile::pending_email::store);
        route.delete("/profile/email", profile::pending_email::destroy);
        route.get("/profile/email/{user}/confirmation", profile::email_confirmation::edit);
        route.put(
            "/profile/email/{user}/confirmation",
            profile::email_confirmation::update,
        );
        route.post("/profile/avatar", profile::avatar::store);
        route.delete("/profile/avatar", profile::avatar::destroy);

        route.get("/avatars/{avatar}", avatars::show);

        // Sudo, the password, the second factor, the devices and the security log, on the security page.
        route
            .prefix("/profile")
            .group(laravel_rust_authentication::account_routes::<User>);

        #[cfg(feature = "mcp")]
        route.middleware(OnlyWith(USE_MCP)).group(own_mcp);
    });

    route.prefix("/administration").group(administration);

    // Without `Authenticate`: a guest gets the same 404 as on a path that doesn't exist, not the login, so it learns
    // nothing of the area.
    route
        .prefix("/super-admin")
        .middleware(ensure_super_admin)
        .group(|route| {
            // Answers 404 at a tenant's host, and asks `TenantOperator` itself.
            #[cfg(feature = "tenancy")]
            laravel_rust_multi_tenant::routes::<User>(route);
            // The process's, which every tenant's requests run in: the operator's alone.
            route.middleware(central_only).group(|route| {
                #[cfg(feature = "monitor")]
                laravel_rust_monitor::routes::<User>(route);
                #[cfg(feature = "monitor")]
                route.put("/monitoring", super_admin::monitoring::update);
                route.put("/devtools", super_admin::devtools::update);
            });
            route.get("/modules", super_admin::modules::index);
            route.put("/modules/{module}", super_admin::modules::update);
            route.get("/theme", super_admin::theme::edit);
            route.put("/theme", super_admin::theme::update);
            route.get("/mail", super_admin::mail::show);
            route.post("/test-mail", super_admin::test_mail::store);
            #[cfg(feature = "mcp")]
            laravel_rust_mcp_access::settings_routes(route);
            laravel_rust_authentication::settings_routes::<User>(route);
        });

    route.fallback(async || laravel::abort(404));
}

/// The pages of the administration, each behind its permission.
fn administration(route: &mut Router) {
    route.middleware(OnlyWith(MANAGE_USERS)).group(|route| {
        resource!(users).except([Action::Show]);
        route.delete("/users/{user}/avatar", users::avatar::destroy);
        route.post("/users/{user}/password-link", users::password_link::store);
        #[cfg(feature = "mcp")]
        route.delete("/users/{user}/mcp-tokens/{api_token}", users::mcp_tokens::destroy);
    });

    // The packages' pages bring their guard and ask the account itself: whether it manages accounts, roles, or MCP.
    laravel_rust_authentication::admin_routes::<User>(route);
    laravel_rust_permissions::routes::<User>(route);

    #[cfg(feature = "mcp")]
    route
        .middleware(OnlyWith(MANAGE_SERVICE_ACCOUNTS))
        .group(service_account_pages);
    #[cfg(feature = "mcp")]
    laravel_rust_mcp_access::admin_routes(route);

    // Asks `audit.view` itself, through `AuditViewer`, and answers 404 without it.
    laravel_rust_audit::routes::<User>(route);

    route
        .middleware(Authenticate)
        .middleware(ensure_super_admin)
        .group(|route| {
            route.post("/users/{user}/super-admin", users::super_admin::store);
            route.delete("/users/{user}/super-admin", users::super_admin::destroy);
        });
}

/// The signed-in user's own MCP tokens, and the agents they connected at the application's own hosts.
#[cfg(feature = "mcp")]
fn own_mcp(route: &mut Router) {
    route
        .post("/profile/mcp-tokens", profile::mcp_tokens::store)
        .middleware(IssuingLimit);
    route.delete("/profile/mcp-tokens/{api_token}", profile::mcp_tokens::destroy);
    // At a tenant's host `oauth_only_central` answers them 404 first.
    #[cfg(feature = "oauth")]
    laravel_rust_oauth::routes(route);
}

/// The service accounts, with their tokens and the clients that get tokens for them.
#[cfg(feature = "mcp")]
fn service_account_pages(route: &mut Router) {
    resource!(service_accounts).except([Action::Show]);
    route
        .post(
            "/service-accounts/{service_account}/mcp-tokens",
            service_accounts::mcp_tokens::store,
        )
        .middleware(IssuingLimit);
    route.delete(
        "/service-accounts/{service_account}/mcp-tokens/{api_token}",
        service_accounts::mcp_tokens::destroy,
    );
    #[cfg(feature = "oauth")]
    route.middleware(central_only).group(service_account_clients);
}

/// A service account's clients, which get tokens with their secret, in a build with OAuth: at the application's own
/// hosts, where its authorization server is.
#[cfg(feature = "oauth")]
fn service_account_clients(route: &mut Router) {
    route.post(
        "/service-accounts/{service_account}/oauth-clients",
        service_accounts::oauth_clients::store,
    );
    route.delete(
        "/service-accounts/{service_account}/oauth-clients/{client}",
        service_accounts::oauth_clients::destroy,
    );
    route.put(
        "/service-accounts/{service_account}/oauth-clients/{client}/secret",
        service_accounts::oauth_client_secrets::update,
    );
}
