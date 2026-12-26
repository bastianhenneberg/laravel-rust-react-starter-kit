use laravel::feature;
use laravel::prelude::*;
use laravel_rust_audit::AuditViewer;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::oversight;
use laravel_rust_permissions::HasPermissions;
use laravel_rust_support::text;

#[cfg(feature = "mcp")]
use crate::http::handlers::service_accounts;
use crate::http::handlers::users;
use crate::models::User;
use crate::modules::{NavIcon, NavItem};
#[cfg(feature = "mcp")]
use crate::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS};
use crate::permissions::{MANAGE_ROLES, MANAGE_USERS};

// The pages of the administration this user may open, in menu order; a package switched off has none.
pub async fn navigation(user: &User) -> laravel::Result<Vec<NavItem>> {
    let mut items = Vec::new();

    if user.has_permission(&MANAGE_USERS).await? {
        items.push(NavItem::new(text!("Users"), route!(users::index)?, NavIcon::Users));
    }

    if user.has_permission(&MANAGE_ROLES).await? && feature::active(laravel_rust_permissions::administration).await? {
        items.push(NavItem::new(
            text!("Roles"),
            route!(laravel_rust_permissions::roles::index)?,
            NavIcon::Shield,
        ));
    }

    #[cfg(feature = "mcp")]
    items.extend(mcp_pages(user).await?);

    if user.may_read_audit().await? && laravel_rust_audit::is_active().await? {
        items.push(NavItem::new(
            text!("Audit log"),
            route!(laravel_rust_audit::http::index::<User>)?,
            NavIcon::History,
        ));
    }

    Ok(items)
}

/// The service accounts, and everyone's MCP tokens with what they did while MCP is on.
#[cfg(feature = "mcp")]
async fn mcp_pages(user: &User) -> laravel::Result<Vec<NavItem>> {
    let mut items = Vec::new();

    if user.has_permission(&MANAGE_SERVICE_ACCOUNTS).await? {
        items.push(NavItem::new(
            text!("Service accounts"),
            route!(service_accounts::index)?,
            NavIcon::Bot,
        ));
    }

    if user.has_permission(&MANAGE_MCP).await? && feature::active(laravel_rust_mcp_access::endpoint).await? {
        items.push(NavItem::new(
            text!("MCP access"),
            route!(oversight::tokens::index)?,
            NavIcon::Plug,
        ));
        items.push(NavItem::new(
            text!("MCP log"),
            route!(oversight::actions::index)?,
            NavIcon::ScrollText,
        ));
    }

    Ok(items)
}
