# Running the app on a server of your own

This recipe puts the app on a small Hetzner Cloud server with Ubuntu 26.04 LTS, behind Caddy. The same server takes more
apps of this kind, each on its own (section 2b). The recipe covers setting up, deploying, HTTPS, migrations, the queue
and the scheduler, backups, logs, updates and going back to the previous version. Every step is checked in a throwaway
copy of the server (`simulation/prove.sh`, see below).

The examples call the app `myapp` at `app.example.com`; use your own names.

## What the server looks like

```
Internet ──443──▶ Caddy (TLS, Let's Encrypt) ──▶ 127.0.0.1:8000  myapp-web      (service)
                                                                myapp-queue    (service)
                                                                myapp-schedule (timer, every minute)
                                                                        │ Unix socket
                                                                   PostgreSQL 18
myapp-backup (timer, at night) ── restic ──▶ Hetzner Storage Box
```

Every further app gets the same again under its own name: its own services, port, database, folder under `/srv` and
backup. Caddy and PostgreSQL are shared.

| Where | What |
|---|---|
| `/srv/myapp/releases/<commit>/` | one version: the program, `public/`, `resources/views/`, `lang/` |
| `/srv/myapp/current` | points to the running version |
| `/srv/myapp/previous` | points to the version before it, for going back |
| `/srv/myapp/shared/.env` | this server's settings, linked into every version |
| `/srv/myapp/shared/storage/` | what the app writes (avatars), linked into every version |
| `/srv/myapp/incoming/` | where the user `deploy-myapp` uploads new versions |
| `/etc/systemd/system/apps.slice` | the memory all apps of the server share; it belongs to the server, not to an app |
| `/etc/myapp/` | the program's name, the app's port and domain (`app.env`), the backup (`backup.env`) |

Nothing is built on the server. A version is a finished package: the program, with the migrations built in, and the
built assets. So the server runs no Rust, no Node and no PHP.

Two users per app:

- `myapp` runs the app. It has no shell and may write only to `shared/storage`. It signs in to the database over the
  Unix socket, so there is no database password. It gets into no other app's database and sees no other app's files.
- `deploy-myapp` may do exactly three things with its SSH key: upload a package, deploy it and go back to the
  previous version. The key runs only `myapp-ssh` (`command=` in `authorized_keys`): no shell, no `scp`; key and home
  folder belong to root. Of all that, only `myapp-deploy` and `myapp-rollback` run as root. For another app it may do
  nothing.

The database and its user take the app's name with underscores for dashes (`my-app` → `my_app`).

## 1. Order the server (Hetzner Console, by hand)

1. **Server:** Cloud → Add server, type CX22 (2 vCPU, 4 GB), image **Ubuntu 26.04**, any location. Add your SSH key
   for root.
2. Turn on **Backups** for the server (7 daily images of the whole machine, +20 % on the price). That is the coarse way
   back, next to the backups of step 6.
3. Create a **Firewall** (Cloud → Firewalls) and assign it to the server. Incoming only TCP 22, TCP 80, TCP 443 and
   UDP 443 (HTTP/3). On the server, `ufw` blocks the same again.
4. **DNS:** an A and an AAAA record of the domain to the server's addresses. Caddy fetches the certificate only once
   the domain points to the server.

## 2. Set up

From your own machine, in the repository:

```sh
scp -r deploy root@SERVER:/root/
ssh root@SERVER
```

On the server:

```sh
cd /root/deploy
ACME_EMAIL=ops@example.com ADMIN_USER=you TIMEZONE=Europe/Berlin ./setup-server.sh
APP_NAME=myapp APP_DOMAIN=app.example.com APP_PORT=8000 \
DEPLOY_KEY="ssh-ed25519 AAAA… ci@example" \
    ./add-app.sh
```

`setup-server.sh` sets the server up, once per machine:

- `ADMIN_USER` is your own login with `sudo`. It gets root's first SSH key, or the one in `ADMIN_KEY`. It is needed
  because the script turns off signing in as root over SSH.
- `TIMEZONE` sets the server's clock. The backup (03:15 to 03:30) and the restart after updates (04:00) follow it.
  Without it the clock stays on UTC, the default of Hetzner's image.
- The script installs PostgreSQL, Caddy (from Caddy's official repository), restic and the automatic security updates,
  removes snapd, turns on the firewall and turns off SSH sign-in as root, with a password and with X11 forwarding.
  An SSH connection whose other end is gone (a CI runner that died mid-upload, say) is dropped by sshd after two
  minutes; until then it would hold its app's upload lock.

`add-app.sh` sets one app up:

- `APP_NAME` is its name on the server: lower case letters, digits and dashes, at most 24 characters. It names the
  paths, services and commands (`myapp-deploy`), the system user and the database, and the deploy login
  (`deploy-myapp`). The script refuses names the server uses itself: an existing user or folder in `/etc`
  (`postgres`, `ssl`) and reserved ones such as `caddy` or `root`.
- `APP_PORT` is the port the app listens on, locally only. Every app has its own.
- `DEPLOY_KEY` is the public key that uploads this app's versions later, best one of its own, for the machine or CI job
  that deploys. Running the script again with a new key replaces it.
- `APP_BINARY` (optional) is the program's name in the package. It defaults to `APP_NAME`, the name the package is
  built under (section 3); a second installation of the same packages under another name sets it.

The script first checks the app's Caddy site and refuses a port or a domain another app already has. Then it creates
the users, the database, the folders, the `.env` and the services. Run a second time, neither script changes what is
already right, so they also bring an older server up to the recipe.

**Keep the root session open** and check in a second terminal that your login works: `ssh you@SERVER sudo true`.
Only then close the root session. From now on you sign in as `ADMIN_USER`, not as root, and the commands below with
`sudo` run under that login. Whoever holds this login's key is root (`sudo` without a password, because the login has
none).

