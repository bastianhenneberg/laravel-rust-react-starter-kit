use laravel::db;
use laravel::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_mcp_access::{McpArea, McpHolder};
use laravel_rust_support::text;
use serde_json::json;

use crate::actions::current_password;
use crate::actions::service_accounts::{self, Change};
use crate::http::handlers::profile::mcp_tokens::{NewMcpToken, show_once};
use crate::http::toast::Toast;
use crate::models::{ServiceAccount, ServiceAccountPolicy, User};

// The account has no password, so the administrator confirms with theirs, as for a token of their own. Only one who
// may use MCP themselves makes one: nobody gives more than they have. The areas stay within
// what the account may do, and `super_admin` within what it may be. The right and the account come before the input,
// whose errors would otherwise tell a hidden account from a missing one: the account is held first, and decided on.
pub async fn store(
    Authenticated(me): Authenticated<User>,
    account: ServiceAccount,
    request: Request,
) -> laravel::Result<Redirect> {
    me.authorize(ServiceAccountPolicy::view, &account).await?;
    laravel::abort_unless(me.may_use_mcp().await?, 403)?;

    let issued = Box::pin(db::transaction(async |_| {
        let account = service_accounts::hold(&me, &account).await?;
        let input: NewMcpToken = request.validate().await?;
        current_password::confirm(
            &me,
            input.current_password.as_ref(),
            &request,
            text!("Confirm with your password."),
        )
        .await?;
        let token = input.token()?;
        let areas: Vec<_> = token.areas.iter().map(|area| area.name()).collect();
        let summary = json!({ "name": token.name, "areas": areas, "access": token.access });
        let issued = laravel_rust_mcp_access::issue(&account, token).await?;
        service_accounts::record(&me, &account, Change::TokenCreated, summary).await?;

        Ok(issued)
    }))
    .await?;
    show_once(issued)?;

    Ok(Redirect::back())
}

// Someone else's token answers 404 before the account is decided on: an account one may only look at would otherwise
// answer 403 for a token that exists and 404 for one that doesn't. Under the hold it is read again, as it stands.
pub async fn destroy(
    Authenticated(me): Authenticated<User>,
    account: ServiceAccount,
    token: ApiToken,
) -> laravel::Result<Redirect> {
    me.authorize(ServiceAccountPolicy::view, &account).await?;
    laravel::abort_unless(token.is_held_by(&account), 404)?;

    Box::pin(db::transaction(async |_| {
        let account = service_accounts::hold(&me, &account).await?;
        let token = service_accounts::token_of(&account, token.id).await?;
        let summary = json!({ "name": token.name });
        token.revoke().await?;
        service_accounts::record(&me, &account, Change::TokenDeleted, summary).await
    }))
    .await?;

    Toast::success(text!("Token revoked.")).flash()?;

    Ok(Redirect::back())
}
