# Laravel for Rust Application

This is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`; add `api.rs` or `channels.rs` when the app gets an API or broadcasting).
- `src/http/handlers/` — Request handlers organized by resource.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Database models and factories.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `database/migrations/` — SQL migrations.
- `resources/js/pages/` — Inertia React page components.
- `resources/js/pages/vendor/` and `resources/js/vendor/` — the pages of the laravel-rust-* packages, written by `laravel <package>:ui` (`audit`, `authentication`, `mcp-access`, `monitor`, `oauth`, `permissions`, and `multi-tenant` in a build with tenants). Don't edit them; run the commands again after updating the crates (`tests/package_pages.rs` fails until then).
- `tests/` — Feature and direct component tests (`#[laravel::test]`).

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`). The tests need Postgres at `DATABASE_URL`, each test on its own copy of the database. Where that database runs on your machine belongs in `AGENTS.local.md`, a file of your own for what holds only on your machines (add `@AGENTS.local.md` to `CLAUDE.md` so an agent reads it); CI brings its own.
- Build features: `mcp`, `monitor`, `notes`, `oauth` (needs `mcp`), `passkeys`, `redis` and `sqs` are Cargo features, all on by default (docs/development.md, "Leaving out what you don't use"). `tenancy` is off by default: the app serving tenants through `laravel-rust-multi-tenant`, built and tested with `--features tenancy` (docs/development.md, "A build with tenants"; CI job Rust (tenants)). The console's pages, `resources/js/pages/vendor/multi-tenant`, are left out of `npm run types:check`, the lint of `vp check` (its format check covers them) and the page test, because the generated files in git are the default build's; CI's job Rust (tenants) generates its own and checks every file, and docs/development.md says how to do that locally. Code that needs one goes behind `#[cfg(feature = "…")]`, and `cargo clippy --all-targets --no-default-features` and `cargo test --no-default-features` check the build without them; CI does so in its job Rust (minimum), and its job Rust (each feature) lints the app with each feature alone; `scripts/like-ci.sh rust-features`, which runs only when named, also tests each of these builds. The pages' texts are in `lang/<locale>.json` for every build; what only the server of a build with a feature says goes into the feature's set, `lang-server/<feature>/<locale>.json`, which `SERVER_TEXTS` in `src/app.rs` loads with the feature (docs/development.md, same section); the audit log's words stay in `lang-server/app/<locale>.json`, since every build shows the entries of every other.
- Data an installation needs, such as the Administrator role, comes from a migration; `database/seeders` holds sample data for local and testing only and refuses elsewhere. Super admins come only from `users:create`.
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed. Outside `local` and `testing` the sign-in package refuses the `memory` cache: give `CACHE_STORE=database`, or `APP_ENV=testing` for a command that only writes or checks files, as CI does for `wayfinder:generate --check`.
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- CI's Rust: `scripts/rust-like-ci.sh` runs the Rust job's steps (fmt, clippy, docs, tests) with the Rust CI pins in `.github/rust-version`, in Docker against a Postgres of its own; the local toolchain may be older, and a newer clippy finds more. Run it before pushing, next to the local toolchain.
- CI's jobs: `scripts/like-ci.sh` runs the jobs of `ci.yml` (Rust, Rust (minimum), Rust (tenants), Rust (stable), Frontend, Cleanliness, Dependencies, Setup from a fresh clone; Rust (each feature) only when named, `scripts/like-ci.sh rust-features`) in Docker with the versions `ci.yml` pins, each on a fresh copy of the working tree; `scripts/like-ci.sh frontend` runs one. A crate that `Cargo.toml` finds by path outside the tree (a `[patch]` on `../some-crate`) is mounted read-only; every Rust, the pinned one too, is installed with rustup, since Docker Hub gets a release's image later. Ctrl-C stops the run and removes its containers. The last lines name each job's exit code, time and tests, or `not run` and why; what Rust (stable) finds is only a warning, as on GitHub, but a run in which it couldn't start fails.
- Run frontend tests: `npm test` (Vitest through `vp test`, React Testing Library on happy-dom). They live in `resources/js/tests/`, never under `pages/`, whose every file Inertia bundles as a page; `resources/js/tests/setup.ts` stubs `usePage` and the router, `resources/js/tests/page.ts` hands a page its props with the real `lang/` translations.
- Typecheck frontend: `npm run types:check`
- Lint/format frontend: `npm run check` / `npm run check:fix`
- Unused code: `npm run knip` (files, exports, npm packages; `knip.jsonc`), `cargo shear --deny-warnings` (crates nothing uses, `.rs` files no `mod` line reaches; `cargo install cargo-shear --locked`), `scripts/check-clean.sh` (TODO notes outside TypeScript, commented-out code, utils/helpers/common modules, `max-w-*` in pages)
- Build frontend assets: `npm run build` (or `npm run build:ssr` for SSR)
- Server: `deploy/build-release.sh <app>` builds a release for the server; `deploy/simulation/prove.sh` proves the whole recipe in Docker after a change to `deploy/` (`deploy/README.md`).
- Route functions for pages: `cargo run -- wayfinder:generate` writes `resources/js/actions` (one module per handler module, `import { update } from '@/actions/app/http/handlers/profile'`) and `resources/js/wayfinder`; commit them, CI fails on `--check` when they don't match the routes. A link that also says the user may do something stays a server prop or becomes a `can_*` bool.
- Page props: a page is a struct with `#[derive(laravel_rust_wayfinder::Page)]` and `#[page("users/Index")]`, rendered with `.render()`, its field types `Serialize + ts_rs::TS` (a type of your own with `#[laravel_rust_wayfinder::typescript]` and `#[derive(Serialize)]`, which writes `Timestamp` and `Decimal` as `string`); shared props are the middleware's `#[derive(SharedProps)]` struct. `wayfinder:generate` writes their TypeScript to `resources/js/wayfinder/pages.ts`, and the page reads `PageProps<'users/Index'>` from `@/wayfinder/pages` instead of an interface of its own. Name a prop type for its area (`MailSetup`, not `Mail`): every page's types share that one file. The packages' types come with their `typescript` feature.

