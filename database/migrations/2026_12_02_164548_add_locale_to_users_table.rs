use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            // Empty means the browser decides...
            table.string("locale").nullable();
        })
        .await
}
