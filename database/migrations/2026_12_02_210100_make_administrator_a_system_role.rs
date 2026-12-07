use laravel::db::AnyTransaction;

// A system role holds the whole catalog at runtime, so its stored entries would only go stale...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE roles SET is_system = true WHERE name = 'Administrator'")
        .statement()
        .await?;

    tx.query("DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE is_system = true)")
        .statement()
        .await?;

    Ok(())
}
