use laravel::auth::Auth;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel_rust_localization::{Detector, Scope, forget_locale, remember_locale};

use crate::models::{StoredLocale, User};

/// The language the browser asks for, when the app offers it; `None` when the app falls back to its default. A
/// choice made on the page, in the query or the cookie, counts as the browser's.
pub async fn offered_to_browser(request: &Request) -> laravel::Result<Option<StoredLocale>> {
    let detected = laravel::resolve::<Detector>().await?.detect(request);

    Ok(detected
        .source
        .and_then(|_| StoredLocale::offered(&detected.locale.tag())))
}

/// The language a user chose in their profile outranks the cookie and the browser, on every device.
///
/// The browser keeps it in the locale cookie as well, for an answer without the session: the framework's fallback
/// route takes only `GET` and `HEAD`, so a form sent to an address that doesn't exist finds no route, and its 404 knows
/// only the browser. Going back to the browser's language forgets it.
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
