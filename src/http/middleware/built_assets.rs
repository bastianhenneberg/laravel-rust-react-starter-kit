use laravel::http::{Next, Request, Response, StatusCode, middleware};

/// Where `npm run build` writes the files whose names carry a hash of their content.
const BUILT_ASSETS: &str = "/build/assets/";

/// A built file never changes under its name: a new build gives a changed file a new name. So the browser keeps it a
/// year without asking again, and a release reloads only the files that changed. Everything else in `public/`, such
/// as the build's `manifest.json`, keeps a name across builds and is left to revalidate.
///
/// A `304` carries the header as well, as RFC 9110 asks: a browser that still revalidates a file from before learns
/// with that answer that it may stop asking.
#[middleware]
pub async fn cache_built_assets(request: Request, next: Next) -> Response {
    let is_built_asset = request.path().starts_with(BUILT_ASSETS);
    let response = next.run(request).await;

    if is_built_asset && (response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED) {
        response.with_header("cache-control", "public, max-age=31536000, immutable")
    } else {
        response
    }
}
