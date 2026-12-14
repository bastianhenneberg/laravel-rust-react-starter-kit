//! The door a change comes through, and who stands at it.

use std::ops::Deref;

use laravel::auth::Authenticated;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::header::AUTHORIZATION;
use laravel::axum::http::request::Parts;
use laravel::session::Session;
use laravel::validation::invalid;
use laravel_rust_authentication::{ManageProof, Sudo};
use laravel_rust_localization::trans;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::McpRequest;

#[cfg(feature = "mcp")]
use crate::mcp::{Actor, Area};
use crate::models::User;

/// The person signed in to the browser session of this request, a handler's argument as [`Authenticated`] is.
///
/// Only a request with a started session and without a bearer token makes one, so neither an MCP request nor a route
/// that also takes tokens gets one, cookie or not. And only the request: [`Authenticated`] anyone can build from a
/// user, this not, so no code can pass a person off as being at the browser...
///
/// ```compile_fail,E0603
/// # use app::actions::through::Browser;
/// fn pass_off(user: app::models::User, session: laravel::session::Session) -> Browser {
///     Browser(user, session)
/// }
/// ```
///
/// ...and [`Through::browser`] takes nothing else:
///
/// ```compile_fail,E0308
/// # use app::actions::through::Through;
/// # use laravel::auth::Authenticated;
/// fn pass_off(session: &Authenticated<app::models::User>) -> Through<'_> {
///     Through::browser(session)
/// }
/// ```
#[derive(Debug)]
pub struct Browser(User, Session);

impl<S: Send + Sync> FromRequestParts<S> for Browser {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let bearer = parts.headers.get_all(AUTHORIZATION).iter().any(|value| {
            value
                .as_bytes()
                .get(..7)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"bearer "))
        });
        laravel::abort_if(bearer, 403)?;

        let session = Session::from_request_parts(parts, state).await?;
        let Authenticated(person) = Authenticated::from_request_parts(parts, state).await?;
        Ok(Self(person, session))
    }
}

impl Deref for Browser {
    type Target = User;

    fn deref(&self) -> &User {
        &self.0
    }
}

/// The door a change to people's access comes through.
///
/// People get access and the super admin right only in the browser, so that a stolen token can't make itself a way in:
/// a token is a machine, whoever it belongs to. The console needs nobody's password, as whoever runs it already holds
/// the server.
#[derive(Clone, Copy, Debug)]
pub struct Through<'a>(Door<'a>);

#[derive(Clone, Copy, Debug)]
enum Door<'a> {
    Browser {
        person: &'a User,
        session: &'a Session,
    },
    #[cfg(feature = "mcp")]
    Token {
        request: &'a McpRequest,
        holder: &'a Actor,
    },
    Console,
}

impl<'a> Through<'a> {
    /// The person signed in to this session.
    pub fn browser(session: &'a Browser) -> Self {
        Self(Door::Browser {
            person: &session.0,
            session: &session.1,
        })
    }

    /// The MCP call `request`, with a token of `holder`.
    #[cfg(feature = "mcp")]
    pub fn token(request: &'a McpRequest, holder: &'a Actor) -> Self {
        Self(Door::Token { request, holder })
    }

    pub fn console() -> Self {
        Self(Door::Console)
    }

    pub fn is_token(self) -> bool {
        !matches!(self.0, Door::Browser { .. } | Door::Console)
    }

    /// The person in the browser, when the change comes through it.
    pub fn person(self) -> Option<&'a User> {
        let Door::Browser { person, .. } = self.0 else {
            return None;
        };

        Some(person)
    }

    /// The proof that whoever acts may look after `target` and confirmed who they are: the person in the browser with
    /// their sudo, a person's own token if it may write among the users. A service account looks after nobody's
    /// sign-in, and the console sends no links.
    pub async fn manage_proof(self, target: &'a User) -> laravel::Result<ManageProof<'a, User>> {
        let proof = match self.0 {
            Door::Browser { person, session } => {
                let Some(sudo) = Sudo::current(session, person) else {
                    invalid!(confirmation => trans("validation.authentication_confirm_first"));
                };
                ManageProof::confirmed(&sudo, target).await?
            }
            #[cfg(feature = "mcp")]
            Door::Token { request, holder } => token_proof(request, holder, target).await?,
            Door::Console => None,
        };

        proof.ok_or_else(|| laravel::abort(403))
    }

    /// The confirmation of the person in the browser, while it lasts.
    pub fn sudo(self) -> Option<Sudo<'a, User>> {
        let Door::Browser { person, session } = self.0 else {
            return None;
        };

        Sudo::current(session, person)
    }

    /// Asks the person in the browser to have confirmed who they are (sudo, with a code for an account with a second
    /// factor) before a change of access, so that a stranger at an open screen hands out none. A token gets this far
    /// only for machines, and the console only for whoever holds the server.
    pub fn confirm_access_change(self) -> laravel::Result<()> {
        if let Door::Browser { person, session } = self.0
            && Sudo::current(session, person).is_none()
        {
            invalid!(confirmation => trans("validation.authentication_confirm_first"));
        }

        Ok(())
    }
}

/// A person's own token, if it may write among the users; a service account looks after nobody's sign-in.
#[cfg(feature = "mcp")]
async fn token_proof<'a>(
    request: &'a McpRequest,
    holder: &'a Actor,
    target: &'a User,
) -> laravel::Result<Option<ManageProof<'a, User>>> {
    match holder {
        Actor::User(person) => ManageProof::by_token(request, Area::Users, &**person, target).await,
        Actor::Service(_) => Ok(None),
    }
}
