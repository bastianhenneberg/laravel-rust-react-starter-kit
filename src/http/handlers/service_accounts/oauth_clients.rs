use laravel::db;
use laravel::prelude::*;
use laravel_rust_mcp_access::McpHolder;
use laravel_rust_oauth::{Client, PlainSecret};
use laravel_rust_support::text;
use serde::Serialize;
use serde_json::json;

use crate::actions::service_accounts::{self, Change};
use crate::actions::through::{Browser, Through};
use crate::http::flash::Flash;
use crate::http::toast::Toast;
use crate::models::{ServiceAccount, ServiceAccountPolicy, User};
use crate::support::printable::Printable;

/// A client for a service account, which gets tokens with its secret and without a browser. The handler checks the
/// right to the account before it reads the input.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct NewClient {
    #[validate(required, max_length(100), Printable)]
    pub name: String,
}

/// A client's secret, shown once on the page the redirect leads to, with what a program needs to get tokens.
#[derive(Serialize)]
pub struct ShownSecret {
    name: String,
    client_id: String,
    secret: String,
    token_url: String,
}

// The secret stays out of any log.
impl std::fmt::Debug for ShownSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShownSecret")
            .field("name", &self.name)
            .field("client_id", &self.client_id)
            .field("token_url", &self.token_url)
            .finish_non_exhaustive()
    }
}

impl ShownSecret {
    pub fn of(client: &Client, secret: &PlainSecret) -> Self {
        Self {
            name: client.name.clone(),
            client_id: client.client_id.clone(),
            secret: secret.expose().to_owned(),
            token_url: laravel::url::to("/oauth/token"),
        }
    }
}

// A client's secret opens the account as a token does: only who may use MCP themselves makes one, as for a token,
// with their access confirmed. The right and the account come before the input: the account is held first, and decided
// on.
pub async fn store(session: Browser, account: ServiceAccount, request: Request) -> laravel::Result<Redirect> {
    let me: &User = &session;
    me.authorize(ServiceAccountPolicy::view, &account).await?;
    laravel::abort_unless(me.may_use_mcp().await?, 403)?;

    let new = db::transaction(async |_| {
        let account = service_accounts::hold(me, &account).await?;
        let input: NewClient = request.validate().await?;
        Through::browser(&session).confirm_access_change()?;
        let new = Client::acting_for(&account, input.name)?.await?;
        let summary = json!({ "name": new.client.name, "client_id": new.client.client_id });
        service_accounts::record(me, &account, Change::ClientCreated, summary).await?;

        Ok(new)
    })
    .await?;
    if let Some(secret) = &new.secret {
        Flash::ClientSecret(ShownSecret::of(&new.client, secret)).flash()?;
    }

    Toast::success(text!("Client created. Copy its secret now.")).flash()?;

    Ok(Redirect::back())
}

// Someone else's client answers 404 before the account is decided on: an account one may only look at would otherwise
// answer 403 for a client that exists and 404 for one that doesn't, and the address names it by its sequential id.
// Under the hold it is read again, as it stands.
pub async fn destroy(
    Authenticated(me): Authenticated<User>,
    account: ServiceAccount,
    client: Client,
) -> laravel::Result<Redirect> {
    me.authorize(ServiceAccountPolicy::view, &account).await?;
    laravel::abort_unless(client.is_acting_for(&account), 404)?;

    db::transaction(async |_| {
        let account = service_accounts::hold(&me, &account).await?;
        let client = service_accounts::client_of(&account, &client.client_id).await?;
        let summary = json!({ "name": client.name, "client_id": client.client_id });
        client.remove().await?;
        service_accounts::record(&me, &account, Change::ClientDeleted, summary).await
    })
    .await?;

    Toast::success(text!("Client deleted.")).flash()?;

    Ok(Redirect::back())
}