Then fill in the mail settings (`MAIL_HOST`, `MAIL_USERNAME`, `MAIL_PASSWORD`, `MAIL_FROM_ADDRESS`) and the app's
`APP_NAME`: `sudoedit /srv/myapp/shared/.env`. After every later change to the `.env`, restart the app:
`sudo systemctl restart myapp-web myapp-queue`. `add-app.sh` generated the `APP_KEY`. **Copy it into your password
manager:** without it, the two-factor secrets and all sessions of a restored backup can't be read.

An upload waits in `/tmp` until the app has it whole, and on Ubuntu 26.04 `/tmp` lies in memory. It counts towards the
web server's limit (`MemoryMax`), so too many large uploads at once restart the web server. On a small server, lower
how many connections it takes at a time: `SERVER_MAX_CONNECTIONS` in the `.env`, 8192 by default.

Leave `APP_DEBUG=false`: with `true` the app refuses to start outside `local` and `testing`, as it would show every
visitor the details of a failing request. The same goes for an `APP_KEY` that doesn't work.

## 2b. Another app on the same server

Point the new domain's DNS to the server, then from your own machine:

```sh
scp -r deploy you@SERVER:
ssh you@SERVER
cd deploy
sudo env APP_NAME=second-app APP_DOMAIN=second.example.com APP_PORT=8001 DEPLOY_KEY="ssh-ed25519 AAAA… ci@example" \
    ./add-app.sh
```

Everything else as for the first app, under its name: mail settings and `APP_NAME` in `/srv/second-app/shared/.env`,
versions built with `deploy/build-release.sh second-app` and rolled out with `ssh deploy-second-app@SERVER upload …`
and `… deploy …`, a `backup.env` of its own in `/etc/second-app/`.

`add-app.sh`, deploying, going back and restoring one app don't stop the other: Caddy takes a new site with a reload,
not a restart. Even a reload can drop a request that arrives at the very moment of the switch, so both scripts ask
Caddy to compare: it reloads only when the configuration differs from the one it runs, and a run of `add-app.sh` or
`setup-server.sh` that changes nothing leaves it alone. One app's deploy login can neither lock the other nor fill
its disk: its incoming folder keeps only the package on its way and its checksum, at most 256 MiB, and only one upload
runs at a time. The simulation proves this with two apps. If `add-app.sh` stops halfway, it takes a new Caddy site out
again; a second run sets up the rest, and Caddy takes a changed site the stopped run left behind.

## 2c. An app with tenants

A build with the feature `tenancy` (docs/development.md, "A build with tenants") serves tenants: each at a subdomain
of its domain, such as `acme.example.com` under `example.com`, and at a domain of its own once its DNS proves it.
Point the domain and a wildcard record (`*.example.com`) to the server, then:

```sh
sudo env APP_NAME=tenants APP_DOMAIN=example.com APP_PORT=8002 DEPLOY_KEY="ssh-ed25519 AAAA… ci@example" \
    ./add-app.sh --tenancy
```

What `--tenancy` adds to an app's setup:

| What | So |
|---|---|
| Caddy answers every host no other app takes for this app, and fetches its certificate at the first handshake (`deploy/tenancy.caddy`) | A tenant's subdomain or proven domain works without touching the server. Before each certificate, Caddy asks the app on its own port whether the host is a tenant's (`deploy/tenancy-options.caddy`): a name no tenant has gets no certificate, so no one can make the server fetch certificates for names of their choosing. From outside, that question gets a 404 from Caddy, and the app answers it only from its own machine. The 421 for foreign hosts (`deploy/fallback.caddy`) goes: this app takes them. |
| A role `<user>__provisioner`, `LOGIN CREATEDB CREATEROLE`, no superuser; its URL with a new password in `/etc/<app>/provision.env`, which only root reads, `sudo <app>-tenants`, which hands it to the commands that make and delete a tenant, and `<app>-tenants-provision`, the worker that makes and deletes them for the console | It makes each tenant's database and role, which owns that database alone. With `CREATEROLE` it could also open every tenant's database, so nothing else gets it: not the app's `.env`, which every process of the app reads, no other service, not a tenant's process, which refuses to start if it sees it. A process that holds it makes itself not dumpable, so no other process of the app's user, nor a child of its own, reads it from `/proc`. Each service runs in a PID namespace of its own (`PrivatePIDs`), so a tenant's process can't read the environment of the command making a tenant either, though both run as the app's user. |
| `postgres` and `template1` closed to every role but their owners; no temporary tables in the app's own database for others | A tenant's role reaches its own database and nothing else. |
| One line in `pg_hba.conf` before the peer lines: the app's databases and roles named `<user>_…` sign in with their password | The tenants' roles and the provisioner run as the app's system user, so peer can't tell them apart. Every other role keeps peer. |
| `<app>-tenants-work` and `<app>-tenants-schedule` | A queue worker for each tenant with jobs due, and each tenant's scheduler once a minute. The app's own scheduler checks the customers' domains. |
| `<app>-tenants-provision` | `queue:work --queue tenancy` on the central database, with the provisioning connection: the jobs that make, delete and discard tenants, which the console queues. `<app>-queue` works the queue `default` and never this one; a tenant's jobs lie in the tenant's database, which only its own worker reads. |
| `deploy` runs `tenants:migrate` after the app's own migrations, and restarts the three services with the others | Every tenant's database gets the new tables with the release. |

