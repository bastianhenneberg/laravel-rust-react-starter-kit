use laravel::db::AnyTransaction;

// Passkeys are the safest way in this application has, and they cost nobody anything: whoever adds none notices
// nothing. The package leaves them off until an installation says otherwise; this one says so...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE features SET value = jsonb_set(value::jsonb, '{passkeys}', 'true')::text, updated_at = now()
            WHERE name = 'authentication_methods'",
    )
    .statement()
    .await?;

    Ok(())
}
