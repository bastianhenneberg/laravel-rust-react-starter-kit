use std::time::Duration;

use laravel::rate_limit::{self, Limit};

/// Counts an attempt under `key`. Over the limit, the seconds to wait, for the message that says so.
pub async fn attempt(key: &str, limit: Limit) -> laravel::Result<Option<u64>> {
    Ok(rate_limit::attempt(key, limit)
        .await?
        .err()
        .map(|throttled| retry_seconds(throttled.retry_after())))
}

/// The whole seconds until the next attempt, rounded up as in the `Retry-After` header and at least one, so the
/// message never tells people to try again while they're still locked out.
pub fn retry_seconds(wait: impl Into<Duration>) -> u64 {
    let millis = wait.into().as_millis().div_ceil(1_000);

    u64::try_from(millis).unwrap_or(u64::MAX).max(1)
}
