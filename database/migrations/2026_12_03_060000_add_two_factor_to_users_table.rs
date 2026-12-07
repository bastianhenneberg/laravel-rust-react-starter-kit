use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.text("two_factor_secret").nullable();
            table.timestamp("two_factor_confirmed_at").nullable();
            table.big_integer("two_factor_last_step").nullable();
        })
        .await
}