A request over plain HTTP for a host no other app takes gets a `308` to HTTPS, where a host no tenant has gets no
certificate. Its database URL reaches PostgreSQL over the Unix socket, as every app's does; the tenants' connections
go the same way, with their passwords.

One app with tenants per server: it takes every other host. `add-app.sh` refuses a second one, and any app whose user
starts like the tenants' names (`tenants-shop` beside `tenants`, as a tenant `shop` would be `tenants_shop`).

Build its releases with `RELEASE_FEATURES=tenancy deploy/build-release.sh tenants`. A tenant comes with
`sudo tenants-tenants create acme --name Acme --admin boss@acme.example`, and goes, while it is left half made, with
`sudo tenants-tenants discard acme`; the link to the first password goes out by mail, at the tenant's host. Its other
commands run as in "The first super admin", without the provisioning connection. A suspended tenant goes for good with
`sudo tenants-tenants delete acme`, after its slug is typed again: its database is dumped into
`/srv/tenants/shared/storage/app/tenants/deleted/` first, then dropped with its role. The super admins do the same
on the console's pages (Super admin → Tenants) or through MCP, where `<app>-tenants-provision` runs the work. A
customer's domain: `tenants:domains:add acme shop.example.org` names a TXT record; once it shows,
`tenants:domains:check` (or the scheduler, within minutes) proves it, and `tenants:domains:primary shop.example.org`
makes every other host of the tenant lead there.

Connections: each busy tenant holds up to three for its requests, plus one for each worker and scheduler; with 30
busy tenants that is about PostgreSQL's default `max_connections` of 100. Raise it before that.

Backups: the nightly backup takes the app's database and then every tenant's database there is now, without a change
to its settings, in the same restic run. Each dump is consistent in itself; they are taken one after another, not at
one moment across all databases. A tenant's data lies only in its own database, so that is enough. What a tenant set
for its database, such as `role`, `default_transaction_read_only` or a library in `local_preload_libraries` that isn't
there, doesn't hold for the dump. Should one tenant's dump fail all the same, the others still go into the repository,
and the backup fails at the end with that tenant's name (`journalctl -u tenants-backup`); its database is then not in
that night's snapshot. The tenants' roles
go along with their password verifiers, read after the databases, so that a new server gets them back: written for
root alone, only into the encrypted repository, and deleted right after, also when the backup fails. The backup also
holds the app's `.env` with its `APP_KEY`, as for every app; `provision.env` it leaves out, and `add-app.sh --tenancy`
on a new server gives the provisioner a new password.

`sudo tenants-restore latest` brings back the app's database and every tenant's from one snapshot. It first makes sure
that the snapshot or the server has the role of each database it holds, and restores nothing otherwise; it makes a
dropped database or role anew, and closes each tenant's database to every other role, one made by hand too. What was
there before it keeps in `/var/backups/tenants/before-restore-<time>/`, one dump a database, to look into or bring back
by hand with `pg_restore`: the script restores only from a snapshot. A database of the pattern `<user>_…` that no tenant
of the restored app names, made after the snapshot or while the backup ran, it keeps with its content and lists by name;
the next backup takes it along until it is dropped by hand. So does a tenant's database whose dump failed at the backup.
Their content stays; their settings it sets back as they were made, as for every tenant's database (below). One tenant
alone can't be restored yet (Still open).

A dump holds its database's code, functions in a `CHECK` for one, which runs while it loads. Loaded by `postgres` it
runs as the superuser, and `SET ROLE` or `SET SESSION AUTHORIZATION` is no wall, as the code can reset either. So the
app's dump loads as the app's role, and each tenant's signed in as a role made for that tenant and that run alone,
`tenants__restore`, which may act as the tenant and nothing more. Its random password is only in the script's memory
and psql's environment, and the server gets only its SCRAM verifier, so no log of the server holds it. The role is
dropped right after the load; what the tenant's code made as it goes to the tenant. A role of that name the script
didn't make stops the restore before anything changes. The names of the tenants it reads as the app, not as
`postgres`. By hand, load a tenant's dump the same way: signed in as the tenant's role, or as a role that is a member
of it, never as `postgres`.

A tenant owns its database, and its code may limit it to no connections, take its own `CONNECT` away or set `role`,
`default_transaction_read_only` or `local_preload_libraries` for it while its dump loads. None of that stops the
restore: it drops its role all the same, and before it reads or loads a tenant's database it sets it back as it was
made, without such settings, which a dump doesn't carry either. What the code sets for its database while it loads
stays on the restored database, for that tenant alone, until the next restore sets it back. A dump that fails as it
loads, as when the tenant's code raises an error, leaves that tenant's database as it was, in one transaction. The
other tenants and the files still come back, as a backup goes on past a dump that fails; at the end the restore names
the tenants it couldn't load and fails. Where the cause is in the snapshot, restoring it again doesn't help: load the
tenant's dump from an older one by hand, or leave the tenant as it is.

