use laravel::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_support::text;

use crate::http::toast::Toast;
use crate::models::{User, UserPolicy};

// Someone else's token answers 404 before the account is decided on: an account one may only look at would otherwise
// answer 403 for a token that exists and 404 for one that doesn't.
pub async fn destroy(Authenticated(me): Authenticated<User>, user: User, token: ApiToken) -> laravel::Result<Redirect> {
    laravel::abort_unless(token.is_held_by(&user), 404)?;
    me.authorize(UserPolicy::update, &user).await?;

    token.revoke().await?;

    Toast::success(text!("Token revoked.")).flash()?;

    Ok(Redirect::back())
}
