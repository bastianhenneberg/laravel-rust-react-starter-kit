use laravel::db::AnyTransaction;

// The authentication package takes over signing in. Only copies: the old columns and the old settings stay, under
// their own names, so going back to the version before loses nothing...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        // The package finds accounts by their address in lower case; two that differ only in case would become one...
        "DO $$ BEGIN
            IF EXISTS (SELECT 1 FROM users GROUP BY lower(email) HAVING count(*) > 1) THEN
                RAISE EXCEPTION 'Some accounts share an address apart from upper and lower case. Merge them first: SELECT lower(email), array_agg(id) FROM users GROUP BY lower(email) HAVING count(*) > 1';
            END IF;
        END $$",
        "UPDATE users SET email = lower(email) WHERE email <> lower(email)",
        // A confirmed secret signs in; one that waited for its first code goes on waiting. The secrets are encrypted
        // with APP_KEY in both places. The old recovery codes are digests the package can't check: the security page
        // offers new ones...
        "INSERT INTO authentication_two_factor (user_id, secret, pending_secret, confirmed_at, last_step, created_at, updated_at)
            SELECT id,
                CASE WHEN two_factor_confirmed_at IS NOT NULL THEN two_factor_secret END,
                CASE WHEN two_factor_confirmed_at IS NULL THEN two_factor_secret END,
                two_factor_confirmed_at, two_factor_last_step, now(), now()
            FROM users WHERE two_factor_secret IS NOT NULL
            ON CONFLICT (user_id) DO NOTHING",
        // Browsers the framework remembered sign in no more: the package remembers them its own way...
        "UPDATE users SET remember_token = NULL WHERE remember_token IS NOT NULL",
        // The switches as they were, the old defaults where nobody saved any. Registering needs the address confirmed,
        // and whoever manages accounts needs a second factor from now on, also where the rest doesn't...
        "INSERT INTO features (name, scope, value, created_at, updated_at)
            SELECT 'authentication_methods', scope, json_build_object(
                    'registration', coalesce((value::json->>'registration')::boolean, false)
                        AND coalesce((value::json->>'email_verification')::boolean, false),
                    'email_verification', coalesce((value::json->>'email_verification')::boolean, false),
                    'password_reset', coalesce((value::json->>'password_reset')::boolean, true),
                    'two_factor', CASE WHEN coalesce((value::json->>'two_factor_required')::boolean, false)
                        THEN 'required' ELSE 'optional' END,
                    'managers_need_second_factor', true,
                    'magic_link', 'off',
                    'magic_link_minutes', 10,
                    'passkeys', false,
                    'new_device_mail', true
                )::text, now(), now()
            FROM features AS old WHERE name = 'authentication'
                AND NOT EXISTS (SELECT 1 FROM features WHERE name = 'authentication_methods' AND scope = old.scope)",
        "INSERT INTO features (name, scope, value, created_at, updated_at)
            SELECT 'authentication_methods', '__laravel_global',
                '{\"registration\":false,\"email_verification\":false,\"password_reset\":true,\"two_factor\":\"optional\",\"managers_need_second_factor\":true,\"magic_link\":\"off\",\"magic_link_minutes\":10,\"passkeys\":false,\"new_device_mail\":true}',
                now(), now()
            WHERE NOT EXISTS (SELECT 1 FROM features WHERE name = 'authentication_methods' AND scope = '__laravel_global')",
        // The package's switch for its pages is called `authentication`...
        "UPDATE features SET name = 'authentication_legacy' WHERE name = 'authentication'",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
