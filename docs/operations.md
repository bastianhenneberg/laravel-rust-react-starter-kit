# Operations

What matters when the app runs in production. The values live in `.env.example`.

## Sessions

`SESSION_ENCRYPT=true`. Sessions live in the database (`SESSION_DRIVER=database`) and are readable there without it.
Between creating a new MCP token and showing it once, for example, the session holds it in plain text: anyone who can
read the `sessions` table, say through a backup, would otherwise have it.

## Behind a proxy

`TRUSTED_PROXIES` lists the addresses or networks of the proxy the app runs behind, separated by commas. Only it may
say who the visitor is in `X-Forwarded-For`; the app drops that header from everyone else, or anyone could pick an IP
and guess past the per-IP limits.

- The default is loopback only (`127.0.0.1,::1`), for a proxy on the same machine.
- A proxy in Docker: its network, such as `172.23.0.0/16`, never a whole range like `172.16.0.0/12`.
- `*` trusts whichever proxy calls the app. That fits only when nothing else can reach the app.
- An entry that is neither an address nor a network stops the app at start, with a message. Empty means the default:
  there is no "trust nobody", since behind a proxy every visitor would then share its IP, and with it the per-IP limit.

## Sign-in limits

Per address and IP, 5 attempts a minute; per address across all IPs, 20 an hour.

A browser that once signed in completely (with the second factor where it is on), or set its password through a mail
link, gets a device cookie (`known_device`) and counts on its own: 5 a minute and 20 an hour per device, from any IP.
Whoever floods someone's account with wrong passwords, even from that person's IP (an office, a shared Wi-Fi), so only
locks out new devices, never the person's own. The cookie lasts 400 days, but only for the password it was made
with: after a password change, every device is new again. A stolen cookie gives a thief no more attempts than a new
device.

## Caching

The app's pages go out with `Cache-Control: no-store`: they carry personal data or secrets shown once (a new MCP
token, recovery codes, two-factor setup, a reset link). A proxy or CDN in front must not keep them. Static files under
`/build` stay cacheable.

## Security headers

They come from `laravel-rust-security-headers` (`src/http/security_headers.rs`): a Content Security Policy with a new
nonce per request for scripts and styles, without `'unsafe-inline'`, and HSTS, referrer, permissions, opener and
resource policies.

- HSTS goes out over HTTPS only: behind a proxy only when `TRUSTED_PROXIES` names it, and never in `local`.
- Browsers report violations to `POST /csp-reports`; they appear as warnings in the log.
- `CSP_REPORT_ONLY=true` reports without blocking, to try a changed policy before enforcing it.
- Sonner's stylesheet is allowed by its hash. If a Sonner update changes it, `sonner-csp.test.ts` fails.

## Deploying to a server

[`deploy/README.md`](../deploy/README.md) runs the app on a Hetzner Cloud server with Ubuntu, behind Caddy, next to
other apps of this kind: setting up, building and deploying a release, going back, backups and restoring. A simulation
in Docker (`deploy/simulation/prove.sh`) proves every step without a server.

## Console commands in production

Console commands (`laravel …` or `cargo run -- …`) start the whole app, the sign-in package included. Outside `local`
and `testing` it refuses the `memory` cache, since reset links and limits would then hold in one process only: in
production set `CACHE_STORE=database` (or `redis`). A command that only writes or checks files, such as
`wayfinder:generate --check` in CI, runs with `APP_ENV=testing`.

## Moving an existing installation to the sign-in package

Once, at the first deploy with `laravel-rust-authentication`; tell the users beforehand:

- Everyone signs in once more; remembered browsers and old sessions no longer count.
- Super admins and those who manage users without a second factor set it up first. Until then they reach only its
  setup, password confirmation and sign-out, never a dead end.
- Reset links sent before (`/reset-password/{token}`, valid at most 60 minutes) and confirmation links of unconfirmed
  registrations (`/register/{user}/confirmation`) lead nowhere. Whoever just asked for one asks again. Accounts left
  unconfirmed that way stay locked until the daily `prune-unconfirmed-accounts` deletes them after 7 days; this only
  concerns installations with open registration.

## Developer tools switch (laravel-rust-devtools 0.5)

The switch on the modules page (Super admin → Modules → Developer tools) now turns the developer tools off for
everyone, on the application's machine and behind a proxy there too; before, it only hid them from super admins
elsewhere. Its stored value keeps its name, `devtools`, and is kept:

- Where it stood off, the developer tools are off after the update, local development included. A super admin switches
  them on again there, in the browser or with the MCP tool `devtools_switch`.
- Where it was never switched, they are on, as the package's default.
