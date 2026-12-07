//! What a token may do to roles beyond the role package's own rules. The browser's role pages are the package's and
//! keep its rules alone.

use laravel::db::{self, col};
use laravel::validation::invalid;
use laravel_rust_localization::trans;
use laravel_rust_mcp_access::arguments;
use laravel_rust_permissions::{HasPermissions, HolderTables, Role, RoleChanges};
use serde_json::Value;

/// Saves the changes `input` sends to `role` for a token, unless a person holds it: what it grants is their access,
/// and its name is what an administrator goes by when giving it, both of which only the browser changes.
/// Whether someone holds it is asked before the input is read, so that a refusal says no more than that.
pub async fn update_by_token(me: &impl HasPermissions, role: &mut Role, input: Value) -> laravel::Result<()> {
    db::transaction(async |_| {
        ensure_held_by_nobody(role).await?;
        let changes: RoleChanges = arguments(input).await?;

        // Boxed, as the package's saves are large futures to keep inside this one...
        Box::pin(role.change_as(me, &changes)).await
    })
    .await
}

/// Deletes `role` for a token, unless a person holds it: that takes their access away, which only the browser does.
pub async fn delete_by_token(me: &impl HasPermissions, role: Role) -> laravel::Result<()> {
    db::transaction(async |_| {
        ensure_held_by_nobody(&role).await?;

        Box::pin(role.delete_as(me)).await
    })
    .await
}

/// Refuses `role` while a person holds it, asked in the transaction that changes it. It locks the role's row until
/// that transaction ends: giving someone the role checks that row for its foreign key and so waits, and a giving that
/// came first is counted once it commits. Locking the role's rows in `user_roles` wouldn't do, as a new holder's row
/// isn't there yet to lock.
async fn ensure_held_by_nobody(role: &Role) -> laravel::Result<()> {
    Role::query()
        .filter(Role::id.eq(role.id))
        .lock_for_update()
        .pluck::<_, i64>(Role::id)
        .await?;

    let held = db::table(HolderTables::USERS.roles)
        .filter(col("role_id").eq(role.id))
        .exists()
        .await?;
    if held {
        invalid!(role => trans("validation.role_held_by_people"));
    }

    Ok(())
}
