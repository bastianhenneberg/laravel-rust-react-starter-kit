use laravel::http::{Next, Request, Response, middleware};

use crate::installation::is_central;

/// Answers `404` at a tenant's host, as a path that doesn't exist, for what belongs to the whole installation.
#[middleware]
pub async fn central_only(request: Request, next: Next) -> laravel::Result<Response> {
    laravel::abort_unless(is_central().await?, 404)?;

    Ok(next.run(request).await)
}
