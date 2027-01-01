# Developing with the kit

How to make the kit your own, run it and work on it day to day. The [README](../README.md) has the requirements and
the quick start.

## Make it your own

The kit's names are placeholders. Before your first release:

- The package's name, `laravel-rust-react-starter-kit`, in `package.json` and twice in `Cargo.toml`: `[package] name`
  and the `app` dev-dependency, through which the tests use the app's test helpers (changing only the first breaks
  `cargo test`). `cargo build` and `npm install --package-lock-only` carry it into the lock files; take npm 11.16 or
  newer, as an older one writes a lock CI's `npm ci` refuses (`scripts/check-lock.sh` says so). Keep
  `[lib] name = "app"`: `src/main.rs` and the tests import the app as `app`. The name of the program on a server is
  chosen apart from it, by `deploy/build-release.sh <name>` (see [deploy/](../deploy/README.md)).
- `APP_NAME` in `.env`: the browser's tab, the mails and the name an agent's MCP command gives the server.
- The logo and icons: `public/images/logo.svg`, `public/images/logo-dark.svg`, `public/favicon.svg` and
  `public/favicon.ico`.
- `LICENSE-MIT`, `LICENSE-APACHE` and `license` in `Cargo.toml` license the kit; your application's license is
  yours to choose. `SECURITY.md` names how to report a vulnerability in the kit: name your own way.
- `.github/workflows`: `ci.yml` runs the checks on every push; `rust-version.yml` proposes a newer Rust every Monday.
  Keep, change or remove them.
- The README and the files in `docs/` describe the kit: make them describe your application.

## The database

`DATABASE_URL` in `.env` names the database, `postgres://postgres@127.0.0.1/laravel` by default; `scripts/setup.sh`
creates it if it is missing. A PostgreSQL installed from your system's packages asks for a password over TCP: put it
into the URL (`postgres://postgres:secret@127.0.0.1/laravel`), or create a user of your own with a password. For
development only, a PostgreSQL in Docker that lets every local connection in without one:

```sh
docker run -d --name postgres -p 127.0.0.1:5432:5432 -e POSTGRES_HOST_AUTH_METHOD=trust postgres:18
```

The tests create a database for each test running at once and build it anew, and a test waits five seconds for a
connection to it. On a disk busy with other work that can take longer, and the test fails at the start without having
run. A PostgreSQL for the tests alone can keep its data in memory, as CI's does; what it holds is gone when the
container stops, so keep your development data in the one above:

```sh
docker run -d --name postgres-tests --tmpfs /var/lib/postgresql -p 127.0.0.1:5433:5432 \
    -e POSTGRES_HOST_AUTH_METHOD=trust -e POSTGRES_DB=laravel postgres:18
DATABASE_URL=postgres://postgres@127.0.0.1:5433/laravel cargo test
```

## Mail in development

`.env` starts with `MAIL_MAILER=log`: mails go to the log, none is sent. Signing in works without mail, since
`scripts/setup.sh` shows the first super admin's link itself. Whatever needs a mail to arrive refuses while mail
doesn't work, and says so: creating a user (who chooses their first password by a link in a mail), a forgotten
password, registration and confirming a new email address. Super admin → Email shows the state.

