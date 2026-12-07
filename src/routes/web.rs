use laravel::auth::Authenticate;
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;
use laravel::routing::{Action, resource};
use laravel_rust_permissions::RequirePermission;

use crate::http::handlers::{avatars, home, profile, service_accounts, super_admin, users};
use crate::http::middleware::ensure_super_admin;
use crate::models::User;
use crate::permissions::{MANAGE_MCP, MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS, USE_MCP};

pub fn routes(route: &mut Router) {
    // Signing in and out, the second factor, a forgotten password and registering, with their pages...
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

        // Sudo, the password, the second factor, the devices and the security log, on the security page...
        route
            .prefix("/profile")
            .group(laravel_rust_authentication::account_routes::<User>);

        route
            .middleware(RequirePermission::<User>::new(USE_MCP))
            .group(|route| {
                route.post("/profile/mcp-tokens", profile::mcp_tokens::store);
                route.delete("/profile/mcp-tokens/{api_token}", profile::mcp_tokens::destroy);
                laravel_rust_oauth::routes(route);
            });
    });

    route.prefix("/administration").group(administration);

    // Without `Authenticate`: a guest gets the same 404 as on a path that doesn't exist, not the login, so it learns
    // nothing of the area...
    route
        .prefix("/super-admin")
        .middleware(ensure_super_admin)
        .group(|route| {
            laravel_rust_monitor::routes::<User>(route);
            route.get("/modules", super_admin::modules::index);
            route.put("/modules/{module}", super_admin::modules::update);
            route.put("/devtools", super_admin::devtools::update);
            route.put("/monitoring", super_admin::monitoring::update);
            route.get("/theme", super_admin::theme::edit);
            route.put("/theme", super_admin::theme::update);
            route.get("/mail", super_admin::mail::show);
            route.post("/test-mail", super_admin::test_mail::store);
            laravel_rust_mcp_access::settings_routes(route);
            laravel_rust_authentication::settings_routes::<User>(route);
        });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}

/// The pages of the administration, each behind its permission.
fn administration(route: &mut Router) {
    route
        .middleware(RequirePermission::<User>::new(MANAGE_USERS))
        .group(|route| {
            resource!(users).except([Action::Show]);
            route.delete("/users/{user}/avatar", users::avatar::destroy);
            route.post("/users/{user}/password-link", users::password_link::store);
            route.delete("/users/{user}/mcp-tokens/{api_token}", users::mcp_tokens::destroy);
        });

    // Everyone's security log and resetting another account's second factor: the package asks the account itself
    // whether it manages others...
    route
        .middleware(RequirePermission::<User>::new(MANAGE_USERS))
        .group(laravel_rust_authentication::admin_routes::<User>);

    route
        .middleware(RequirePermission::<User>::new(MANAGE_ROLES))
        .group(laravel_rust_permissions::routes);

    route
        .middleware(RequirePermission::<User>::new(MANAGE_SERVICE_ACCOUNTS))
        .group(|route| {
            resource!(service_accounts).except([Action::Show]);
            route.post(
                "/service-accounts/{service_account}/mcp-tokens",
                service_accounts::mcp_tokens::store,
            );
            route.delete(
                "/service-accounts/{service_account}/mcp-tokens/{api_token}",
                service_accounts::mcp_tokens::destroy,
            );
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
        });

    route
        .middleware(RequirePermission::<User>::new(MANAGE_MCP))
        .group(laravel_rust_mcp_access::admin_routes);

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
