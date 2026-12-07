use laravel::auth::Auth;
use laravel::http::{HeaderValue, Next, middleware};
use laravel::prelude::*;
use laravel_rust_localization::{Detector, Scope};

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
#[middleware]
pub async fn user_locale(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let (Some(user), Some(scope)) = (auth.user().await?, Scope::current()) else {
        return Ok(next.run(request).await);
    };
    let supported = scope.supported().unwrap_or_default().to_vec();
    let Some(locale) = user.chosen_locale(&supported) else {
        return Ok(next.run(request).await);
    };

    let tag = locale.tag();
    let response = Scope::new(scope.translator().clone(), locale)
        .with_supported(supported)
        .run(next.run(request))
        .await;

    Ok(match HeaderValue::from_str(&tag) {
        Ok(value) => response.with_header("content-language", value),
        Err(_) => response,
    })
}
