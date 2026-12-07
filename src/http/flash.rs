//! What a request hands the page it renders or redirects to, once, besides its [toast](super::toast). The page
//! reads each under its key, as `flashDataType` in `resources/js/types/index.ts` lists them.

use laravel::inertia;

use crate::http::handlers::profile::mcp_tokens::Shown;
use crate::http::handlers::service_accounts::oauth_clients::ShownSecret;

pub enum Flash {
    /// What the mail server answered when the test mail failed.
    MailError(String),
    /// A new MCP token, shown once with the command that connects a client.
    McpToken(Shown),
    /// A service account's client and its new secret, shown once with where it gets tokens.
    ClientSecret(ShownSecret),
}

impl Flash {
    pub fn flash(self) -> laravel::Result<()> {
        match self {
            Self::MailError(error) => inertia::flash("mail_error", error),
            Self::McpToken(token) => inertia::flash("mcp_token", token),
            Self::ClientSecret(secret) => inertia::flash("client_secret", secret),
        }
    }
}
