use laravel::db::Transaction;

// The theme was stored under its first, German name. The audit log keeps what it wrote then.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE features SET value = '\"blue\"' WHERE name = 'theme' AND value = '\"blau\"'")
        .statement()
        .await?;

    Ok(())
}
