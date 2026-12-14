use laravel_rust_permissions::{Catalog, Permission, PermissionGroup, permission};

use crate::modules::{self, Module};

pub const MANAGE_ROLES: Permission = permission!("administration.roles");
pub const MANAGE_USERS: Permission = permission!("administration.users");
#[cfg(feature = "mcp")]
pub const MANAGE_SERVICE_ACCOUNTS: Permission = permission!("administration.service_accounts");
#[cfg(feature = "mcp")]
pub const USE_MCP: Permission = permission!("mcp.use");
#[cfg(feature = "mcp")]
pub const MANAGE_MCP: Permission = permission!("mcp.manage");
pub const VIEW_AUDIT: Permission = permission!("audit.view");
#[cfg(feature = "notes")]
pub const MANAGE_NOTES: Permission = permission!("notes.manage");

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
        "permissions.groups.administration",
        &[
            MANAGE_USERS,
            MANAGE_ROLES,
            #[cfg(feature = "mcp")]
            MANAGE_SERVICE_ACCOUNTS,
        ],
    ),
    #[cfg(feature = "mcp")]
    PermissionGroup::new("permissions.groups.mcp", &[USE_MCP, MANAGE_MCP]),
    PermissionGroup::new("permissions.groups.audit", &[VIEW_AUDIT]),
];

#[cfg(feature = "notes")]
pub const NOTES: PermissionGroup = PermissionGroup::new("permissions.groups.notes", &[MANAGE_NOTES]);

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
