# Operations

What matters when the app runs in production. The values live in `.env.example`.

## Sessions

`SESSION_ENCRYPT=true`. Sessions live in the database (`SESSION_DRIVER=database`) and are readable there without it.
Between creating a new MCP token and showing it once, for example, the session holds it in plain text: anyone who can
read the `sessions` table, say through a backup, would otherwise have it.

The driver behind `database` is that of [`laravel-rust-session`](https://docs.rs/laravel-rust-session): requests of one
browser that overlap keep what each of them stored, so a toast isn't lost to a request in the background. A request
that changes nothing leaves the session as it is, encrypted with the key from before: after replacing `APP_KEY`, keep
the old one in `APP_PREVIOUS_KEYS` for a while.

## Behind a proxy

`TRUSTED_PROXIES` lists the addresses or networks of the proxy the app runs behind, separated by commas. Only it may
say who the visitor is in `X-Forwarded-For`; the app drops that header from everyone else, or anyone could pick an IP
and guess past the per-IP limits.

- The default is loopback only (`127.0.0.1,::1`), for a proxy on the same machine.
- A proxy in Docker: its network, such as `172.23.0.0/16`, never a whole range like `172.16.0.0/12`.
- `*` trusts whichever proxy calls the app. That fits only when nothing else can reach the app.
- An entry that is neither an address nor a network stops the app at start, with a message. Empty means the default:
  there is no "trust nobody", since behind a proxy every visitor would then share its IP, and with it the per-IP limit.

The proxy also says which host the visitor called, in `X-Forwarded-Host`, and that host goes into the addresses the app
makes. So the proxy must set that header itself or remove the one it gets, in nginx for example with
`proxy_set_header X-Forwarded-Host $host;`. One that passes the visitor's own along lets them choose the host; in
production only among `APP_URL`'s host and its subdomains, with tenants among theirs. For such a proxy set
`TRUST_FORWARDED_HOST=false`: then only the `Host` header counts, which the proxy has to hand on as the visitor sent
it, and of the forwarded headers only `X-Forwarded-For` and `X-Forwarded-Proto`. Caddy as `deploy/` sets it up sets
the header itself.

## Sign-in limits

Per address and IP, 5 attempts a minute; per address across all IPs, 20 an hour.

A browser that once signed in completely (with the second factor where it is on), or set its password through a mail
link, gets a device cookie (`authentication_device`) and counts on its own: 5 a minute and 20 an hour per device, from
any IP. Whoever floods someone's account with wrong passwords, even from that person's IP (an office, a shared Wi-Fi),
so only locks out new devices, never the person's own. The cookie lasts 400 days, but only for the password it was made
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
- `HSTS_MAX_AGE` (two years by default), `HSTS_INCLUDE_SUBDOMAINS` and `HSTS_PRELOAD` shape HSTS; preloading needs at
  least a year and the subdomains, or the app doesn't start.
- With `ASSET_URL`, set for `npm run build` and for the app, the pages load the built files from that address, such as a
  CDN's, and the policy allows its images and fonts. Leave it out otherwise: pages without their files stay blank.
- Sonner's stylesheet is allowed by its hash. If a Sonner update changes it, `sonner-csp.test.ts` fails.

## OAuth for agents

The OAuth server names itself by `APP_URL` (its issuer, RFC 8414): agents compare it with the address they reached,
so `APP_URL` must be the public HTTPS address, as the proxy serves it, not the app's own port. In a build with tenants,
each tenant's host is an issuer of its own, with `APP_URL`'s scheme: the proxy hands the app the host the agent reached.

Each address may send 30 requests a minute to the token and revocation endpoints, an IPv6 address by its /64. Agents
that run on a provider's servers, such as a chat assistant's connectors, reach the app from a few addresses for all
of its people; when they get `429`, raise the limit with `client_requests_per_minute` on the `OAuthServiceProvider`
in `src/app.rs`.

## Deploying to a server

[`deploy/README.md`](../deploy/README.md) runs the app on a Hetzner Cloud server with Ubuntu, behind Caddy, next to
other apps of this kind: setting up, building and deploying a release, going back, backups and restoring. A simulation
in Docker (`deploy/simulation/prove.sh`) checks every step without a server.

## Console commands in production

Console commands (`laravel …` or `cargo run -- …`) start the whole app, the sign-in package included. Outside `local`
and `testing` it refuses the `memory` cache, since reset links and limits would then hold in one process only: in
production set `CACHE_STORE=database` (or `redis`). A command that only writes or checks files, such as
`wayfinder:generate --check` in CI, runs with `APP_ENV=testing`.
