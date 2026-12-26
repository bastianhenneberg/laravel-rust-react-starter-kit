use laravel::db;
use laravel::prelude::*;
use laravel_rust_mcp_access::McpHolder;
use laravel_rust_oauth::Client;
use laravel_rust_support::text;
use serde_json::json;

use super::oauth_clients::ShownSecret;
use crate::actions::service_accounts::{self, Change};
use crate::actions::through::{Browser, Through};
use crate::http::flash::Flash;
use crate::http::toast::Toast;
use crate::models::{ServiceAccount, ServiceAccountPolicy, User};

// A new secret is a new way in, asked for as a new client is; the old one and the token it held stop at once.
pub async fn update(session: Browser, account: ServiceAccount, client: Client) -> laravel::Result<Redirect> {
    let me: &User = &session;
    me.authorize(ServiceAccountPolicy::view, &account).await?;
    laravel::abort_unless(client.is_acting_for(&account), 404)?;
    laravel::abort_unless(me.may_use_mcp().await?, 403)?;
    Through::browser(&session).confirm_access_change()?;

    let (client, secret) = db::transaction(async |_| {
        let account = service_accounts::hold(me, &account).await?;
        let mut client = service_accounts::client_of(&account, &client.client_id).await?;
        let secret = client.rotate_secret().await?;
        let summary = json!({ "name": client.name, "client_id": client.client_id });
        service_accounts::record(me, &account, Change::ClientSecretRotated, summary).await?;

        Ok((client, secret))
    })
    .await?;
    Flash::ClientSecret(ShownSecret::of(&client, &secret)).flash()?;

    Toast::success(text!("New secret created. Copy it now.")).flash()?;

    Ok(Redirect::back())
}
