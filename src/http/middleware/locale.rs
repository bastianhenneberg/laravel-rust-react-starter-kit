use laravel::auth::Auth;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel_rust_localization::{Scope, forget_locale, remember_locale};

use crate::models::User;

/// The language a user chose in their profile outranks the cookie and the browser, on every device.
///
/// The browser keeps it in the locale cookie as well, for an answer without the session: the framework's fallback
/// route takes only `GET` and `HEAD`, so a form sent to an address that doesn't exist finds no route, and its 404 knows
/// only the browser. Going back to the browser's language forgets it. Signing out leaves it in the browser, as a choice
/// made on this device, so the sign-in page speaks the language of whoever used the browser last.
#[middleware]
pub async fn user_locale(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let (Some(user), Some(scope)) = (auth.user().await?, Scope::current()) else {
        return Ok(next.run(request).await);
    };
    let supported = scope.supported().unwrap_or_default();
    let Some(locale) = user.chosen_locale(supported) else {
        forget_locale();
        return Ok(next.run(request).await);
    };
    remember_locale(&locale);

    Ok(scope.with_locale(locale).run(next.run(request)).await)
}
