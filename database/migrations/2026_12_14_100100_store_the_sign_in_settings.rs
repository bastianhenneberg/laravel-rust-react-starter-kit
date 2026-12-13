use laravel::db::Transaction;

// Where an installation stores no sign-in settings, the authentication package's defaults apply. This one starts
// with two of its own: passkeys on, as the safest way in costs nobody anything who adds none, and the address
// unconfirmed until mail works, as a link to confirm it couldn't arrive before. Super admin → Sign-in changes both.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO features (name, scope, value, created_at, updated_at) \
         SELECT 'authentication_methods', '__laravel_global', \
             '{\"registration\":false,\"email_verification\":false,\"password_reset\":true,\
             \"two_factor\":\"optional\",\"managers_need_second_factor\":true,\"magic_link\":\"off\",\
             \"magic_link_minutes\":10,\"passkeys\":true,\"new_device_mail\":true}', \
             CURRENT_TIMESTAMP, CURRENT_TIMESTAMP \
         WHERE NOT EXISTS (SELECT 1 FROM features WHERE name = 'authentication_methods' \
             AND scope = '__laravel_global')",
    )
    .statement()
    .await?;

    Ok(())
}
