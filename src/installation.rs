//! What belongs to the whole installation rather than to one tenant.
//!
//! In a build with tenants: the monitor, which records every tenant's requests in the operator's database; the
//! developer tools, whose traces span the process; and OAuth, which signs agents in at the application's own host. At
//! a tenant's host none of them is there: no route, no menu entry, no switch and no MCP tool.

/// Whether this runs for the installation: at one of the application's own hosts, in its own process.
#[cfg(feature = "tenancy")]
pub async fn is_central() -> laravel::Result<bool> {
    laravel_rust_multi_tenant::is_central().await
}

/// Without tenants, everything runs for the installation.
#[cfg(not(feature = "tenancy"))]
pub async fn is_central() -> laravel::Result<bool> {
    Ok(true)
}
