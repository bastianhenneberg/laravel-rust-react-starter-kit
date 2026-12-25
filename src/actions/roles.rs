//! What a token may do to roles beyond the role package's own rules. The browser's role pages are the package's and
//! keep its rules alone.

use laravel::db::{self, col};
use laravel::lang;
use laravel::validation::invalid;
use laravel_rust_mcp_access::arguments;
use laravel_rust_permissions::{HasPermissions, HolderTables, Role, RoleChanges};
use serde_json::Value;

/// Saves the changes `input` sends to `role` for a token, unless a person holds it.
///
/// What a held role grants is its holders' access, and its name is what an administrator goes by when giving it, both
/// of which only the browser changes.
pub async fn update_by_token(me: &impl HasPermissions, role: &mut Role, input: Value) -> laravel::Result<()> {
    let changes: RoleChanges = arguments(input).await?;

    // Boxed, as the package's saves are large futures to keep inside this one.
    Box::pin(role.change_as_checking(me, &changes, held_by_nobody)).await
}

/// Deletes `role` for a token, unless a person holds it: that takes their access away, which only the browser does.
pub async fn delete_by_token(me: &impl HasPermissions, role: Role) -> laravel::Result<()> {
    Box::pin(role.delete_as_checking(me, held_by_nobody)).await
}

/// Refuses `role` while a person holds it. The package asks under the lock of the role's row, in the transaction that
/// changes it: giving someone the role checks that row for its foreign key and so waits, and a giving that came first
/// is counted once it commits.
async fn held_by_nobody(role: &Role) -> laravel::Result<()> {
    let held = db::table(HolderTables::USERS.roles)
        .filter(col("role_id").eq(role.id))
        .exists()
        .await?;
    if held {
        invalid!(role => lang::get!("People hold this role. It changes or goes only in the browser."));
    }

    Ok(())
}
