use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name");
            table.string("email").unique();
            table.timestamp("email_verified_at").nullable();
            // A new address the user asked for, which counts only once a link sent there confirms it.
            table.string("pending_email").nullable();
            table.string("password");
            table.remember_token();
            table.boolean("is_active").default(true);
            table.boolean("is_super_admin").default(false);
            // Empty means the browser decides.
            table.string("locale").nullable();
            // The language the browser last asked for, for mail to someone who chose none.
            table.string("mail_locale").nullable();
            table.string("appearance").default("system");
            table.string("last_module").nullable();
            table.string("avatar").nullable();
            // Tokens and OAuth grants from before it no longer work.
            table.timestamp("credentials_changed_at").nullable();
            table.timestamps();
        })
        .await?;

    // The daily cleanup looks only at accounts never confirmed, a handful among all users: where the database can,
    // the index holds only those.
    let unconfirmed = match tx.driver() {
        Driver::Postgres | Driver::Sqlite => {
            "CREATE INDEX users_unconfirmed_updated_at_index ON users (updated_at) WHERE email_verified_at IS NULL"
        }
        Driver::MySql | Driver::MariaDb => "CREATE INDEX users_unconfirmed_updated_at_index ON users (updated_at)",
    };
    tx.query(unconfirmed).statement().await?;

    tx.schema()
        .create("sessions", |table| {
            table.string("id").primary();
            table.big_integer("user_id").nullable().index();
            table.string("ip_address").length(45).nullable();
            table.text("user_agent").nullable();
            table.long_text("payload");
            table.timestamp("last_activity").index();
        })
        .await
}
