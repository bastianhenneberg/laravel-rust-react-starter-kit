# Laravel for Rust React starter kit

A full-stack application on [Laravel for Rust](https://github.com/laravel/rust-framework): Rust on the server, React
with Inertia, TypeScript, Tailwind and shadcn in the browser. Accounts with a second factor and passkeys, roles,
an audit log, monitoring and an MCP server for AI agents are already wired up.

This is a community starter kit. It is not made, maintained or endorsed by Laravel.

[![CI](https://github.com/bastianhenneberg/laravel-rust-react-starter-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/bastianhenneberg/laravel-rust-react-starter-kit/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

![The users of an installation, with their roles and status](https://raw.githubusercontent.com/bastianhenneberg/laravel-rust-react-starter-kit/main/docs/images/users.png)

![An account's security page: a second factor, passkeys and the browsers it is signed in on](https://raw.githubusercontent.com/bastianhenneberg/laravel-rust-react-starter-kit/main/docs/images/security-page.png)

## What it brings

It starts where [laravel/rust](https://github.com/laravel/rust), the blank application of Laravel for Rust, stops: a
welcome page with Inertia and React. It adds:

- **Sign-in**: a second factor with an authenticator app, passkeys, links by mail, Google, GitHub and Microsoft (off
  until you switch them on), sudo for sensitive changes, a list of devices and a security log.
- **Roles and permissions**, with the permissions in code; the role pages refuse to grant more than the granting person
  holds.
- **Administration**: users, service accounts, an audit log of the watched models' changes and of the actions it
  records, and the security log of all accounts.
- **Monitoring**: grouped errors, slow pages and queries, failed jobs, and a mail on a new error.
- **MCP for AI agents**: selected actions are MCP tools, under the permissions of the person the token belongs to;
  making someone a super admin needs the browser or the console. Agents connect with a token or through OAuth 2.1.
- **Tenants**, as an optional build: a database and a role per tenant, at a subdomain or a domain of its own.
- **Deploy**: scripts that set up an Ubuntu server with PostgreSQL, Caddy and backups, and roll releases out and back.
- **English and German** throughout, light and dark, three themes.

[docs/features.md](docs/features.md) lists every feature with the package that brings it.

## Requirements

- [Rust](https://rustup.rs), stable: CI builds with 1.101.0 (`.github/rust-version`) and tries the newest stable;
  `Cargo.toml` names 1.99 as `rust-version`, which no CI job tests
- [Node.js](https://nodejs.org) 22.18+, 24.11+ or 26+, with npm
- [PostgreSQL](https://www.postgresql.org) 18; `.env` connects as `postgres` to `127.0.0.1` without a password, see
  [The database](docs/development.md#the-database)
- A C toolchain, which Rust links with: `build-essential` on Debian and Ubuntu, the Xcode Command Line Tools on macOS
- git


## Quick start

Create your repository with **Use this template** on GitHub, so it starts with one commit of your own rather than the
kit's history, then:

```sh
git clone <your-repository-url> my-app && cd my-app
scripts/setup.sh
npm run dev
```

`scripts/setup.sh` creates `.env` from `.env.example`, installs the frontend dependencies, compiles the app, generates
the application key, creates and migrates the database, builds the assets and asks for the first super admin. It ends
with the link where that person chooses their password; open it once `npm run dev` runs at `http://localhost:8000`.
Port 8000 is taken? `SERVER_PORT` (and `SERVER_HOST`) in `.env` move the server; change `APP_URL` with them, since
links in mails and the MCP endpoint's host check use it.
Running the script again changes nothing that is in place. `scripts/setup.sh --no-interaction` asks nothing and takes
the first super admin from `SETUP_ADMIN_EMAIL` and `SETUP_ADMIN_NAME`.

Super admins come only from `users:create`, never with a password set in advance. `laravel db:seed` adds sample data
for your own machine, an ordinary account `test@example.com` without any role, and refuses outside `local` and
`testing`, `--force` included.

The Laravel CLI's `laravel new --rust` creates the framework's plain skeleton; it can't start from this repository
(`--using` is for PHP applications only), so start from the template as above.

## Signing in with Google, GitHub or Microsoft

Built in, and off until you switch it on:

1. Register the app at the provider, with the callback address below, and put the client ID and secret into `.env`
   (`.env.example` has the lines). Restart the app.

   | Provider | Where to register it | Callback address |
   |---|---|---|
   | Google | [Google Cloud console](https://console.cloud.google.com/apis/credentials), an OAuth client ID of type "Web application" | `{APP_URL}/auth/google/callback` |
   | GitHub | Settings → Developer settings → OAuth Apps | `{APP_URL}/auth/github/callback` |
   | Microsoft | Microsoft Entra admin center → App registrations, as a "Web" redirect URI | `{APP_URL}/auth/microsoft/callback` |

   At Microsoft, add the optional claims `auth_time` and `xms_edov` to the ID token (Token configuration):
   the first lets the app check that someone really signed in again, the second says that an address is confirmed.
2. Under Super admin → Sign-in, choose for the provider whether an account's own second factor is still asked for, or
   the provider is trusted instead. Switching one on asks for your password, goes into the logs and mails the super
   admins.

People then link their account under Profile → Security; nobody is let in, or linked, by an equal email address. Only
while registration is open does someone new get an account this way, after a page that asks. Such an account has no
password: creating an MCP token and saving roles still ask for one, which its owner sets under Security. Keep
`SESSION_SAME_SITE` at `lax`, the default. In a build with tenants every tenant signs in at its own host, so register
the callback address of each host, too.

## How it is checked

- **Tests**: 652 Rust tests with the default features, 376 with none, 674 in the build with tenants, and 402 frontend
  tests, all passing in a run of every CI job on 29 December 2026. `tests/query_budgets.rs` holds pages to their
  number of database queries.
- **CI** on every push to `main` and on pull requests: the tests with every feature and with none, the build with
  tenants, each feature linted on its own, the frontend, unused code, `cargo deny` and `npm audit`, and a setup from a
  fresh clone. `scripts/like-ci.sh` runs the same jobs locally in Docker.
- **The packages** the kit is built from run their own tests and CI.
- **Deploy**: `deploy/simulation/prove.sh`, a local script outside CI, sets up a throwaway copy of the production setup
  in Docker and checks the recipe in [deploy/](deploy/README.md) end to end: HTTPS, restarts, migrations, a failed
  deploy, backup and restore, going back a release, and an app with tenants.

## How it was built

This kit was built with the help of AI agents (Claude), which wrote much of its code, tests and documentation under the
author's direction. Every change is tested and reviewed, mostly by separate agents, before it reaches `main`;
[How it is checked](#how-it-is-checked) says what runs.

## Documentation

- [docs/features.md](docs/features.md): every feature and what delivers it.
- [docs/development.md](docs/development.md): making the kit your own, the database, mail in development, leaving
  features out, the build with tenants, themes.
- [docs/example-module.md](docs/example-module.md): the Notes module, and how to write a module of your own.
- [docs/mcp.md](docs/mcp.md): connecting agents over MCP.

## Packages

The kit is built from these community packages, all by the same author, each usable on its own:

| Package | Version | In one sentence |
|---|---|---|
| [`laravel-rust-authentication`](https://crates.io/crates/laravel-rust-authentication) | 0.23 | Sign-in with second factor, passkeys, magic links and Google, GitHub or Microsoft, devices and security log |
| [`laravel-rust-permissions`](https://crates.io/crates/laravel-rust-permissions) | 0.14 | Roles and permissions, with permissions in code |
| [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens) | 0.11 | Bearer tokens with abilities and an expiry |
| [`laravel-rust-mcp-access`](https://crates.io/crates/laravel-rust-mcp-access) | 0.16 | An MCP server that acts with its holder's permissions |
| [`laravel-rust-oauth`](https://crates.io/crates/laravel-rust-oauth) | 0.14 | OAuth 2.1 for agents and service accounts |
| [`laravel-rust-audit`](https://crates.io/crates/laravel-rust-audit) | 0.16 | Audit log of the watched models' changes and of recorded actions |
| [`laravel-rust-monitor`](https://crates.io/crates/laravel-rust-monitor) | 0.16 | Monitoring in production: errors, slow pages and queries, failed jobs |
| [`laravel-rust-multi-tenant`](https://crates.io/crates/laravel-rust-multi-tenant) | 0.9 | Tenants, in the optional build with tenants |
| [`laravel-rust-localization`](https://crates.io/crates/laravel-rust-localization) | 0.11 | Languages, from the profile, a link or the browser |
| [`laravel-rust-wayfinder`](https://crates.io/crates/laravel-rust-wayfinder) | 0.6 | Typed routes and page props for TypeScript |
| [`laravel-rust-security-headers`](https://crates.io/crates/laravel-rust-security-headers) | 0.6 | CSP with nonces, HSTS and the other security headers |
| [`laravel-rust-session`](https://crates.io/crates/laravel-rust-session) | 0.2 | Sessions in the database that overlapping requests don't overwrite |
| [`laravel-rust-devtools`](https://crates.io/crates/laravel-rust-devtools) | 0.10 | Developer toolbar with a request debugger |
| [`laravel-rust-support`](https://crates.io/crates/laravel-rust-support) | 0.3 | What the packages share, such as random secrets, menu items and the type of a text |

## Operations

[`docs/operations.md`](docs/operations.md) covers the settings that matter in production: encrypted sessions, the
proxy in front of the app, sign-in limits, caching and security headers. [`deploy/`](deploy/README.md) sets up a
fresh Ubuntu server for one or more apps (PostgreSQL, Caddy, backups) and rolls releases out and back, from your
machine or from a CI job of your own.


## Status

Early and moving with Laravel for Rust (0.x). The kit and its packages can still change; every package lists its
breaks in its CHANGELOG with the steps to upgrade. Security fixes go to the latest version: report a vulnerability
privately as described in [SECURITY.md](SECURITY.md).

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Laravel for Rust is
open-sourced software licensed under the [MIT license](https://opensource.org/licenses/MIT).