Killed with `kill -9` while it loads, the script leaves the app stopped, its working folder
`/var/tmp/tenants-restore.…` with the decrypted snapshot (the dumps, the tenants' password verifiers, the `.env` with
the `APP_KEY`; root's alone), and its role, still a member of that tenant. The next restore removes the folder and
drops the role. Without one, start the app again with `systemctl start tenants-web tenants-queue
tenants-schedule.timer tenants-tenants-work tenants-tenants-schedule tenants-tenants-provision` and remove the folder
by hand. The role signs in for no longer than the hour it was made for and with no more than the tenant's rights: with
the script's password, which went with it, or with one the tenant's code set for it while it loaded.

## What Ubuntu 26.04 does differently

| What | So |
|---|---|
| `sudo` is sudo-rs, written in Rust | Kept. `visudo` checks the recipe's rules (fixed commands, `NOPASSWD`) before they go in, and the simulation proves them with sudo-rs. |
| `install`, `mv`, `ln` and the like are the Rust coreutils (uutils) | The scripts use only what both versions do alike. The simulation runs with uutils. |
| sshd starts through `ssh.socket` | The script checks the configuration with `sshd -t` and reloads a running sshd; new connections take it anyway. |
| snapd comes preinstalled | Removed and kept out with an apt pin: nothing here comes as a snap, and a second update path with a service of its own would only be attack surface. |
| AppArmor is on | Stays on. The apps' real protection is their systemd sandbox. `sudo aa-status` on the real server shows which profiles apply; in the simulation (a container) AppArmor doesn't run. |

## 3. Build a version (on your machine or in a CI job of your own)

It takes Linux with Docker, git, `objdump` (binutils), zstd and sha256sum.

```sh
deploy/build-release.sh myapp
```

The script builds the current commit in Docker: the program on Debian 12 with the Rust of `.github/rust-version`, the
assets with Node 24. The result is `dist/myapp-<commit>.tar.zst` with its checksum; the package Cargo.toml names is
called `myapp` in it.

It builds on Debian 12 because its glibc (2.36) is older than Ubuntu 26.04's (2.43). A program built against a newer
glibc than the server's doesn't start there at all: it stops before writing a single log line. So the script checks
the highest glibc version the program asks for and refuses a package that wants more.

A working tree with changes is refused: a version is always a commit. The app is compiled anew for each version, an
older commit's too; only its dependencies come out of the cache.

The program carries its commit and names it, with the version of Laravel for Rust, on the server:

```sh
cd /srv/myapp/current && sudo -u myapp ./myapp about
```

The script asks the program and refuses one that doesn't name its commit. Only the console says it, not the web: it
would tell every visitor which version runs.

## 4. Deploy

```sh
NAME=myapp-1a2b3c4d5e6f.tar.zst
ssh deploy-myapp@SERVER upload $NAME < dist/$NAME
ssh deploy-myapp@SERVER upload $NAME.sha256 < dist/$NAME.sha256
ssh deploy-myapp@SERVER deploy $NAME
```

`myapp-deploy` does, in this order:

1. copy the package into a folder for root only and check the checksum there. It is read with the rights of
   `deploy-myapp` and at most 256 MiB: a link to someone else's file or to `/dev/zero` gets nowhere,
2. refuse a package that holds anything but files and folders,
3. unpack it into `releases/<commit>/` and link `.env` and `storage`,
4. **start it once on trial** (`myapp list`): if the program doesn't fit the server, the deploy ends here,
5. back the database up to `/var/backups/myapp/before-<commit>.dump` (the last three are kept),
6. **migrate the database** (`migrate --force`) with the new program,
7. switch `current` and point `previous` to the old version,
8. restart the web server and the queue worker. The scheduler takes the new version from the next minute on; on the
   first deploy this step also starts it, because `add-app.sh` only enables it: before the first version it would
   have nothing to run,
9. wait for `/up`,
10. delete old versions but the last five.

If one of steps 1 to 6 fails, `current` stays as it was and the running version keeps working. A deploy, a rollback and
a restore never run at once: the second one is refused. The command refuses to deploy the running version again.

While the app restarts, Caddy holds requests for up to 20 seconds (`lb_try_duration`) instead of answering 502, and
the app still finishes running requests after `SIGTERM`. In the simulation and on a real server no request went
unanswered during a deploy.

### The first super admin

After the first deploy there is no user yet. `users:create` creates the first super admin and shows the link to choose
a password with (valid for an hour). The command works only while there is no active super admin; every other account
is made in the browser after that:

```sh
ssh you@SERVER
cd /srv/myapp/current && sudo -u myapp ./myapp users:create you@example.com --name "Your Name"
```

Open the link in the browser, set the password and sign in. First of all, the app asks for the second factor
(authenticator app or passkey), as it does of everyone who manages others. Another super admin is made from an
existing account with `./myapp super-admin other@example.com`.

## 5. Back to the previous version

```sh
ssh deploy-myapp@SERVER rollback
```

The command switches `current` back to `previous` and restarts. A second call goes forward again.

**Migrations run forward only.** The old version runs on the newer database as long as the newer migrations only added
something: tables, columns that may be empty, indexes. If a migration renamed or removed something, the database has
to go back too. For that there is the state the deploy saved before migrating:

```sh
sudo myapp-restore /var/backups/myapp/before-<commit>.dump
```

`<commit>` is the version that migrated, the one you are going back from. What was written to the database since the
deploy is lost; the command keeps the present state next to it first.

## 6. Backups

The backup runs every night between 03:15 and 03:30 (the timer spreads the start, so several apps don't back up at
once):

- the database as a `pg_dump`,
- `shared/storage` with the avatars,
- `shared/.env` with `APP_KEY` and the credentials.

The backups go to a Hetzner Storage Box with restic, encrypted. Kept are 7 daily, 4 weekly and 12 monthly states.
After every run, `restic check` checks the repository and reads 1 % of the data. On Sundays, `restic prune` cleans up
and checks everything.

Each app backs up on its own, with its own password, into a repository of its own; they share the Storage Box and its
key. To set it up, once per server (steps 1 and 2) and per app (from step 3):

1. In the Hetzner Console, create a Storage Box, turn on **SSH access** and create a sub-account for this server. It
   is called something like `uXXXXXX-sub1`, its host `uXXXXXX-sub1.your-storagebox.de`; below it is `uXXXXXX`.
   Turn on the Storage Box's **automatic snapshots** (daily, 7 of them). Whoever is root on the server can delete the
   backups over SFTP; the Storage Box's snapshots are out of reach from there.
2. On the server as root (`sudo -i`), create a key and register it with the Storage Box:

   ```sh
   ssh-keygen -t ed25519 -N "" -f /root/.ssh/storagebox
   cat /root/.ssh/storagebox.pub | ssh -p 23 uXXXXXX@uXXXXXX.your-storagebox.de install-ssh-key
   printf 'Host storagebox\n    HostName uXXXXXX.your-storagebox.de\n    Port 23\n    User uXXXXXX\n    IdentityFile /root/.ssh/storagebox\n' >> /root/.ssh/config
   ```

3. Set the password and the target, create the repository and turn the timer on:

   ```sh
   openssl rand -base64 32 > /etc/myapp/restic-password
   chmod 600 /etc/myapp/restic-password
   printf 'RESTIC_REPOSITORY=sftp:storagebox:myapp\nRESTIC_PASSWORD_FILE=/etc/myapp/restic-password\n' \
       > /etc/myapp/backup.env
   chmod 600 /etc/myapp/backup.env
   (set -a; . /etc/myapp/backup.env; restic init)
   systemctl enable --now myapp-backup.timer
   ```

4. **Put the restic password into your password manager.** Without it, the backup is worthless once the server is
   gone.
5. Back up once by hand and look at the result: `sudo myapp-backup`.

**Only to try it out, without a Storage Box:** leave out steps 1 and 2 and take a folder as the target in step 3,
`RESTIC_REPOSITORY=/var/backups/myapp/restic-test`; the backup service may write only under `/var/backups/<app>`.
**This is no backup:** it sits on the same disk and goes down with the server. It only shows that backing up and
restoring (section 7) work on this server. For real use, point `backup.env` to the Storage Box afterwards and run
`restic init` there.

A failed backup shows in the journal and in `systemctl --failed`; nothing reports it yet. See "Still open" at the end.

A backup whose restore was never tried isn't one. Go through section 7 once a quarter, best on a fresh server.

## 7. Restore

```sh
sudo myapp-restore latest     # the latest state
sudo myapp-restore 4f2a9c1e   # a given one, from: sudo sh -c 'set -a; . /etc/myapp/backup.env; restic snapshots'
sudo myapp-restore /var/backups/myapp/before-<commit>.dump   # the database only, from before a deploy
```

Without one of these, or with `--help`, it only says so and changes nothing; an option it doesn't know it refuses.

While a deploy, a rollback or another restore of the app runs, the command refuses, as they do while it runs. It also
refuses while a backup runs, and says how to stop that one; a backup that starts during a restore waits for its end.

Before it changes anything, it reads each dump through once, while the app still runs. If one is damaged or cut off, or
if `/var/tmp` lacks the room, it says so and restores nothing. It needs twice the size of the largest database as SQL:
once for the file it loads, once for the database that grows beside it. A database with many indexes grows by more; if
the disk fills up then, the step fails as below.

Then it stops the app and keeps the present state next to it: a dump in `/var/backups/myapp/` and
`shared/storage.before-<time>`, so a restore can be undone too. Once all is well, delete both by hand: no deploy
does, and the nightly backup doesn't take them along. Then it empties the database and restores it in a single
transaction, then the files. At the end it starts the app and shows when the newest user was created (UTC). That tells
how old the content really is, whatever the snapshot's date.

**If a step fails**, or Ctrl-C, `kill` or a lost SSH connection ends the command, no database and no files are left
half restored, and the app starts again. First it ends what it had started, restic or a load, and waits for it, so
nothing goes on after the app started, and the decrypted snapshot doesn't come back once it was removed. Which databases
came back from the backup it asks each of them, not its own memory, so it is right also when it was ended at the moment
a load came to its end. The command says what it runs on:

- "Nothing was restored": everything is as it was before.
- "The restore failed halfway": what it names (the app's database, tenants' ones, the files) is from the backup, the
  rest is as it was. Remove the cause (`df -h`, or the error above that line) and run the restore again. Or put the
  app's database back with `sudo myapp-restore /var/backups/myapp/before-restore-<time>.dump`; the tenants' ones are in
  the folder of that name, to load by hand (2c). A repeated restore keeps a mix as "before", so the state from before
  the first one is in its dump, not in the newest.
- "The restore was ended while the app started": all of the backup is in place, and the app runs on it.
- "Tenants whose dump failed to load": everything else is from the backup; see 2c.

The `.env` from the backup lands as `shared/.env.restored-<time>` **next to** the running one: a new server has its
own `.env`. On a **new server**, take the `APP_KEY` from that file into the `.env` and restart
(`sudo systemctl restart myapp-web myapp-queue`); otherwise two-factor secrets and sessions can't be read.

A whole new server: steps 1, 2 and 6 (with the same restic password and the same Storage Box, without `restic init`),
deploy a version, then `myapp-restore latest`. Every further app the same, under its name.

## 8. Logs

Every service writes to the journal, which is capped at 1 GB and three months.

```sh
journalctl -u myapp-web -f            # the app's requests and errors
journalctl -u myapp-queue -f          # jobs, mails sent
journalctl -u myapp-schedule          # every scheduler run
journalctl -u myapp-backup            # the backups
journalctl -u caddy                   # access (JSON, with tokens, codes and secrets in URLs blanked) and certificates
systemctl list-timers 'myapp-*'       # when the scheduler and the backup ran last and run next
```

`https://DOMAIN/up` answers 200 while the app runs.

## 9. Updates

| What | How |
|---|---|
| Ubuntu security updates | automatic, `unattended-upgrades` (daily) |
| PostgreSQL minor, restic | security updates come automatically, the rest with `sudo apt upgrade` |
| Caddy | comes from Caddy's repository, which `unattended-upgrades` doesn't update: `sudo apt upgrade` once a month |
| Restart after a kernel update | automatic at 04:00 server time, only when an update asks for it (`/var/run/reboot-required`). Every app starts again by itself |
| the app | build a new version and deploy it (sections 3 and 4) |
| PostgreSQL major (18 → 19) | only with the next Ubuntu LTS, then `pg_upgradecluster` following Ubuntu's documentation, **back up first** |
| the recipe itself | copy `deploy/` to the server again, run `setup-server.sh` first, then `add-app.sh` for each app. `setup-server.sh` installs what is missing and upgrades nothing, Caddy neither: that is `sudo apt upgrade`. What changed in a service's settings, such as its memory limits, holds from its next start: deploy the app, or restart its services |

## 10. When something doesn't work

| Sign | Cause and way out |
|---|---|
| `myapp-deploy` ends at "does it start here?" | The package doesn't fit the server, mostly because of glibc. Build with `deploy/build-release.sh`, not with `cargo build` on your own machine. |
| The deploy ends at "migrating" | The migration failed; the old version keeps running. The error is in the deploy's output: fix the migration, build a new version. |
| `/up` doesn't answer after the deploy | `journalctl -u myapp-web -n 50`, then `myapp-rollback`. |
| Caddy fetches no certificate | DNS doesn't point to the server yet, or port 80 is closed in the Hetzner firewall. `journalctl -u caddy`. |
| Links in mails point to `http://` | Check `APP_URL` in the `.env`. |
| All visitors share one sign-in limit | A second proxy stands in front of Caddy (a load balancer, say). Its address belongs in `TRUSTED_PROXIES`, and Caddy needs `trusted_proxies`. |
| The backup fails | `journalctl -u myapp-backup`. Often the Storage Box is full or the SSH key is missing. |

## The simulation

`simulation/prove.sh` proves this recipe on your own machine, without a real server. It needs Docker and a clean
working tree.

```sh
deploy/simulation/prove.sh             # builds three versions, sets up, proves everything, cleans up
KEEP=1 deploy/simulation/prove.sh      # keeps the containers to look around
```

Each run's containers belong to a Compose project of its own, `deploy-sim-<pid>`, and its work folder (releases,
keys, the log `proof.log`) is a new folder under `$TMPDIR`, or `/tmp` without it, so two simulations on one machine
leave each other alone. To choose them yourself, set `COMPOSE_PROJECT_NAME` and `SIM_WORK`; a run kept with `KEEP=1`
names both at the end.

