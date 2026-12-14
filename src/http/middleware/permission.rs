use laravel::auth::Authenticate;
use laravel::http::{Middleware, Next, Request, Response};
use laravel_rust_permissions::{HasPermissions, Permission};

use crate::models::User;

/// Lets through only a user who holds the permission.
///
/// Anyone else signed in gets the `404` of a path that doesn't exist, as on the packages' pages, so the area doesn't
/// show it's there; a guest goes to the login, as with `Authenticate`.
#[derive(Debug)]
pub struct OnlyWith(pub Permission);

impl Middleware for OnlyWith {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let Some(user) = request.user::<User>().await? else {
            return Authenticate.handle(request, next).await;
        };

        laravel::abort_unless(user.has_permission(&self.0).await?, 404)?;

        Ok(next.run(request).await)
    }
}