For development, [Mailpit](https://mailpit.axllent.org) catches every mail and shows it at `http://127.0.0.1:8025`:

```sh
docker run -d --name mailpit -p 127.0.0.1:1025:1025 -p 127.0.0.1:8025:8025 axllent/mailpit
```

Then in `.env`:

```sh
MAIL_MAILER=smtp
MAIL_HOST=127.0.0.1
MAIL_PORT=1025
```

Restart `npm run dev` and send the test email under Super admin → Email. Once it has arrived in Mailpit, the page
says the mail works, and the steps above take mail.

# Working on the app

- `npm run dev` starts the app, a queue worker and Vite, and rebuilds on changes. With the
  [Laravel CLI](https://laravel.com/rust/docs/installation) installed, `laravel dev` does the same, and
  `laravel <command>` runs the app's console commands (`laravel route:list`, `laravel list`); without it,
  `cargo run -- <command>`.
- Tests: `cargo test` against the database in `DATABASE_URL` (each test on its own copy), `npm test` for the pages.
- Before a commit: `cargo fmt`, `cargo clippy --all-targets`, `npm run check`, `npm run types:check`, `npm run knip`,
  `scripts/check-clean.sh`. `scripts/rust-like-ci.sh` runs CI's Rust job locally, with CI's Rust version, in Docker.
- To check on your own machine instead of on GitHub, for a private repository without Actions minutes for example,
  `scripts/like-ci.sh` runs every job of CI in Docker, with the versions CI pins, and names each job's result,
  or why a job didn't run.
- After changing routes or page props: `cargo run -- wayfinder:generate`, and commit what it writes to
  `resources/js/actions` and `resources/js/wayfinder`.
- `AGENTS.md` describes the project's layout and conventions, for people and coding agents alike.

## Leaving out what you don't use

Seven parts are Cargo features, all on by default. A build without one has neither its code nor its crates:

| Feature | What it brings | Without it |
|---|---|---|
| `mcp` | The MCP endpoint at `/mcp` with its tools, through `laravel-rust-mcp-access` and `laravel-rust-api-tokens`: personal tokens in the profile and on an account's page, service accounts with their tokens, the MCP overview and settings, the rights `mcp.use`, `mcp.manage` and `administration.service_accounts`, the service accounts' tables and the texts of all of it | No `/mcp`, no OAuth route, no token, agent, service account or MCP page, menu entry or right, and no page of them in the frontend's bundle; the profile and an account's page show no tokens. A new password, a reset second factor or ended sessions are still noted, so a later build with MCP refuses every token and agent from before them (see [A new password ends every agent](mcp.md#a-new-password-ends-every-agent)). A build without `mcp` is one without `oauth` too. A database that had it keeps its tables and rows untouched (tokens, OAuth clients and grants, service accounts, the MCP switches, the audit entries about them, which stay readable), and a later build with it finds them migrated already. Deleting an account still works: its tokens stay behind unused. Saving a role or an account in such a build drops the rights `mcp.use`, `mcp.manage` and `administration.service_accounts`, which the build doesn't know, as it drops any right no code declares: a later build with MCP needs them granted again. |
| `monitor` | The monitor, `laravel-rust-monitor`: errors, slow pages and queries, jobs and signs of life recorded on every server, a mail to the super admins on a new error, its pages, its switch on the modules page, its MCP tools and its texts | No monitor page, route, menu entry, switch or MCP tool, and no page of it in the frontend's bundle; an error is reported to the log only. A database that had it keeps its tables, rows and switch untouched, and a later build with it finds them migrated already. Coming back to a build with it after a while without, while it records, reports the scheduler as stopped once, with a mail, and settles that report with the scheduler's next sign of life. |
| `notes` | The example module: the team's notes, their pages, MCP tools and right, their table and their texts | No notes page, route, MCP tool or area, module switch or right, and no page of theirs in the frontend's bundle. A database that had them keeps the table and its rows untouched, and a later build with them finds it migrated already. Tokens with their MCP area keep working in their other areas, and the area keeps its switch. Saving a role or an account in such a build drops the right `notes.manage`, which the build doesn't know, as it drops any right no code declares: a later build with them needs it granted again. |
| `oauth` | Agents connecting to MCP in the browser and service accounts' clients getting tokens with their secret, through `laravel-rust-oauth` (needs `mcp`): the authorization server at `/oauth/*` and its metadata under `/.well-known/`, the connected agents in the profile, the clients on a service account's page, the MCP tools for both, its tables and its texts | No OAuth route, no agent or client on any page, no MCP tool of theirs, and no page of them in the frontend's bundle; MCP takes personal tokens and service accounts' tokens as before. A database that had it keeps its clients, grants, switch and audit entries untouched (the entries stay readable), and a later build with it finds them migrated already. An agent's last token works at `/mcp` until it ends, an hour after it was issued, and gets no successor; a later build with OAuth gives a grant from before a new password no new token. Deleting an account or a service account still works: its agents' grants and its clients stay behind unused. OAuth has no right or setting of its own, so saving a role, an account or the MCP settings in such a build changes nothing of it. |
| `passkeys` | Signing in with passkeys, through `webauthn-rs` and its crates under MPL-2.0 | No passkey on any page, no passkey route or MCP tool. Passkeys added before still go with a reset of the second factor. Saving the sign-in settings in such a build forgets that passkeys were switched on: a later build with them starts with passkeys off, until the super admin switches them on again. |
| `redis` | Redis for cache and queue (`CACHE_STORE=redis`, `QUEUE_CONNECTION=redis`) | Cache and queue in the database, as `.env.example` sets them |
| `sqs` | Amazon SQS and Laravel Cloud's queues, through the AWS SDK | The same |

Entries the audit log holds about a part a build leaves out, such as a switched monitor or a changed note, stay
readable there in the language of the reader: the log's words for every part, its actions, kinds, fields and values,
are in the sets `audit` and `app` of `lang-server/`, which every build loads.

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

The code spells every text in English, which is also its key: `lang::get!("Save")` in Rust, `t('Save')` on a page, and
for a number `lang::choice!(n, ":count entry", ":count entries", ...)` and `choice(n, ':count entry', ':count entries')`.
`lang/de.json` has the German, a plural message under its English plural with a text for each form. `lang/en.json` only
says what English words otherwise than the key. The texts of every feature are in the one file: a build without the
feature keeps them unused. The type check reads the texts from `lang/de.json`, so a page can't show one without German.

A text that one place names and another says, such as a menu entry's title, a toast, the label of a permission or what
a constant holds, is a `Text` of `laravel-rust-support`, spelled `text!("Profile")` and said with
`lang::get!(title.english())`. A function takes a `Text` instead of a `&str`, as those of the packages do for a label,
so whatever way the text goes, it was spelled where the translations test finds it, and a key such as
`text!("app.profile.title")` doesn't compile.

The same English has one German everywhere, so the app and the packages say the same thing in the same words.

What only the server says belongs in `lang-server/<set>/de.json` instead, because every page gets all of `lang/`, a
guest's too: the mails, the descriptions of the MCP tools, refusals, the words of the audit log and what the console
says. They tell of what a visitor must not learn, such as that there are hidden accounts, and each page would carry
them for nothing. `SERVER_TEXTS` in `src/app.rs` registers these sets as a package does its own, whose texts stay on
the server too: `app` and `audit` are every build's, the others come with the feature of their name. The server reads
all of them as one, so a text is in one file only.

The set `audit` holds the words `laravel-rust-audit` builds from names: a column `is_super_admin` is looked up as
`Is super admin`, and `en.json` there says it better where the name alone reads badly. A column named like something
else the app says, and the values stored by a name, are worded in `translate` in `src/audit.rs`.

A text that reads differently in a build with a feature is chosen in Rust, as `DELETE_HINT` in
`src/http/handlers/profile.rs` says what deleting an account takes with it; a page gets it as a prop.
`tests/languages.rs` checks that each set comes with its feature and only with it, and that a guest's page has none of
them.

`lang/de.json` also holds the names of the fields in validation messages (`"avatar": "Profilbild"`), and it is where the
app words a package's text its own way: by the English for what the server says
(`"These credentials do not match our records."`), by the key for what a page of the package shows
(`"authentication.login.title"`). Validation messages themselves need no entry: German comes with the packages.

## A build with tenants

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
  host no tenant has away before it; behind a proxy, its forwarded host counts only from `TRUSTED_PROXIES`,
  and not at all with `TRUST_FORWARDED_HOST=false`.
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

## Themes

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
`lang/de.json`, by its English label.
