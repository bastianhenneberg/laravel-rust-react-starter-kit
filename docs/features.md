# What's in the kit


Each feature names what delivers it: the app itself, the framework, or a package from crates.io.

## Foundation

| Feature | What it means for you | Delivered by |
|---|---|---|
| Laravel for Rust, Inertia, React, TypeScript, Tailwind, shadcn | One application: Rust on the server, React for the pages, no API layer of your own in between | [`laravel-rust`](https://crates.io/crates/laravel-rust) 0.7, starting from the blank application [laravel/rust](https://github.com/laravel/rust); the shadcn components live in the app |
| Typed routes and page props | Every route is a TypeScript function in the frontend, every page knows the type of its data. A typo fails the build, not a user's request; CI checks that both sides match. | [`laravel-rust-wayfinder`](https://crates.io/crates/laravel-rust-wayfinder) |
| English and German throughout | Language from the profile, a link or the browser; pages, mails, errors and validation in both; a test fails when a text exists in only one language | [`laravel-rust-localization`](https://crates.io/crates/laravel-rust-localization) |
| One layout | The same frame, header and sections everywhere (explanation left, fields right), tables at full width, works on phones | app |
| Themes, light and dark | Three shadcn themes for the installation, light/dark/system for each person | app |
| Feedback for every change | Every action that changes something answers with a toast in the person's language | app |

## Signing in and account security

| Feature | What it means for you | Delivered by |
|---|---|---|
| Sign in, sign out, register | Registration with email confirmation, switched on or off | [`laravel-rust-authentication`](https://crates.io/crates/laravel-rust-authentication) |
| Forgotten password, first password by link | Reset by mail; new accounts get a link to choose their first password (page, MCP or console) | `laravel-rust-authentication` |
| Second factor | Authenticator app (TOTP) with recovery codes; required for everyone or for those who manage others | `laravel-rust-authentication` |
| Passkeys | Sign in without a password, or as the second factor | `laravel-rust-authentication` |
| Magic link | Sign in with a link from the mail (off, with second factor, or for everyone) | `laravel-rust-authentication` |
| Google, GitHub, Microsoft | Sign in with a linked account at a provider, each off until a super admin switches it on; an equal address opens nothing, and the last way to sign in stays ([README](../README.md#signing-in-with-google-github-or-microsoft)) | `laravel-rust-authentication` |
| Sudo mode | Sensitive changes ask for a fresh confirmation, valid 15 minutes | `laravel-rust-authentication` |
| Devices and security log | See and sign out signed-in devices, and end the agents' access along with them; log of one's own sign-ins (90 days); mail on a new device | `laravel-rust-authentication` |
| Protection against guessing | Limits per address, IP and device, without locking out known devices; check against leaked passwords | `laravel-rust-authentication` |
| Security headers | Strict Content Security Policy with a nonce per request, HSTS, the other browser policies, an endpoint for violation reports | [`laravel-rust-security-headers`](https://crates.io/crates/laravel-rust-security-headers) |
| Sessions | What two requests of one browser store at once is kept, so no toast gets lost; a session that was signed out stays signed out | [`laravel-rust-session`](https://crates.io/crates/laravel-rust-session) |

## Profile

| Feature | What it means for you | Delivered by |
|---|---|---|
| Profile | Name, language, appearance, picture | app |
| Changing the email address | The new address counts once confirmed by link | app |
| Deleting one's account | After a fresh confirmation and typing the address; tokens, OAuth clients, sessions and the picture go with it, the logs keep the name | app, `laravel-rust-authentication`, [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens) |
| Own MCP access | Create and revoke tokens for AI agents, limited to areas and to reading | app, [`laravel-rust-mcp-access`](https://crates.io/crates/laravel-rust-mcp-access), `laravel-rust-api-tokens` |
| Connected agents | See and disconnect agents that connected through OAuth | [`laravel-rust-oauth`](https://crates.io/crates/laravel-rust-oauth) |

## Administration

| Feature | What it means for you | Delivered by |
|---|---|---|
| Users | Create, edit, deactivate (ends sign-ins, open links, tokens and agents for good), delete; remove a picture, send a password link, reset the second factor | app, `laravel-rust-authentication` |
| Roles and permissions | Roles are yours to create, permissions are fixed in code; the role pages and routes refuse to grant more than the granting person has; the Administrator system role comes with the migrations | [`laravel-rust-permissions`](https://crates.io/crates/laravel-rust-permissions) |
| Service accounts | Accounts for machines and agents, with their own permissions, tokens and OAuth clients (secret can be rotated) | app, `laravel-rust-oauth`, `laravel-rust-api-tokens` |
| MCP overview | See and revoke every token; log of every MCP action that changed something | `laravel-rust-mcp-access` |
| Audit log | Who changed what and when, with old and new value, also through MCP; fields named like secrets are stored as `[removed]` | [`laravel-rust-audit`](https://crates.io/crates/laravel-rust-audit) |
| Security log of all accounts | Sign-ins and security events of every account | `laravel-rust-authentication` |

## Super admin

| Feature | What it means for you | Delivered by |
|---|---|---|
| Super admin flag | One level above the roles, for the installation itself | app |
| Modules on and off | Every module has its switch | app |
| Sign-in settings | Registration, confirmation, second factor, magic link, passkeys, mail on a new device | `laravel-rust-authentication` |
| MCP settings | MCP on or off, each area on, read-only or off | `laravel-rust-mcp-access` |
| Mail | Mail status and a test mail | app |
| Theme | The installation's theme | app |
| Monitor | Error groups, slow pages and queries, failed jobs; mail on a new error; optional | [`laravel-rust-monitor`](https://crates.io/crates/laravel-rust-monitor) |
| Developer tools | Toolbar with a request debugger, in development builds only | [`laravel-rust-devtools`](https://crates.io/crates/laravel-rust-devtools) |

## AI agents (MCP)

| Feature | What it means for you | Delivered by |
|---|---|---|
| Actions over MCP | Selected actions are MCP tools, under the permissions of the person the token belongs to and with the same checks as in the browser; making someone a super admin needs the browser or the console | app, `laravel-rust-mcp-access` |
| Tokens | Personal tokens with an expiry, areas and read-only | `laravel-rust-api-tokens`, `laravel-rust-mcp-access` |
| OAuth 2.1 | An agent such as Claude Code connects through the browser, after the person agrees, without copying a token | `laravel-rust-oauth` |
| The packages' tools | Audit log and monitor bring MCP tools of their own | `laravel-rust-audit`, `laravel-rust-monitor` |
| Log | Every MCP action that changes something is logged with its token and holder in the MCP log; the audit log names the token for the changes it records | `laravel-rust-mcp-access`, `laravel-rust-audit` |

## Operations and console

| Feature | What it means for you | Delivered by |
|---|---|---|
| Setup | `scripts/setup.sh` turns a clone into a running app with its first super admin | app |
| First account | `users:create` creates the first super admin and shows the link to their first password | app |
| The packages' commands | Sign-in, tokens, roles, OAuth clients, audit, monitor and MCP have commands that work without the interface | all packages |
| Behind a proxy | `TRUSTED_PROXIES` names whom the app believes about the visitor's IP; `TRUST_FORWARDED_HOST=false` ignores the host they name | app |
| Health check | `/up` | framework |
| Database | PostgreSQL; queries per page measured and capped in tests | app |

## Checks

| Feature | What it means for you | Delivered by |
|---|---|---|
| Tests | Feature tests for the endpoints, Vitest for the pages | app |
| Strict checks | clippy pedantic, no `unwrap` outside tests, `cargo deny`, `npm audit`, unused code found by knip and cargo-shear | app |
| CI | GitHub Actions: Rust (pinned and latest stable, and without the build features), frontend, cleanliness, dependencies, setup from a fresh clone; also checks that the TypeScript routes are current | app |
| The packages' pages current | A test fails when the packages' pages don't match the package version | app |
