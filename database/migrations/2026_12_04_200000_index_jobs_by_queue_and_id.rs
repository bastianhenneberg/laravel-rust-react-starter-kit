use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The worker takes the oldest job of a queue: with `id` in the index it reads it straight off.
    // `queue::tables!` builds this index itself since laravel-rust 0.2, so only a database created
    // before still has the old one.
    if !tx.schema().has_index("jobs", ["queue"]).await? {
        return Ok(());
    }

    tx.schema()
        .alter("jobs", |table| {
            table.drop_index(["queue"]);
            table.index(["queue", "id"]);
        })
        .await
}
