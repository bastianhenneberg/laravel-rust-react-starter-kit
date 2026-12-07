use laravel::db::{AnyTransaction, col};

// A confirmed sign-in needs the secret its codes come from, and only a confirmed one has accepted a step...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.check(
                "users_two_factor_confirmed_with_secret",
                col("two_factor_confirmed_at").is_null() | col("two_factor_secret").is_not_null(),
            );
            table.check(
                "users_two_factor_step_once_confirmed",
                col("two_factor_last_step").is_null() | col("two_factor_confirmed_at").is_not_null(),
            );
        })
        .await
}