Every simulation on a machine builds its releases in one cache, `~/.cache/myapp-release/simulation` (under
`$XDG_CACHE_HOME` if set, or wherever `RELEASE_CACHE` points), whichever checkout it runs from. Earlier versions of the
recipe kept one per checkout, `~/.cache/myapp-release/simulation-<hash>`, a few gigabytes each: nothing reads those any
more, so they may be deleted.

The simulation is five containers:

- `vps`: a fresh Ubuntu 26.04 with systemd, snapd, sudo-rs and unattended-upgrades like Hetzner's image, set up with
  `setup-server.sh` and two apps from `add-app.sh`: `myapp` and `second-app`, a second installation of the same
  version under another name, domain and port.
- `pebble`: Let's Encrypt's test ACME server. Caddy fetches its certificate from it the real way, over HTTP-01 on
  port 80.
- `storagebox`: an SFTP server in place of the Storage Box.
- `mailpit`: an SMTP server in place of a real mail server. It shows the queue worker really sent the mail.
- `client`: the machine that uploads and looks at the app.

It builds three versions:

- `v1` is the current commit.
- `v2` adds a trial migration.
- `broken` has a migration that fails.

It proves: HTTPS with all of the app's security headers; a restart after `kill -9`; the restart planned at 04:00 after
an update that asks for it (and none without), and both apps after it; the scheduler running from the first deploy on;
migrating on deploy; every request answered during a deploy; a failed deploy without consequences; queue and scheduler;
backup and a real restore including signing in; a restore without a snapshot named, which changes nothing; a cut-off
dump, a full disk and files that can't all be copied, none of which leaves half a database or half the files; a restore
stopped on the way, after which the app runs; a deploy that keeps the dumps of restores; going back; root and X11
forwarding refused over SSH; and the narrow
rights of the deploy logins: their key runs no command of its choice and copies nothing with `scp`. For the second app
also: it reads neither the `.env` nor the files nor the database of the first; its deploy login may do nothing to the
first, not even if it had a shell after all: neither hold its deploy lock nor have `/dev/zero` or someone else's files
read through links in its own incoming folder nor change what its key may do. Deploying, going back and restoring one
app run while the other answers without a single error. Adding an app reloads Caddy, whose process stays the same;
running `add-app.sh` or `setup-server.sh` again, with nothing to change, leaves Caddy alone, and the other app answers
without an error meanwhile. `add-app.sh` refuses a domain or port taken twice, an invalid or taken name, a server
without the apps' shared memory limit (`apps.slice`, which `setup-server.sh` installs) and a Caddy site Caddy doesn't
read, and then leaves nothing of the app behind; if it stops later, the new Caddy site goes again. Caddy's admin API has
no port, and only root reaches its socket. When the apps together reach their memory limit, the worker that takes too
much, the largest there, ends and starts again; now and then the kernel ends a neighbour in the same slice with it,
which starts again too, and every service in the slice runs afterwards. PostgreSQL and Caddy, outside the slice, keep
running, and both apps answer. A host no app serves gets 421 over HTTP and over an app's TLS connection, as does one
app's host over the other's, and a name no app has gets no TLS handshake. The log is in `$SIM_WORK/proof.log`.

