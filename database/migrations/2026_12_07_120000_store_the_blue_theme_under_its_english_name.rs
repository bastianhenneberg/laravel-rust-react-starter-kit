use laravel::db::AnyTransaction;

// The theme was stored under its first, German name. The audit log keeps what it wrote then.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE features SET value = '\"blue\"' WHERE name = 'theme' AND value = '\"blau\"'")
        .statement()
        .await?;

    Ok(())
}
