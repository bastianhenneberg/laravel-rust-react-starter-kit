use laravel::http::{Method, Next, Redirect, Request, Response, StatusCode, middleware};
use laravel::prelude::*;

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

    if !sent || !is_404_without_a_page(&response) {
        return response;
    }
    if from_a_page {
        // Only to a referer of this application's own origin, else to the start page: never away from the app.
        return Redirect::back().status(303).into_response();
    }

    (StatusCode::NOT_FOUND, view("errors.404", ())).into_response()
}

/// A 404 that nothing has rendered yet: the one for an address without a route, which the framework renders only after
/// the global middleware, and a bare `StatusCode::NOT_FOUND` from a handler, such as the sign-in pages give while
/// they're switched off. A route's Error page comes rendered, with its content type.
fn is_404_without_a_page(response: &Response) -> bool {
    response.status() == StatusCode::NOT_FOUND && !response.headers().contains_key("content-type")
}
