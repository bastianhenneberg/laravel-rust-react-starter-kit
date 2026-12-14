use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};

use crate::models::User;

// Everyone but a super admin, guests included, must not even learn that this area exists...
#[middleware]
pub async fn ensure_super_admin(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let user = auth.user().await?;

    laravel::abort_unless(user.is_some_and(|user| user.is_super_admin), 404)?;

    Ok(next.run(request).await)
}
