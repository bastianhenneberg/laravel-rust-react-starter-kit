use laravel::auth::Auth;
use laravel::http::{Method, Next, middleware};
use laravel::lang;
use laravel::prelude::*;
use laravel_rust_localization::{Detector, PrefersLocale, forget_locale, remember_locale};

use crate::models::User;

/// The language a user chose in their profile outranks the cookie and the browser, on every device.
///
/// A page they open leaves it in the locale cookie as well, for an answer without the session: the framework's fallback
/// takes only `GET` and `HEAD`, on purpose, so a form sent to an address that doesn't exist finds no route, and its 404
/// knows only the browser. Going back to the browser's language forgets it. Signing out leaves it in the browser, as a
/// choice made on this device, so the sign-in page speaks the language of whoever used the browser last.
#[middleware]
pub async fn user_locale(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Ok(next.run(request).await);
    };
    let detector = laravel::resolve::<Detector>().await?;
    let chosen = user
        .locale
        .as_ref()
        .and_then(PrefersLocale::preferred_locale)
        .and_then(|locale| detector.offered(&locale));
    let opens_a_page = matches!(*request.method(), Method::GET | Method::HEAD);

    match chosen {
        Some(locale) => {
            lang::set_locale(locale.tag());
            if opens_a_page {
                remember_locale(&locale);
            }
        }
        None if opens_a_page => forget_locale(),
        None => {}
    }

    Ok(next.run(request).await)
}