Only in the simulation, unlike on the server:

- Pebble's CA is installed in the system.
- `ACME_CA` points to Pebble.
- Mails go to Mailpit.
- The Storage Box listens on port 2222.
- The restart planned for 04:00 is canceled and done at once (restarting the container) instead of waiting for 04:00.

The `vps` container runs privileged, so systemd and the services' sandbox work in it.

## Decisions and their reasons

There is no server policy of its own. The recipe follows common practice and names the reason and the source for every
decision: the German BSI IT-Grundschutz (modules SYS.1.3 "Linux servers", CON.3 "Backups", OPS.1.1.3 "Patch and change
management") and the documentation of each tool.

| Decision | Reason | Source |
|---|---|---|
| Ubuntu 26.04 LTS | Five years of security updates, PostgreSQL 18 and restic as packages, Caddy from its repository. snapd is removed. | ubuntu.com/about/release-cycle |
| Several apps per server, each with its own user, database and deploy login | One server carries several small apps. They are kept apart by Unix users, database rights and the systemd sandbox rather than containers: the apps are single programs, an orchestrator would only add parts. A leaked CI key hits one app only. | BSI SYS.1.3, OWASP Least Privilege |
| Built on Debian 12 | The older glibc runs on every newer server, not the other way round. The build script checks it. | glibc backward compatibility, `objdump -T` |
| PostgreSQL on the same server, signed in over the Unix socket (peer) | One machine is enough for a small server. Peer authentication needs no password that could lie around and leak, and the database can't be reached from outside. | PostgreSQL docs "Peer Authentication", BSI SYS.1.3 |
| Caddy from the official repository, certificates over HTTP-01 | Fetches and renews Let's Encrypt certificates itself, speaks HTTP/2 and HTTP/3. There is no Certbot cron to forget. | caddyserver.com/docs/install, …/automatic-https |
| Caddy's admin API only on a Unix socket in `/run/caddy` (folder 0700, socket 0600, both Caddy's user's) | A new app joins with a reload of Caddy without the others losing a request: on a real server, a restart left every app unreachable for some 5 seconds, while a reload cost at most a request arriving at the very moment of the switch. Runs that change nothing don't reload at all: `caddy reload` without `--force` compares with the configuration Caddy runs, where `systemctl reload caddy` would force it. On a port the API would be open to every local user, who could reroute traffic with it; only Caddy and root reach the socket. | caddyserver.com/docs/caddyfile/options#admin, caddyserver.com/docs/command-line#caddy-reload, systemd.exec(5) `RuntimeDirectory` |
| Caddy answers 421 for a host no app serves, and for one app's host over another's TLS connection | Without a site for it, Caddy answered such a request with an empty 200, which looks like a working page to monitors and scanners. 421 Misdirected Request says the request reached a server that doesn't answer for that host, and a client may retry over a connection of its own. A name no app has gets no certificate and fails at the TLS handshake. `default_sni` stays off: a client without SNI would get an app's certificate. | RFC 9110 §7.4 and §15.5.20, caddyserver.com/docs/caddyfile/options#strict-sni-host, …/caddyfile/concepts#addresses |
| Caddy answers 414 for a path of more than 2048 characters | No route of the app is that long. The file system refuses a name past 4096 characters, which the app's file server answered with an empty 500: a client learns nothing from that, and a monitor counts it as an error of the app. 414 URI Too Long says what is wrong; 2048 is the longest URL browsers and proxies were long counted on. | RFC 9110 §15.5.15 |
| Security headers come from the app, not from Caddy | One place for CSP with nonce, HSTS and the rest, the same in development and production, with tests in the app. | OWASP Secure Headers Project |
| Tokens and search terms blanked in the access log, in the URI and in every header that repeats it | Reset links and signed links are credentials, and a search may name a person: neither belongs in logs. The URL comes back in Location, and for Inertia's visits in X-Inertia-Location (after each deploy, in full) and X-Inertia-Redirect (a link with a fragment), so one snippet per app blanks all of them alike; Referer is dropped. So are the session's CSRF token in X-XSRF-TOKEN and X-CSRF-TOKEN, which Caddy doesn't leave out itself as it does Cookie and Authorization, and the `state` of a sign-in through another site, bound to the session that started it. | OWASP Logging Cheat Sheet, inertiajs.com/the-protocol |
| systemd services with a sandbox (`hardening.conf`) | Least privilege: the app may write only to `storage`, can't gain new rights and can't run anything it wrote itself. `systemd-analyze security` gives 1.2. | systemd.exec(5), BSI SYS.1.3 |
| Each service at most half the memory (`MemoryHigh=40%`, `MemoryMax=50%` in `hardening.conf`), all apps together at most 70 % (`apps.slice`) | A service that runs away, say the web server under many uploads at once, is slowed and then restarted on its own, instead of the kernel's OOM killer picking PostgreSQL or another app. Two services at their limit would still fill the machine, so the apps share one more: at it, the kernel ends the largest process among the apps, now and then a neighbour with it, and systemd starts each again, while PostgreSQL, Caddy and the system, outside the slice, keep 30 %, over 1 GB on the 4 GB server. Shares fit every server size. | systemd.resource-control(5), systemd.slice(5), OWASP File Upload Cheat Sheet |
| New versions as finished packages, switched with a symlink, `previous` for going back | No compiler runs on the server. Switching is atomic, going back takes seconds. The database is backed up before every migration. | BSI OPS.1.1.3 (fallback for changes) |
| SSH with keys only, no root, no X11 forwarding, an admin login of your own | No password can be guessed. Root is never reachable directly, and every login belongs to a person. Nothing on the server draws windows, so X11 forwarding would only be one more channel. | BSI SYS.1.3, CIS Ubuntu Linux Benchmark (SSH) |
| Admin `sudo` without a password | The login has no password, only the key. Whoever has the key is root: guard it like the root password, with a passphrase. | Deliberate trade-off, BSI SYS.1.3 |
| `deploy-<app>` with `restrict,command=` and exactly two commands through sudo | Whoever holds the key, such as your CI, can upload, deploy and roll back this one app and nothing else: the key starts only `<app>-ssh`, no shell, no `scp`, no forwarding, no terminal. Uploads go through standard input with a size limit, and a crafted package is refused. Which app a command means is in its name, not in an argument. | sshd(8) `restrict`, sudoers(5), OWASP Least Privilege |
| `ufw` next to the Hetzner firewall | Two layers: if the cloud firewall drops away, say through a server assigned wrongly, the one on the server still protects it. | BSI SYS.1.3, CIS Ubuntu Linux Benchmark (host firewall) |
| No VPN (Netbird or the like) in front of SSH | With key sign-in and no root, SSH on 22 is common practice. A VPN would be one more dependency when deploying from a CI. It can be added later without changing the recipe. | Trade-off |
| `unattended-upgrades` for security updates only | Security holes close without anyone acting. Bigger changes stay a deliberate decision. | Ubuntu Server Guide "Automatic updates", BSI OPS.1.1.3 |
| Restart after kernel updates at night, automatically, only when needed | A patched kernel takes effect only after a restart, and nobody has to remember it. 04:00 is after the backup, the apps start again by themselves, and the simulation proves both. | Ubuntu Server Guide "Automatic updates" (`Automatic-Reboot-Time`), BSI OPS.1.1.3 |
| restic to a Storage Box, plus the Storage Box's snapshots and Hetzner backups | Three independent ways back: encrypted, versioned backups off the server, snapshots that can't be deleted from the server, and an image of the whole machine. The restore is tried. | BSI CON.3 (3-2-1 rule, protecting backups, restore tests) |
| Kept 7 days / 4 weeks / 12 months | A mistake noticed only after weeks can still be undone, without the storage growing without end. | restic docs `forget`, BSI CON.3 |
| The journal instead of log files, 1 GB / 3 months | One place for every service, with a fixed limit. Three months are enough to look into an incident. | journald.conf(5), BSI OPS.1.1.5 |

### Still open

- A failed backup shows only in the journal. Where it should be reported, by mail or through a health report, is
  still open.
- An app with tenants (2c): a restore brings back all tenants at once, from one snapshot; one tenant alone, beside the
  others as they are, can't be restored yet. The dump `deploy` keeps before a release migrates is only of the app's
  own database, not of the tenants' that `tenants:migrate` changes after it.
