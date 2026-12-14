//! What a request hands the page it renders or redirects to, once, besides its [toast](super::toast). The page
//! reads each under its key, as `flashDataType` in `resources/js/types/index.ts` lists them.

use laravel::inertia;

#[cfg(feature = "mcp")]
use crate::http::handlers::profile::mcp_tokens::Shown;
#[cfg(feature = "oauth")]
use crate::http::handlers::service_accounts::oauth_clients::ShownSecret;

#[derive(Debug)]
pub enum Flash {
    /// What the mail server answered when the test mail failed.
    MailError(String),
    /// A new MCP token, shown once with the command that connects a client.
    #[cfg(feature = "mcp")]
    McpToken(Shown),
    /// A service account's client and its new secret, shown once with where it gets tokens.
    #[cfg(feature = "oauth")]
    ClientSecret(ShownSecret),
}

impl Flash {
    pub fn flash(self) -> laravel::Result<()> {
        match self {
            Self::MailError(error) => inertia::flash("mail_error", error),
            #[cfg(feature = "mcp")]
            Self::McpToken(token) => inertia::flash("mcp_token", token),
            #[cfg(feature = "oauth")]
            Self::ClientSecret(secret) => inertia::flash("client_secret", secret),
        }
    }
}
