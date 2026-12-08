use laravel::feature;
use laravel::prelude::*;
use laravel_rust_audit::AuditViewer;
use laravel_rust_mcp_access::oversight;
use laravel_rust_permissions::HasPermissions;

use crate::http::handlers::{service_accounts, users};
use crate::models::User;
use crate::modules::{NavIcon, NavItem};
use crate::permissions::{MANAGE_MCP, MANAGE_ROLES, MANAGE_SERVICE_ACCOUNTS, MANAGE_USERS};

// The pages of the administration this user may open, in menu order; a package switched off has none...
pub async fn navigation(user: &User) -> laravel::Result<Vec<NavItem>> {
    let mut items = Vec::new();

    if user.has_permission(&MANAGE_USERS).await? {
        items.push(NavItem::new("app.nav.users", route!(users::index)?, NavIcon::Users));
    }

    if user.has_permission(&MANAGE_ROLES).await? && feature::active(laravel_rust_permissions::administration).await? {
        items.push(NavItem::new(
            "app.nav.roles",
            route!(laravel_rust_permissions::roles::index)?,
            NavIcon::Shield,
        ));
    }

    if user.has_permission(&MANAGE_SERVICE_ACCOUNTS).await? {
        items.push(NavItem::new(
            "app.nav.service_accounts",
            route!(service_accounts::index)?,
            NavIcon::Bot,
        ));
    }

    if user.has_permission(&MANAGE_MCP).await? && feature::active(laravel_rust_mcp_access::endpoint).await? {
        items.push(NavItem::new(
            "app.nav.mcp_tokens",
            route!(oversight::tokens::index)?,
            NavIcon::Plug,
        ));
        items.push(NavItem::new(
            "app.nav.mcp_actions",
            route!(oversight::actions::index)?,
            NavIcon::ScrollText,
        ));
    }

    if user.may_read_audit().await? && laravel_rust_audit::is_active().await? {
        items.push(NavItem::new(
            "app.nav.audit",
            route!(laravel_rust_audit::http::index::<User>)?,
            NavIcon::History,
        ));
    }

    Ok(items)
}
