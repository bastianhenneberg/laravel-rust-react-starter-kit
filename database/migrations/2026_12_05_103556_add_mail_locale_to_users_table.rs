use laravel::db::AnyTransaction;

// The language the browser last asked for, for mail to someone who chose none: `locale` stays theirs to choose...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("mail_locale").nullable();
        })
        .await
}
