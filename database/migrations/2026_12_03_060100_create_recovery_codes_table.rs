use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("recovery_codes", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("code_hash").length(64);
            table.timestamps();
            // Checking a code is one hit on it, and so is deleting an account's codes...
            table.unique(["user_id", "code_hash"]);
        })
        .await
}
