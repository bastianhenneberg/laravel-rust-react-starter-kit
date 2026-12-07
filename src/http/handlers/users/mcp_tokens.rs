use laravel::prelude::*;
use laravel_rust_api_tokens::ApiToken;

use crate::http::toast::Toast;
use crate::models::{User, UserPolicy};

pub async fn destroy(Authenticated(me): Authenticated<User>, user: User, token: ApiToken) -> laravel::Result<Redirect> {
    me.authorize(UserPolicy::update, &user).await?;
    laravel::abort_unless(token.is_held_by(&user), 404)?;

    token.revoke().await?;

    Toast::success("app.mcp_tokens.revoked").flash()?;

    Ok(Redirect::back())
}
