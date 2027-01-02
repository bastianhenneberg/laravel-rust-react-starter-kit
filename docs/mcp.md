# Connecting over MCP

Programs such as Claude Code work with the app over MCP: the tools act with the permissions of the person the token
belongs to, and never beyond them. Not every action is a tool; making someone a super admin needs the browser or the
console.

1. A super admin keeps MCP switched on under Super admin → MCP (on by default) and gives the person the "Use MCP"
   permission. If the installation requires a second factor, they must have set it up. Switching MCP on, or an area on
   or to read-only from off, asks the super admin to confirm with their password first (`confirm_opening` in
   `src/actions/mcp.rs`); switching off never does.
2. Connect the agent:
   - **OAuth:** `claude mcp add --transport http my-app https://<host>/mcp`. On first use the agent opens the
     browser, the person signs in and agrees; under Profile → Connected agents they disconnect it again.
   - **Token:** in the profile under MCP access, the person creates a token (name, expiry of 30, 90 or 365 days,
     areas, read-only if wanted), confirmed with their password. It is shown once, with the finished command, which
     names the server after `APP_NAME`:

     ```sh
     claude mcp add --transport http my-app https://<host>/mcp --header "Authorization: Bearer <token>"
     ```

     Other clients need the same two things: the address `/mcp` and the header `Authorization: Bearer <token>`.

   `<host>` is the host in `APP_URL`: the endpoint answers only there and on `localhost`, `127.0.0.1` and `::1`, and
   refuses every other name with `403`, so a page elsewhere can't point its own name at the server. If clients reach
   it under another name as well, add that name with `McpAccessServiceProvider::trust_hosts` in `src/mcp/mod.rs`.
3. A token never does more than its holder, and only in the chosen areas. Whoever loses the permission, their tokens
   stop working at once. Whoever is deactivated, their tokens and connected agents end for good: activated again, they
   make new ones. Each person has at most 20 valid tokens.
4. What a token changes is listed under Administration → MCP log; entries older than 365 days are deleted daily.
   Under Administration → MCP access an administrator also revokes other people's tokens.

An app can also let in the agents of a server it trusts, which bring no token, through an entrance of its own
(`McpEntrance` in `laravel-rust-mcp-access`); the kit opens none. Nobody ticked an area for such an agent, so it reaches
only those a new token has from the start, and never acts as a super admin. To open another area to agents, let it
through in `Actor::may_reach` (`src/mcp/actor.rs`), and for the audit log also say yes in
`AuditHolder::agent_may_read_audit`.

Programs that only work over MCP get a **service account** (Administration → Service accounts) instead of a user:
no password and no sign-in, with roles, tokens and OAuth clients of their own.

## A new password ends every agent

A changed or reset password must end the tokens and agents the old one let in, and so must a second factor reset by
whoever looks after accounts, an account at a provider such as Google unlinked, since a stranger may have taken it over
there and let an agent in here, sessions ended from the console, and signing out everywhere else with "Also end agent
access" ticked. The app notes each of them in `users.credentials_changed_at`, with four listeners in `src/listeners.rs`
that run in every build, with or without MCP. `User::tokens_valid_since` returns it, and `laravel-rust-api-tokens`
refuses every token issued before it on every request, while `laravel-rust-oauth` gives a grant from before it no new
token (`invalid_grant`, and the log says the sign-in changed). That is the security stamp of ASP.NET Identity, and RFC
9700 §4.14.2 allows it in OAuth: the check is made when a token is read, so it holds however the token survived the
change, such as through a build without MCP or OAuth, whose listeners couldn't revoke what they didn't know. The profile
and an account's page show such a token as ended. A token made right after the change, in the same moment, still works.
One asked for before the change and made while it is saved doesn't: both hold the account's row first
(`hold_token_holder` in `src/mcp/mod.rs`), and whichever waited sees what the other did. A service account has no
password, second factor or session of its own, so nothing of it changes: its tokens end by revoking them, its clients by
a new secret, and switching it off stops all of it.

The listener `revoke_mcp_tokens_after_a_new_password` still revokes the tokens at once on a new password, which ends
the agents' grants with them, so the profile lists none; the check above would refuse them anyway.

Deactivating an account, in the browser or over MCP, ends the same in the transaction that saves it (`end_access` in
`src/actions/users.rs`): it sets the mark, revokes the tokens and with them the agents' grants, and ends the sessions,
remembered browsers and open links. Otherwise all of them would work again once the account is activated. Activating it
ends them once more, for an account that was deactivated in the database or by a version that didn't end them. A service
account is different: deactivating it only suspends its tokens and clients.

Signing out everywhere else, under Profile → Security, ends the agents' access too unless its box is unticked;
`offer_ending_agent_access()` in `src/app.rs` offers it, and the package tells of it with `SessionsEnded`. Without the
tick, and when a single device is signed out or a passkey removed, only browser sessions end: tokens and agents stay,
and their owner ends them in the profile. For an app that wants a removed passkey to end them too, a listener of
`PasskeyRemoved` that does the same as those four is enough.

`PasswordChanged` comes for exactly a new password, from the profile or a link, and not when signing in hashes the
same password anew.
