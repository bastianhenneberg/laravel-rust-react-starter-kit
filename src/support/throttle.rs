use laravel::rate_limit::{self, Limit};
use laravel_rust_support::seconds_to_wait;

/// Counts an attempt under `key`. Over the limit, the seconds to wait, for the message that says so.
pub async fn attempt(key: &str, limit: Limit) -> laravel::Result<Option<u64>> {
    Ok(rate_limit::attempt(key, limit)
        .await?
        .err()
        .map(|throttled| seconds_to_wait(throttled.retry_after())))
}
