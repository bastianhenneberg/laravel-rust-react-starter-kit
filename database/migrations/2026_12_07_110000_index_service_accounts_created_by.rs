use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Deleting a user sets `created_by` of their service accounts to null: without the index, every deletion reads the
    // whole table to find them.
    tx.schema()
        .alter("service_accounts", |table| {
            table.index(["created_by"]);
        })
        .await
}
