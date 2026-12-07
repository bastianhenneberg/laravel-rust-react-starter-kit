use laravel::db::{AnyTransaction, Driver};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The daily cleanup looks only at accounts never confirmed, a handful among all users...
    let sql = match tx.driver() {
        Driver::Postgres | Driver::Sqlite => {
            "CREATE INDEX users_unconfirmed_updated_at_index ON users (updated_at) WHERE email_verified_at IS NULL"
        }
        Driver::MySql | Driver::MariaDb => "CREATE INDEX users_unconfirmed_updated_at_index ON users (updated_at)",
    };

    tx.query(sql).statement().await?;

    Ok(())
}
