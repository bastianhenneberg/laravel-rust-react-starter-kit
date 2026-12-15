#[cfg(feature = "mcp")]
use laravel::http::header::{HeaderValue, WWW_AUTHENTICATE};
use laravel::http::{Next, Request, Response, middleware};

use crate::installation::is_central;

/// Answers `404` at a tenant's host, as a path that doesn't exist, for what belongs to the whole installation.
#[middleware]
pub async fn central_only(request: Request, next: Next) -> laravel::Result<Response> {
    laravel::abort_unless(is_central().await?, 404)?;

    Ok(next.run(request).await)
}

/// OAuth at the application's own hosts only: at a tenant's host, everything under `/oauth/` and the
/// `/.well-known/oauth-…` metadata answer `404` before routing and before the sign-in, as paths that don't exist.
///
/// It goes by the path's beginning rather than by the routes, so that no spelling the router also takes, such as a
/// slash at the end, doubled slashes or an encoded one, gets past it.
#[cfg(feature = "mcp")]
#[middleware]
pub async fn oauth_only_central(request: Request, next: Next) -> laravel::Result<Response> {
    laravel::abort_if(is_oauth(request.path()) && !is_central().await?, 404)?;

    Ok(next.run(request).await)
}

/// Whether `path` is OAuth's: `/oauth` and below, or the `/.well-known/oauth-…` metadata, however its slashes and
/// letters are written.
#[cfg(feature = "mcp")]
fn is_oauth(path: &str) -> bool {
    let lowered = path.to_ascii_lowercase().replace("%2f", "/");
    let segments: Vec<&str> = lowered.split('/').filter(|segment| !segment.is_empty()).collect();

    match segments.as_slice() {
        ["oauth", ..] => true,
        [".well-known", name, ..] => name.starts_with("oauth-"),
        _ => false,
    }
}

/// The MCP endpoint at a tenant's host, where agents sign in with a personal token only. It names no authorization
/// server there, which would be the operator's sign-in: a request without a working token is told only that, as
/// RFC 6750 has it, without `resource_metadata` or `scope`.
#[cfg(feature = "mcp")]
#[middleware]
pub async fn mcp_without_oauth_at_tenants(request: Request, next: Next) -> laravel::Result<Response> {
    if is_central().await? {
        return Ok(next.run(request).await);
    }

    let mut response = next.run(request).await;
    // Only a missing or failing token gets a challenge here: asking for more scope needs a token bound to the
    // operator's endpoint, which only its authorization server gives.
    let challenge = response
        .headers()
        .get(WWW_AUTHENTICATE)
        .and_then(|challenge| challenge.to_str().ok());
    if let Some(challenge) = challenge
        && challenge.contains("resource_metadata=")
    {
        let plain = if challenge.contains(r#"error="invalid_token""#) {
            r#"Bearer error="invalid_token""#
        } else {
            "Bearer"
        };
        response
            .headers_mut()
            .insert(WWW_AUTHENTICATE, HeaderValue::from_static(plain));
    }

    Ok(response)
}

#[cfg(all(test, feature = "mcp"))]
mod tests {
    use super::is_oauth;

    #[test]
    fn oauth_is_known_however_its_path_is_written() {
        for path in [
            "/oauth/authorize",
            "/oauth",
            "/oauth/",
            "//oauth//connections/",
            "/OAuth/Token",
            "/oauth%2Ftoken",
            "/.well-known/oauth-protected-resource/mcp",
            "/.well-known/oauth-protected-resource/mcp/",
            "/.well-known/oauth-protected-resource/mcp//",
            "//.well-known//oauth-authorization-server",
            "/.WELL-KNOWN/OAUTH-AUTHORIZATION-SERVER",
            "/.well-known%2Foauth-authorization-server",
        ] {
            assert!(is_oauth(path), "{path}");
        }
        for path in [
            "/",
            "/mcp",
            "/oauthless",
            "/profile/oauth",
            "/.well-known/security.txt",
            "/administration/users",
        ] {
            assert!(!is_oauth(path), "{path}");
        }
    }
}