## Conventions

- Credo: take the idea of a Laravel feature, not its PHP code or conventions. Where Rust makes it safer, clearer or simpler, for example with types the compiler checks instead of strings checked at runtime, build it the Rust way. Every plan answers: what is the Laravel idea, and where does Rust do it better?
- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Model IDs and foreign keys are `i64`, as in the framework docs: Postgres has no unsigned `bigint`. The skills' `u64` examples, which come with the framework's starter, don't apply here.
- Pages are structs with `#[derive(laravel_rust_wayfinder::Page)]`, rendered with `.render()` (see "Page props" above), so the frontend gets their types. The skills' `inertia::render("Posts/Index", props! { ... })` examples, which come with the framework's starter, don't apply here either.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks. Its two-factor authentication, password confirmation and personal access tokens are the framework's own; this app has them from `laravel-rust-authentication` and `laravel-rust-api-tokens` and doesn't switch the framework's on.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets.
- `upgrading-laravel-rust` — Upgrading `laravel-rust` to the latest release and applying applicable changes from the bundled `docs/upgrade.md`.
- `ai-sdk` — Agents, tools, streaming and embeddings with `laravel::ai`, once an app switches the framework's feature `ai` on.
- `rust-best-practices` — General Rust (Apollo GraphQL's handbook): borrowing, error handling, clippy discipline, generics, docs.

When skills disagree, the Laravel for Rust skills win for anything the framework covers, except the two points under Conventions above (`i64` IDs, pages): handlers, models, input, auth, tests and errors (`laravel::Result`, not `anyhow`; feature tests check several things about one request). `rust-best-practices` covers plain Rust beyond that. Reference for the packages' public API: the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html) and Microsoft's [Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines/).

## Product rules

- Every visible text, validation messages, toasts and aria-labels included, exists in German and English. The code spells the English text, which is the key, `lang::get!("Save")` in Rust, `text!("Save")` where Rust only names it for another place to say (a menu entry, a toast, a permission's label; from `laravel-rust-support`), and `t('Save')` on a page, and `lang/de.json` has its German (`"Save": "Speichern"`); `lang/en.json` only has what English says otherwise than the key. The packages bring their own, in their `i18n.ts` and `lang/de.json`. The app's `lang/de.json` also holds the names of the fields in validation messages, and any package text the app words its own way, which wins over the package's. The same English has one German everywhere. Every page gets all of `lang/`, a guest's too, so nothing confidential goes there: what only the server says (audit log, mails, MCP tools, refusals, console) goes into `lang-server/<set>/de.json`, the words of the audit log by the names `AuditTerm` spells out (`Is super admin`). A text is in one of these files only. Tests and E2E checks cover both languages.
- Every action that changes something answers with a toast (Sonner via `inertia::flash`, see `src/http/toast.rs`).
- Pages use the layout's frame and `PageHeader` at full width. Tables and lists span the full width; forms and settings use `FormSection` (title and explanation left, fields right). No page-level `max-w-*`; reuse the shared components instead of rebuilding them per page.
- Theming goes through shadcn components and tokens only, nothing hand-rolled.
- Performance from the start:
  - Database: no N+1 (`.with(...)`, `with_count`), indexes in the migration, pagination with a fixed `order_by`.
  - Server: slow side effects (mail, images, external APIs) run in jobs, not in the request.
  - Frontend: only the props a page needs, deferred props for expensive data, small page bundles.
  - Measure query count, response time and bundle size of a change; `tests/query_budgets.rs` holds every page to its number of queries.
- Clean code: follow `rust-best-practices` in addition to the Laravel for Rust skills (which win on conflict). No dead code, leftovers or comments that narrate the code. Justify every new dependency (license, maintenance, why the framework doesn't cover it); `cargo deny check` and `npm audit` stay green.

## Dependencies

Dependabot raises the crates, the npm packages and the pinned actions every Monday, with two exceptions in `.github/dependabot.yml`:

- `vite-plus` and `@voidzero-dev/vite-plus-core` are raised by hand and together: vite-plus wants exactly one core, which the `vite` alias names in `devDependencies` and in `overrides`.
- `@types/node` stays on the major version of the oldest Node in `engines`.

After a change to `package.json` or `package-lock.json`, `scripts/check-lock.sh` runs `npm ci` in CI's Node image within seconds: a lock an older npm wrote may pass on your machine and fail there.

## Quality gates

- Lints live in `[lints]` in `Cargo.toml`: no `unsafe`, no `unwrap`/`expect` outside tests, clippy `pedantic`. Fix a lint rather than silencing it; when silencing is right, use `#[expect(...)]` with the reason.
- `cargo deny check` (config in `deny.toml`) checks dependencies for known vulnerabilities, licenses and sources; CI runs it on every push.
- Cleanliness can't get worse unnoticed: clippy (`dbg!`, `todo!`, `println!`, `#[allow]`, `#[expect]` without `reason`) and oxlint (`console`, TODO comments, `@ts-ignore`, blanket `eslint-disable`) refuse leftovers; the translations test fails on a text without German, one no code uses or one that belongs on the server; CI's Cleanliness job and the Frontend job run the three unused-code checks above. Fix a finding instead of widening an exception; a new exception (knip.jsonc, `cargo-shear` metadata, a text the test can't see in the code) needs its reason next to it.

## Definition of done

What we recommend before a change counts as done; adapt it to your team.

- Every endpoint is tested: guest, missing permission, invalid input, and success including the database state.
- A look at the change in the running app: on a desktop and a phone, in both languages, light and dark. Tests alone don't show a broken layout.
- A second pair of eyes, a colleague or a fresh agent, reviews the change before it is merged.
