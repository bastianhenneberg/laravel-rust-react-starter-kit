use laravel::db::Transaction;

// The administrator role belongs to every installation, not only to one that was seeded: it is how the first super
// admin hands the running of the application to someone else. Its name sorts after the permissions package's
// migrations, so the `roles` table and its `is_system` column exist.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO roles (name, is_system, created_at, updated_at) \
         SELECT 'Administrator', true, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP \
         WHERE NOT EXISTS (SELECT 1 FROM roles WHERE name = 'Administrator')",
    )
    .statement()
    .await?;

    Ok(())
}
