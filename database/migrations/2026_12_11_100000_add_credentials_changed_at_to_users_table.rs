use laravel::db::Transaction;

// Tokens and OAuth grants from before it no longer work (`tokens_valid_since`). The security log fills it for what it
// still holds, the last 90 days: a new password, a reset second factor or sessions ended from the console.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.timestamp("credentials_changed_at").nullable();
        })
        .await?;
    if tx.schema().has_table("authentication_events").await? {
        tx.query(
            "UPDATE users SET credentials_changed_at = changed.at
                FROM (SELECT user_id, MAX(created_at) AS at FROM authentication_events
                    WHERE kind IN ('password_changed', 'password_reset', 'two_factor_reset', 'sessions_ended')
                    GROUP BY user_id) AS changed
                WHERE users.id = changed.user_id",
        )
        .statement()
        .await?;
    }

    Ok(())
}
