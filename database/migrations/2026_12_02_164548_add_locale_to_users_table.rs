use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            // Empty means the browser decides...
            table.string("locale").nullable();
        })
        .await
}
