# Laravel for Rust React starter kit

A full-stack application on [Laravel for Rust](https://laravel.com/rust/docs): the server in Rust, the pages in
React with Inertia, TypeScript, Tailwind and shadcn. It brings accounts, roles, administration and an MCP server for
AI agents.

**Early release.** This starter kit and its packages are young and may still change before 1.0. Report
vulnerabilities privately as described in [SECURITY.md](SECURITY.md).

## What's in it

Each feature names what delivers it: the app itself, the framework, or a package from crates.io.

### Foundation

| Feature | What it means for you | Delivered by |
|---|---|---|
| Laravel for Rust, Inertia, React, TypeScript, Tailwind, shadcn | One application: Rust on the server, React for the pages, no API layer of your own in between | [`laravel-rust`](https://crates.io/crates/laravel-rust) 0.4 |
| Typed routes and page props | Every route is a TypeScript function in the frontend, every page knows the type of its data. A typo fails the build, not a user's request; CI checks that both sides match. | [`laravel-rust-wayfinder`](https://crates.io/crates/laravel-rust-wayfinder) |
| English and German throughout | Language from the profile, a link or the browser; pages, mails, errors and validation in both; a test fails when a text exists in only one language | [`laravel-rust-localization`](https://crates.io/crates/laravel-rust-localization) |
| One layout | The same frame, header and sections everywhere (explanation left, fields right), tables at full width, works on phones | app |
| Themes, light and dark | Three shadcn themes for the installation, light/dark/system for each person | app |
| Feedback for every change | Every action that changes something answers with a toast in the person's language | app |

### Signing in and account security

| Feature | What it means for you | Delivered by |
|---|---|---|
| Sign in, sign out, register | Registration with email confirmation, switched on or off | [`laravel-rust-authentication`](https://crates.io/crates/laravel-rust-authentication) |
| Forgotten password, first password by link | Reset by mail; new accounts get a link to choose their first password (page, MCP or console) | `laravel-rust-authentication` |
| Second factor | Authenticator app (TOTP) with recovery codes; required for everyone or for those who manage others | `laravel-rust-authentication` |
| Passkeys | Sign in without a password, or as the second factor | `laravel-rust-authentication` |
| Magic link | Sign in with a link from the mail (off, with second factor, or for everyone) | `laravel-rust-authentication` |
| Sudo mode | Sensitive changes ask for a fresh confirmation, valid 15 minutes | `laravel-rust-authentication` |
| Devices and security log | See and sign out signed-in devices; log of one's own sign-ins (90 days); mail on a new device | `laravel-rust-authentication` |
| Protection against guessing | Limits per address, IP and device, without locking out known devices; check against leaked passwords | `laravel-rust-authentication` |
| Security headers | Strict Content Security Policy with a nonce per request, HSTS, the other browser policies, an endpoint for violation reports | [`laravel-rust-security-headers`](https://crates.io/crates/laravel-rust-security-headers) |

### Profile

| Feature | What it means for you | Delivered by |
|---|---|---|
| Profile | Name, language, appearance, picture | app |
| Changing the email address | The new address counts once confirmed by link | app |
| Deleting one's account | After a fresh confirmation and typing the address; tokens, OAuth clients, sessions and the picture go with it, the logs keep the name | app, `laravel-rust-authentication`, [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens) |
| Own MCP access | Create and revoke tokens for AI agents, limited to areas and to reading | app, [`laravel-rust-mcp-access`](https://crates.io/crates/laravel-rust-mcp-access), `laravel-rust-api-tokens` |
| Connected agents | See and disconnect agents that connected through OAuth | [`laravel-rust-oauth`](https://crates.io/crates/laravel-rust-oauth) |

### Administration

| Feature | What it means for you | Delivered by |
|---|---|---|
| Users | Create, edit, deactivate, delete; remove a picture, send a password link, reset the second factor | app, `laravel-rust-authentication` |
| Roles and permissions | Roles are yours to create, permissions are fixed in code; nobody grants more than they have; the Administrator system role comes with the migrations | [`laravel-rust-permissions`](https://crates.io/crates/laravel-rust-permissions) |
| Service accounts | Accounts for machines and agents, with their own permissions, tokens and OAuth clients (secret can be rotated) | app, `laravel-rust-oauth`, `laravel-rust-api-tokens` |
| MCP overview | See and revoke every token; log of every MCP action that changed something | `laravel-rust-mcp-access` |
| Audit log | Who changed what and when, with old and new value, also through MCP; secrets are never stored | [`laravel-rust-audit`](https://crates.io/crates/laravel-rust-audit) |
| Security log of all accounts | Sign-ins and security events of every account | `laravel-rust-authentication` |

### Super admin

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

### AI agents (MCP)

| Feature | What it means for you | Delivered by |
|---|---|---|
| Everything through MCP as well | Every action of the interface is also an MCP tool, with the same permissions and the same checks as in the browser | app, `laravel-rust-mcp-access` |
| Tokens | Personal tokens with an expiry, areas and read-only | `laravel-rust-api-tokens`, `laravel-rust-mcp-access` |
| OAuth 2.1 | An agent such as Claude Code connects with one click and consent, without copying a token | `laravel-rust-oauth` |
| The packages' tools | Audit log and monitor bring MCP tools of their own | `laravel-rust-audit`, `laravel-rust-monitor` |
| Log | Every MCP action that changes something is logged with its token and holder, in the MCP log and the audit log | `laravel-rust-mcp-access`, `laravel-rust-audit` |

### Operations and console

| Feature | What it means for you | Delivered by |
|---|---|---|
| Setup | `scripts/setup.sh` turns a clone into a running app with its first super admin | app |
| First account | `users:create` creates the first super admin and shows the link to their first password | app |
| The packages' commands | Sign-in, tokens, roles, OAuth clients, audit, monitor and MCP have commands that work without the interface | all packages |
| Behind a proxy | `TRUSTED_PROXIES` names whom the app believes about the visitor's IP | app |
| Health check | `/up` | framework |
| Database | PostgreSQL; queries per page measured and capped in tests | app |

### Quality that comes along

| Feature | What it means for you | Delivered by |
|---|---|---|
| Tests | Feature tests for every endpoint (guest, missing permission, invalid input, success), Vitest for the pages | app |
| Strict checks | clippy pedantic, no `unwrap` outside tests, `cargo deny`, `npm audit`, unused code found by knip and cargo-shear | app |
| CI | GitHub Actions: Rust (pinned and latest stable, and without the build features), frontend, cleanliness, dependencies, setup from a fresh clone; also checks that the TypeScript routes are current | app |
| The packages' pages current | A test fails when the packages' pages don't match the package version | app |

## Requirements

- [Rust](https://rustup.rs) (stable, 1.99 or newer)
- [Node.js](https://nodejs.org) 22.18+, 24.11+ or 26+, with npm
- [PostgreSQL](https://www.postgresql.org) 18; `.env` connects as `postgres` to `127.0.0.1` without a password, see
  [The database](#the-database)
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

### Make it your own

The kit's names are placeholders. Before your first release:

- The package's name, `laravel-rust-react-starter-kit`, in `package.json` and twice in `Cargo.toml`: `[package] name`
  and the `app` dev-dependency, through which the tests use the app's test helpers (changing only the first breaks
  `cargo test`). `cargo build` and `npm install --package-lock-only` carry it into the lock files. Keep
  `[lib] name = "app"`: `src/main.rs` and the tests import the app as `app`. The name of the program on a server is
  chosen apart from it, by `deploy/build-release.sh <name>` (see [deploy/](deploy/README.md)).
- `APP_NAME` in `.env`: the browser's tab, the mails and the name an agent's MCP command gives the server.
- The logo and icons: `public/images/logo.svg`, `public/images/logo-dark.svg`, `public/favicon.svg` and
  `public/favicon.ico`.
- `LICENSE-MIT`, `LICENSE-APACHE` and `license` in `Cargo.toml` license the kit; your application's license is
  yours to choose. `SECURITY.md` names how to report a vulnerability in the kit: name your own way.
- `.github/workflows`: `ci.yml` runs the checks on every push; `rust-version.yml` proposes a newer Rust every Monday.
  Keep, change or remove them.
- This README describes the kit: make it describe your application.

### The database

`DATABASE_URL` in `.env` names the database, `postgres://postgres@127.0.0.1/laravel` by default; `scripts/setup.sh`
creates it if it is missing. A PostgreSQL installed from your system's packages asks for a password over TCP: put it
into the URL (`postgres://postgres:secret@127.0.0.1/laravel`), or a user of your own and theirs. For development
only, a PostgreSQL in Docker that lets every local connection in without one:

```sh
docker run -d --name postgres -p 5432:5432 -e POSTGRES_HOST_AUTH_METHOD=trust postgres:18
```

### Mail in development

`.env` starts with `MAIL_MAILER=log`: mails go to the log, none is sent. Signing in works without mail, since
`scripts/setup.sh` shows the first super admin's link itself. Whatever needs a mail to arrive refuses while mail
doesn't work, and says so: creating a user (who chooses their first password by a link in a mail), a forgotten
password, registration and confirming a new email address. Super admin → Email shows the state.

For development, [Mailpit](https://mailpit.axllent.org) catches every mail and shows it at `http://localhost:8025`:

```sh
docker run -d --name mailpit -p 1025:1025 -p 8025:8025 axllent/mailpit
```

Then in `.env`:

```sh
MAIL_MAILER=smtp
MAIL_HOST=127.0.0.1
MAIL_PORT=1025
```

Restart `npm run dev` and send the test email under Super admin → Email. Once it has arrived in Mailpit, the page
says the mail works, and the steps above take mail.

## Development

- `npm run dev` starts the app, a queue worker and Vite, and rebuilds on changes. With the
  [Laravel CLI](https://laravel.com/rust/docs/installation) installed, `laravel dev` does the same, and
  `laravel <command>` runs the app's console commands (`laravel route:list`, `laravel list`); without it,
  `cargo run -- <command>`.
- Tests: `cargo test` against the database in `DATABASE_URL` (each test on its own copy), `npm test` for the pages.
- Before a commit: `cargo fmt`, `cargo clippy --all-targets`, `npm run check`, `npm run types:check`, `npm run knip`,
  `scripts/check-clean.sh`. `scripts/rust-like-ci.sh` runs CI's Rust job locally, with CI's Rust version, in Docker.
- To check on your own machine instead of on GitHub, for a private repository without Actions minutes for example,
  `scripts/like-ci.sh` runs every job of CI in Docker, with the versions CI pins, and names each job's result.
- After changing routes or page props: `cargo run -- wayfinder:generate`, and commit what it writes to
  `resources/js/actions` and `resources/js/wayfinder`.
- `AGENTS.md` describes the project's layout and conventions, for people and coding agents alike.

### Leaving out what you don't use

Seven parts are Cargo features, all on by default. A build without one has neither its code nor its crates:

| Feature | What it brings | Without it |
|---|---|---|
| `mcp` | The MCP endpoint at `/mcp` with its tools, through `laravel-rust-mcp-access` and `laravel-rust-api-tokens`: personal tokens in the profile and on an account's page, service accounts with their tokens, the MCP overview and settings, the rights `mcp.use`, `mcp.manage` and `administration.service_accounts`, the service accounts' tables and the texts of all of it | No `/mcp`, no OAuth route, no token, agent, service account or MCP page, menu entry or right, and no page of them in the frontend's bundle; the profile and an account's page show no tokens. A new password, a reset second factor or ended sessions are still noted, so a later build with MCP refuses every token and agent from before them (see [A new password ends every agent](#a-new-password-ends-every-agent)). A build without `mcp` is one without `oauth` too. A database that had it keeps its tables and rows untouched (tokens, OAuth clients and grants, service accounts, the MCP switches, the audit entries about them, which stay readable), and a later build with it finds them migrated already. Deleting an account still works: its tokens stay behind unused. Saving a role or an account in such a build drops the rights `mcp.use`, `mcp.manage` and `administration.service_accounts`, which the build doesn't know, as it drops any right no code declares: a later build with MCP needs them granted again. |
| `monitor` | The monitor, `laravel-rust-monitor`: errors, slow pages and queries, jobs and signs of life recorded on every server, a mail to the super admins on a new error, its pages, its switch on the modules page, its MCP tools and its texts | No monitor page, route, menu entry, switch or MCP tool, and no page of it in the frontend's bundle; an error is reported to the log only. A database that had it keeps its tables, rows and switch untouched, and a later build with it finds them migrated already. Coming back to a build with it after a while without, while it records, reports the scheduler as stopped once, with a mail, and settles that report with the scheduler's next sign of life. |
| `notes` | The example module: the team's notes, their pages, MCP tools and right, their table and their texts | No notes page, route, MCP tool or area, module switch or right, and no page of theirs in the frontend's bundle. A database that had them keeps the table and its rows untouched, and a later build with them finds it migrated already. Tokens with their MCP area keep working in their other areas, and the area keeps its switch. Saving a role or an account in such a build drops the right `notes.manage`, which the build doesn't know, as it drops any right no code declares: a later build with them needs it granted again. |
| `oauth` | Agents connecting to MCP in the browser and service accounts' clients getting tokens with their secret, through `laravel-rust-oauth` (needs `mcp`): the authorization server at `/oauth/*` and its metadata under `/.well-known/`, the connected agents in the profile, the clients on a service account's page, the MCP tools for both, its tables and its texts | No OAuth route, no agent or client on any page, no MCP tool of theirs, and no page of them in the frontend's bundle; MCP takes personal tokens and service accounts' tokens as before. A database that had it keeps its clients, grants, switch and audit entries untouched (the entries stay readable), and a later build with it finds them migrated already. An agent's last token works at `/mcp` until it ends, an hour after it was issued, and gets no successor; a later build with OAuth gives a grant from before a new password no new token. Deleting an account or a service account still works: its agents' grants and its clients stay behind unused. OAuth has no right or setting of its own, so saving a role, an account or the MCP settings in such a build changes nothing of it. |
| `passkeys` | Signing in with passkeys, through `webauthn-rs` and its crates under MPL-2.0 | No passkey on any page, no passkey route or MCP tool. Passkeys added before still go with a reset of the second factor. Saving the sign-in settings in such a build forgets that passkeys were switched on: a later build with them starts with passkeys off, until the super admin switches them on again. |
| `redis` | Redis for cache and queue (`CACHE_STORE=redis`, `QUEUE_CONNECTION=redis`) | Cache and queue in the database, as `.env.example` sets them |
| `sqs` | Amazon SQS and Laravel Cloud's queues, through the AWS SDK | The same |

Entries the audit log holds about a part a build leaves out, such as a switched monitor or a changed note, stay
readable there in the language of the reader: the log's words for every part, its actions, kinds, fields and values,
are in `lang/<locale>/audit.json`, which every build loads. Only its MCP tools' descriptions stay in the text set
`mcp`.

To leave all of them out, make `default = []` in `Cargo.toml`'s `[features]`, or pick the ones you keep. A single
build without changing the file: `cargo build --release --no-default-features --features passkeys`; the tests take
the same flags, `cargo test --no-default-features`. CI tests the two builds people use, with all of them and with
none (job Rust (minimum)), and lints the app with each one alone (job Rust (each feature)): that finds an import or a
`cfg` only a build with some of them misses, which every combination would find at the cost of 128 builds. The tests
of each of these builds run on your machine, with `scripts/like-ci.sh rust-features` (about a quarter of an hour);
CI leaves them out so it doesn't take that much longer.

A module's table comes with the module: its migration lives in `database/migrations/<module>/`, and its service
provider adds it with `app.migrations().add(...)`, so a build without the module doesn't create it. The frontend
bundles the pages that `wayfinder:generate` finds in the program, in `resources/js/wayfinder/page-modules.ts`: the
files in git are the default build's, and for another build, run `wayfinder:generate` with its features before
`npm run build`. `npx tsc -p tsconfig.build.json --noEmit` checks what that build's frontend reaches.

The texts of a feature are a text set of the same name, `lang/<locale>/<feature>/<group>.json`, such as
`lang/en/passkeys/mcp.json`: its keys are those of the group (`mcp.`), and a build without the feature doesn't load
them. `TEXT_SETS` in `src/app.rs` names the sets a build loads, and `tests/languages.rs` checks that each set comes with
its feature and only with it. A text a build without the feature words differently stays where it is, and the set words
it anew under the same key: each set is laid over the groups and the sets before it in `TEXT_SETS`, as `passkeys` words
`mcp.tools.security_status` of the set `mcp` anew.

### A build with tenants

The feature `tenancy`, off by default, turns the app into one that serves tenants, through
[`laravel-rust-multi-tenant`](https://crates.io/crates/laravel-rust-multi-tenant): each tenant has a database and a role
of its own and runs the whole app at its subdomain of `APP_URL`'s host, or at a domain of its own once its DNS proves
it. The app's own host stays the operator's. Build and test it with `--features tenancy`; CI does both in the job Rust
(tenants).

- `tenants:create <slug> --name <name> --admin <email>` makes a tenant: its database, its role and its tables, and then
  `tenant:setup` in the tenant's process, which makes the e-mail its first super admin and sends the link to the first
  password, at the tenant's host.
- A session, a user or an MCP token counts only where it was made: at the tenant's hosts for a tenant, at the app's
  own host for the operator. An unknown host gets `404`, a suspended tenant `503`, both in the visitor's language.
- Avatars of a tenant lie under `tenants/<id>/` on the shared disk, which a job deletes once the tenant is deleted.
- Cache, sessions, feature flags, the queue and the workflows' state stay in the database (`CACHE_STORE`,
  `SESSION_DRIVER`, `FEATURE_STORE`, `QUEUE_CONNECTION` and `WORKFLOW_STORE` `database`), each tenant's in its own: the
  package refuses a store the tenants would share.
- The tenants' databases and roles are made by `TENANCY_PROVISION_DATABASE_URL`: a role with `LOGIN CREATEDB
  CREATEROLE`, no superuser, that may connect to the app's database. It could open every tenant's database, so only
  the command that makes a tenant gets it, in its environment, never in `.env`, which every process reads; a tenant's
  process that sees it doesn't start. Locally: `TENANCY_PROVISION_DATABASE_URL=… cargo run --features tenancy --
  tenants:create acme --name Acme`. `postgres` and `template1` should be closed to everyone else (`REVOKE CONNECT,
  TEMPORARY … FROM PUBLIC`), so that a tenant's role reaches its own database only.
- Beside `queue:work` and the scheduler, `tenants:work` runs a worker for each tenant with jobs due and
  `tenants:schedule` each tenant's scheduler; a deploy runs `tenants:migrate` after `migrate`. The package's README
  explains them; `deploy/README.md`, "2c. An app with tenants", sets all of it up on a server.
- Each tenant's host is an OAuth issuer of its own, beside the app's own host that `APP_URL` names: its metadata, its
  consent page and its MCP endpoint name the host the agent reached, its people connect agents there, and its service
  accounts get clients. Clients, codes and tokens lie in the tenant's database, so what one host gave out counts at no
  other. The server trusts every host (`trust_hosts(["*"])` in `src/app.rs`) only because the tenancy package turns a
  host no tenant has away before it; behind a proxy, its forwarded host counts only from `TRUSTED_PROXIES`.
- The monitor and the developer tools belong to the installation: the monitor records every tenant's requests in the
  app's own database, and the developer tools' traces span the process. Only the super admins at the app's own host
  have their pages, menu entry, switches and MCP tools; at a tenant's host they answer `404`, and the token dialog
  there doesn't offer the area Tenants either.
- Super admins at the app's own host run the tenants from the console, `/super-admin/tenants` (menu entry Tenants), or
  through the same MCP tools, with a token of the area Tenants, which no service account reaches: make, suspend,
  activate and delete a tenant, its domains, and which modules it has. Each change goes into the central audit log.
- The console's pages, `resources/js/pages/vendor/multi-tenant`, need the props and routes only this build has, while
  the generated files in git are the default build's, so `npm run types:check` and the lint of `vp check` leave them
  out; its format check covers them in every build. To work on them, generate this build's files and check them as CI's
  job Rust (tenants) does, then put `tsconfig.json` back and generate the default build's files again before committing
  (the stores are named because this build refuses the `memory` ones):

  ```sh
  APP_ENV=testing CACHE_STORE=database SESSION_DRIVER=database FEATURE_STORE=database QUEUE_CONNECTION=database \
    WORKFLOW_STORE=database cargo run --features tenancy -- wayfinder:generate
  sed -i.default '/"exclude": \[/d' tsconfig.json
  npx tsc --noEmit && WITH_TENANTS=1 npx vp lint && WITH_TENANTS=1 npm run knip && WITH_TENANTS=1 npm test
  mv tsconfig.json.default tsconfig.json && APP_ENV=testing cargo run -- wayfinder:generate
  ```

### Themes

The themes are shadcn presets, unchanged except for their selector: `resources/css/themes/standard.css` (shadcn
neutral with Inter, on `:root`/`.dark`), `blue.css` and `warm.css`. The super admin picks one at
`/super-admin/theme`; everyone chooses light or dark in their profile.

To bring a preset in again, after a shadcn update for example:

1. In a throwaway copy of the project, run `npx shadcn@latest apply <preset> --only theme,font -y`.
2. From the changed `resources/css/app.css`, move the `:root` block to `[data-theme='<name>']` and the `.dark` block to
   `.dark[data-theme='<name>']` in `resources/css/themes/<name>.css`, along with the font's `@import` and
   `--font-sans`/`--font-heading` from `@theme inline`.
3. If the copy's `package.json` has a new `@fontsource-variable/*` version, install it here as well.

A new theme also needs a variant in `Theme` (`src/features.rs`), an `@import` in `resources/css/app.css` and its name in
`lang/*/app.json` under `super_admin.theme`.

## The example module

The kit comes with one module, **Notes**: a list of notes the team shares, to create, edit and delete. It is small on
purpose. It shows every piece a module of your own needs, each where it belongs.

| Piece | Where |
|---|---|
| The module: name, menu, icon, its switch and its routes | `src/modules/notes/mod.rs`, its line in `ALL` in `src/modules/mod.rs` |
| Pages and their handlers | `src/modules/notes/handlers/notes.rs`, `resources/js/pages/notes/` |
| Table and record | `database/migrations/notes/`, which the module's provider adds, and `src/models/note.rs` |
| What it does, for the pages and MCP alike | `src/actions/notes.rs` |
| Its permission | `MANAGE_NOTES` and the group `NOTES` in `src/permissions.rs` |
| MCP tools | `src/mcp/notes.rs`, the area `Area::Notes` in `src/mcp/mod.rs` |
| Audit log | `impl Auditable for Note` and `.audit::<Note>()` in `src/audit.rs` |
| Texts | the text set `notes`, `lang/de/notes/` and `lang/en/notes/` |
| Tests | `tests/notes.rs`, `tests/mcp_notes.rs`, `tests/without_notes.rs`, `resources/js/tests/notes/` |
| Leaving it out of a build | the Cargo feature `notes`, behind which every piece above sits |

A module is open to whoever holds its permission, and only while it is switched on: switched off, its routes answer
404, its menu entry, MCP tools and permission disappear, and the administrator role no longer grants that permission.
Its data stays, and so do the permissions people were given: they count again once the module is back on.

The home page leads into the module someone used last, as long as it is still open to them, otherwise into the first
open one in the order of `ALL`. The sidebar shows the menu of the module one is in; the kit, with one module, has no
bar to switch between modules. An app with several returns one as `moduleBar` from
`resources/js/layouts/module-bar.tsx`: it gets the open modules, and the layout shows it in the page header while at
least one is open.

**Switching it off.** A super admin switches it under Super admin → Modules, for the whole installation. To start
without it, let `enabled()` in `src/modules/notes/mod.rs` return `false`.

**Leaving it out.** Build without the feature `notes` (`default` in `Cargo.toml`, see "Leaving out what you don't
use"): nothing of it is in the program, its texts aren't loaded and its pages aren't bundled. A database that had it
keeps the table, and its MCP area keeps its switch. Saving a role or an account in such a build drops the right
`notes.manage`, which the build doesn't know, as it drops any right no code declares: a later build with the notes
needs it granted again.

**Removing it.**

1. Delete `src/modules/notes/` and its line in `ALL`, `src/actions/notes.rs`, `src/models/note.rs` with its line in
   `src/models/mod.rs`, `src/mcp/notes.rs`, and `resources/js/pages/notes/`.
2. Remove `Area::Notes` from `src/mcp/mod.rs`, `MANAGE_NOTES` and `NOTES` from `src/permissions.rs`, and the note
   from `src/audit.rs`. The compiler lists what still refers to them.
3. The table: before your first deploy, delete `database/migrations/notes/`. After it, add a migration that drops
   `notes`; migrations only go forward.
4. Delete the text sets `lang/*/notes/` with `"notes"` in `TEXT_SETS` (`src/app.rs`) and in `tests/languages.rs`,
   their imports in `resources/js/lib/i18n.ts`, the fixtures `tests/fixtures/*/en/notes/`, the feature `notes` in
   `Cargo.toml`, the note tests, the parts of other tests behind `feature = "notes"`, and `with_notes()` and
   `note_keeper()` in `src/testing.rs`. The module system's own tests use a module of the tests,
   `src/modules/fixture.rs`, and stay.
5. Run `cargo run -- wayfinder:generate`, `cargo test`, `npm test` and `npm run types:check`. The translations test
   names any text no code uses any more.

**A module of your own.** Copy the pattern:

1. A folder `src/modules/<name>/` with its `MODULE` (name, title, icon, menu, the permission it needs, the permissions
   it brings) and a flag `module.<name>`, which is its switch. Add the module to `ALL`.
2. A migration with indexes for the order its list uses, a model, and actions that both the pages and MCP call.
3. Its permissions as constants and a group in `src/permissions.rs`.
4. Handlers and pages, MCP tools in an area of their own, and a line in the audit log.
5. Texts in German and English, then `cargo run -- wayfinder:generate`.
6. Tests for each endpoint: guest, missing permission, invalid input and success, as `tests/notes.rs` does.

## Packages

| Package | Version | In one sentence |
|---|---|---|
| [`laravel-rust-authentication`](https://crates.io/crates/laravel-rust-authentication) | 0.17 | Sign-in with second factor, passkeys and magic links, devices and security log |
| [`laravel-rust-permissions`](https://crates.io/crates/laravel-rust-permissions) | 0.9 | Roles and permissions, with permissions as types |
| [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens) | 0.7 | Bearer tokens with abilities and an expiry |
| [`laravel-rust-mcp-access`](https://crates.io/crates/laravel-rust-mcp-access) | 0.11 | An MCP server that acts with its holder's permissions |
| [`laravel-rust-oauth`](https://crates.io/crates/laravel-rust-oauth) | 0.8 | OAuth 2.1 for agents and service accounts |
| [`laravel-rust-audit`](https://crates.io/crates/laravel-rust-audit) | 0.11 | Audit log of every change |
| [`laravel-rust-monitor`](https://crates.io/crates/laravel-rust-monitor) | 0.11 | Monitoring in production: errors, slow pages and queries, failed jobs |
| [`laravel-rust-localization`](https://crates.io/crates/laravel-rust-localization) | 0.7 | Languages, from the profile, a link or the browser |
| [`laravel-rust-wayfinder`](https://crates.io/crates/laravel-rust-wayfinder) | 0.4 | Typed routes and page props for TypeScript |
| [`laravel-rust-security-headers`](https://crates.io/crates/laravel-rust-security-headers) | 0.4 | CSP with nonces, HSTS and the other security headers |
| [`laravel-rust-devtools`](https://crates.io/crates/laravel-rust-devtools) | 0.7 | Developer toolbar with a request debugger |
| [`laravel-rust-support`](https://crates.io/crates/laravel-rust-support) | 0.1 | What the packages share, such as random secrets and menu items; the app uses its `random_token` |

## Connecting over MCP

Programs such as Claude Code work with the app over MCP, with the same permissions as in the browser.

1. A super admin keeps MCP switched on under Super admin → MCP (on by default) and gives the person the "Use MCP"
   permission. If the installation requires a second factor, they must have set it up.
2. Connect the agent:
   - **OAuth:** `claude mcp add --transport http my-app https://<host>/mcp`. On first use the agent opens the
     browser, the person signs in and agrees; under Profile → Connected agents they disconnect it again.
   - **Token:** in the profile under MCP access, the person creates a token (name, expiry of 30, 90 or 365 days or
     never, areas, read-only if wanted), confirmed with their password. It is shown once, with the finished command,
     which names the server after `APP_NAME`:

     ```sh
     claude mcp add --transport http my-app https://<host>/mcp --header "Authorization: Bearer <token>"
     ```

     Other clients need the same two things: the address `/mcp` and the header `Authorization: Bearer <token>`.

   `<host>` is the host in `APP_URL`: the endpoint answers only there and on `localhost`, `127.0.0.1` and `::1`, and
   refuses every other name with `403`, so a page elsewhere can't point its own name at the server. If clients reach
   it under another name as well, add that name with `McpAccessServiceProvider::trust_hosts` in `src/mcp/mod.rs`.
3. A token never does more than its holder, and only in the chosen areas. Whoever loses the permission or is
   deactivated, their tokens stop working at once. Each person has at most 20 valid tokens.
4. What a token changes is listed under Administration → MCP log; entries older than 365 days are deleted daily.
   Under Administration → MCP access an administrator also revokes other people's tokens.

Programs that only work over MCP get a **service account** (Administration → Service accounts) instead of a user:
no password and no sign-in, with roles, tokens and OAuth clients of their own.

### A new password ends every agent

A changed or reset password must end the tokens and agents the old one let in, and so must a second factor reset by
whoever looks after accounts and sessions ended from the console. The app notes each of them in
`users.credentials_changed_at`, with three listeners in `src/listeners.rs` that run in every build, with or without MCP.
`User::tokens_valid_since` returns it, and `laravel-rust-api-tokens` refuses every token issued before it on every
request, while `laravel-rust-oauth` gives a grant from before it no new token (`invalid_grant`, and the log says the
sign-in changed). That is the security stamp of ASP.NET Identity, and RFC 9700 §4.14.2 asks it of OAuth: the check is
made when a token is read, so it holds however the token survived the change, such as through a build without MCP or
OAuth, whose listeners couldn't revoke what they didn't know. The profile and an account's page show such a token as
ended. A token made right after the change, in the same moment, still works. A service account has no password, second
factor or session of its own, so nothing of it changes: its tokens end by revoking them, its clients by a new secret,
and switching it off stops all of it.

The listener `revoke_mcp_tokens_after_a_new_password` still revokes the tokens at once on a new password, which ends
the agents' grants with them, so the profile lists none; the check above would refuse them anyway.

`PasswordChanged` comes for exactly a new password, from the profile or a link, and not when signing in hashes the
same password anew.

## Operations

[`docs/operations.md`](docs/operations.md) covers the settings that matter in production: encrypted sessions, the
proxy in front of the app, sign-in limits, caching and security headers. [`deploy/`](deploy/README.md) sets up a
fresh Ubuntu server for one or more apps (PostgreSQL, Caddy, backups) and rolls releases out and back, from your
machine or from a CI job of your own.

## Security vulnerabilities

Please report security vulnerabilities privately, not in a public issue: [SECURITY.md](SECURITY.md) describes how.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Laravel for Rust is
open-sourced software licensed under the [MIT license](https://opensource.org/licenses/MIT).
