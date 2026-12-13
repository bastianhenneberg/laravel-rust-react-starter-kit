use laravel::db::Transaction;

// Service accounts hold roles and permissions in tables of their own, beside users', so a user's data stays as it is
// and deleting an account deletes its entries...
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("service_accounts", |table| {
            table.id();
            table.string("name").unique();
            table.text("description").nullable();
            table.boolean("is_active").default(true);
            table.boolean("may_act_as_super_admin").default(false);
            table
                .foreign_id("created_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamps();

            // Deleting a user sets `created_by` of their service accounts to null: without the index, every
            // deletion reads the whole table to find them.
            table.index(["created_by"]);
        })
        .await?;

    tx.schema()
        .create("service_account_roles", |table| {
            table.id();
            table.foreign_id("service_account_id").constrained().cascade_on_delete();
            table.foreign_id("role_id").constrained().cascade_on_delete();

            table.unique(["service_account_id", "role_id"]);
            // Deleting a role deletes its entries here too, which without this index reads the whole table...
            table.index("role_id");
        })
        .await?;

    tx.schema()
        .create("service_account_permissions", |table| {
            table.id();
            table.foreign_id("service_account_id").constrained().cascade_on_delete();
            table.string("permission");

            table.unique(["service_account_id", "permission"]);
        })
        .await
}
