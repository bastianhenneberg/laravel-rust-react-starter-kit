use laravel::http::{Next, middleware};
use laravel::inertia;
use laravel::prelude::*;
use laravel_rust_authentication::security::Confirmation;

use crate::models::User;

/// Gives a package's page, whose props the app doesn't make, how the person confirms who they are: the prop
/// `confirmation`, which `PackageUi` draws where the page asks for it.
#[middleware]
pub async fn share_confirmation(request: Request, next: Next) -> laravel::Result<Response> {
    if let Some(user) = request.user::<User>().await?
        && !request.wants_json()
    {
        inertia::share("confirmation", Confirmation::of(&user, request.session()?).await?)?;
    }

    Ok(next.run(request).await)
}
