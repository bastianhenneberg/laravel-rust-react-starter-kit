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

/// Where MCP's endpoint publishes the authorization server that signs its clients in (RFC 9728).
#[cfg(feature = "mcp")]
const RESOURCE_METADATA: &str = "/.well-known/oauth-protected-resource/mcp";

/// The MCP endpoint at a tenant's host, where agents sign in with a personal token only. It names no authorization
/// server there, which would be the operator's sign-in: no metadata, and a request without a working token is told
/// only that, as RFC 6750 has it, without `resource_metadata` or `scope`.
#[cfg(feature = "mcp")]
#[middleware]
pub async fn mcp_without_oauth_at_tenants(request: Request, next: Next) -> laravel::Result<Response> {
    if is_central().await? {
        return Ok(next.run(request).await);
    }
    laravel::abort_if(request.path() == RESOURCE_METADATA, 404)?;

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
