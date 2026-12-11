use laravel::db::Transaction;

// The notes of the example module. A note outlives its author: deleting the account keeps the note without a name.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notes", |table| {
            table.id();
            table.string("title");
            table.text("body").nullable();
            table
                .foreign_id("created_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamps();

            // The list shows the latest change first, its ties by id.
            table.index(["updated_at", "id"]);
            // Deleting a user sets `created_by` of their notes to null, which without this index reads every note.
            table.index(["created_by"]);
        })
        .await
}
