use laravel::http::{Method, Next, Redirect, Request, Response, StatusCode, middleware};
use laravel::prelude::*;

/// A form sent to an address that doesn't exist finds no route, so neither the session nor Inertia's Error page is
/// there, and the framework's own page would be English. Inside the locale the request was detected in, a plain form
/// gets `errors/404.html` in the visitor's language. A visit from a page reloads the page it came from instead of showing
/// the HTML in a modal: in practice a page from before a release, whose address is gone. A JSON client keeps its 404.
#[middleware]
pub async fn find_no_page_in_the_visitors_language(request: Request, next: Next) -> Response {
    let sent = !matches!(*request.method(), Method::GET | Method::HEAD) && !request.expects_json();
    let from_a_page = request.header("X-Inertia").is_some();
    let response = next.run(request).await;

    if !sent || !found_no_route(&response) {
        return response;
    }
    if from_a_page {
        return reload_the_page_it_came_from();
    }

    (StatusCode::NOT_FOUND, view("errors.404", ())).into_response()
}

/// A route's own 404 comes rendered from its handler; the one for an address without a route is rendered only after
/// the global middleware, so it has no body type yet.
fn found_no_route(response: &Response) -> bool {
    response.status() == StatusCode::NOT_FOUND && !response.headers().contains_key("content-type")
}

/// Inertia's answer for a page that has to load anew: `409` with where to go. `Redirect::back()` takes the referer
/// only from this application's own origin, so a foreign referer leads to the start page, never away from the app.
fn reload_the_page_it_came_from() -> Response {
    let back = Redirect::back().into_response();
    let location = back.headers().get("location").cloned();

    match location {
        Some(location) => (StatusCode::CONFLICT, [("x-inertia-location", location)]).into_response(),
        None => StatusCode::CONFLICT.into_response(),
    }
}
