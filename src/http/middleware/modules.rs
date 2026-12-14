use laravel::auth::Auth;
use laravel::http::{Next, middleware};
use laravel::model::update;
use laravel::prelude::*;

use crate::models::User;
use crate::modules::Module;

// Hovering a module link prefetches the module, which is no visit yet, so it doesn't count as the module used last.
#[middleware]
pub async fn remember(
    auth: Auth<User>,
    request: Request,
    next: Next,
    module: &'static Module,
) -> laravel::Result<Response> {
    if !request.prefetch()
        && let Some(mut user) = auth.user().await?
        && user.last_used_module() != Some(module)
    {
        update!(user {
            last_module: Some(module.name)
        })
        .await?;
    }

    Ok(next.run(request).await)
}

// A switched-off module answers like a page that was never there.
#[middleware]
pub async fn ensure_enabled(request: Request, next: Next, module: &'static Module) -> laravel::Result<Response> {
    laravel::abort_unless(module.is_enabled().await?, 404)?;

    Ok(next.run(request).await)
}
