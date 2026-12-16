use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;
use laravel_rust_localization::{Detector, Scope, Translator};

/// A form sent to an address that doesn't exist finds no route, so neither the session nor Inertia's Error page is
/// there, and the framework's own page would be English. Inside the locale the request was detected in, a plain form
/// gets `errors/404.html` in the visitor's language. A visit from a page goes back to the page it came from instead of
/// showing the HTML in a modal: in practice a page from before a release, whose address is gone, and Inertia loads it
/// anew when its assets changed. A JSON client keeps its 404.
#[middleware]
pub async fn find_no_page_in_the_visitors_language(request: Request, next: Next) -> Response {
    let sent = !matches!(*request.method(), Method::GET | Method::HEAD) && !request.expects_json();
    let from_a_page = request.header("X-Inertia").is_some();
    let response = next.run(request).await;

    if !sent || response.status() != StatusCode::NOT_FOUND || has_a_page(&response) {
        return response;
    }
    if from_a_page {
        // Only to a referer of this application's own origin, else to the start page: never away from the app.
        return Redirect::back().status(303).into_response();
    }

    (StatusCode::NOT_FOUND, view("errors.404", ())).into_response()
}

/// The refusals the framework renders after every middleware, outside the language the request was detected in: the
/// 404 of an address without a route, and in a build with tenants the 404 of a host no tenant answers at and the 503
/// of a suspended one, which the tenant's host check gives before any language is known. Rendered here, as the
/// visitor's language detects it, they read as every other page. It runs for every host, so it reads no database; a
/// JSON client keeps the framework's answer.
#[middleware]
pub async fn refusals_in_the_visitors_language(request: Request, next: Next) -> laravel::Result<Response> {
    let translator = laravel::resolve::<Translator>().await?;
    let detector = laravel::resolve::<Detector>().await?;
    let scope = Scope::new((*translator).clone(), detector.detect(&request).locale)
        .with_supported(detector.supported().to_vec());
    let a_page = !request.expects_json();
    let response = next.run(request).await;

    let status = response.status();
    let view_name = match status {
        StatusCode::NOT_FOUND => "errors.404",
        StatusCode::SERVICE_UNAVAILABLE => "errors.503",
        _ => return Ok(response),
    };
    if !a_page || has_a_page(&response) {
        return Ok(response);
    }

    Ok(scope
        .run(async move { (status, view(view_name, ())).into_response() })
        .await)
}

/// Whether something rendered the response already, as a route's Error page comes with its content type. The framework
/// renders a refusal without one only after the global middleware, and so does a bare status from a handler, such as
/// the `404` the sign-in pages give while they're switched off.
fn has_a_page(response: &Response) -> bool {
    response.headers().contains_key("content-type")
}
