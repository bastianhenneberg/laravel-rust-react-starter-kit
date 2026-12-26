use laravel_rust_permissions::{Catalog, Permission, PermissionGroup};
use laravel_rust_support::text;

use crate::modules::{self, Module};

pub const MANAGE_ROLES: Permission = Permission::new("administration.roles", text!("Manage roles"));
pub const MANAGE_USERS: Permission = Permission::new("administration.users", text!("Manage users"));
#[cfg(feature = "mcp")]
pub const MANAGE_SERVICE_ACCOUNTS: Permission =
    Permission::new("administration.service_accounts", text!("Manage service accounts"));
#[cfg(feature = "mcp")]
pub const USE_MCP: Permission = Permission::new("mcp.use", text!("Use MCP"));
#[cfg(feature = "mcp")]
pub const MANAGE_MCP: Permission = Permission::new("mcp.manage", text!("Manage MCP"));
pub const VIEW_AUDIT: Permission = Permission::new("audit.view", text!("Read the audit log"));
#[cfg(feature = "notes")]
pub const MANAGE_NOTES: Permission = Permission::new("notes.manage", text!("Keep notes"));

/// The names of `permissions`, as MCP answers list them.
pub fn names<'a>(permissions: impl IntoIterator<Item = &'a Permission>) -> Vec<&'static str> {
    permissions.into_iter().map(Permission::name).collect()
}

/// What nobody grants beyond what they hold themselves.
pub const KEPT_FOR_SELF: &[Permission] = &[
    MANAGE_USERS,
    MANAGE_ROLES,
    #[cfg(feature = "mcp")]
    MANAGE_SERVICE_ACCOUNTS,
    #[cfg(feature = "mcp")]
    MANAGE_MCP,
];

/// The permissions of the app itself, which hold whatever modules are on.
const APP: &[PermissionGroup] = &[
    PermissionGroup::new(
        text!("Administration"),
        &[
            MANAGE_USERS,
            MANAGE_ROLES,
            #[cfg(feature = "mcp")]
            MANAGE_SERVICE_ACCOUNTS,
        ],
    ),
    #[cfg(feature = "mcp")]
    PermissionGroup::new(text!("MCP"), &[USE_MCP, MANAGE_MCP]),
    PermissionGroup::new(text!("Audit log"), &[VIEW_AUDIT]),
];

#[cfg(feature = "notes")]
pub const NOTES: PermissionGroup = PermissionGroup::new(text!("Notes"), &[MANAGE_NOTES]);

/// Every permission the code declares, whether its module is on or not: no two may share a name, and the audit log
/// names those of earlier entries.
pub fn declared() -> Catalog {
    Catalog::new(
        APP.iter()
            .copied()
            .chain(modules::ALL.iter().filter_map(|module| module.permission_group)),
    )
}

/// What the forms offer and the administrator role grants: the app's permissions and those of the modules that are on.
///
/// A switched-off module's permission stays stored, granting nothing until the module is back.
pub async fn catalog() -> laravel::Result<Catalog> {
    let enabled = modules::enabled().await?;
    let (on, off): (Vec<&Module>, Vec<&Module>) = modules::ALL
        .iter()
        .copied()
        .partition(|module| enabled.contains(module));

    Ok(Catalog::new(
        APP.iter()
            .copied()
            .chain(on.iter().filter_map(|module| module.permission_group)),
    )
    .switched_off(off.iter().filter_map(|module| module.permission_group)))
}
