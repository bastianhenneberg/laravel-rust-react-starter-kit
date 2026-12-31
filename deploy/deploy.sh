#!/usr/bin/env bash
# Rolls out a release that the app's deploy user uploaded to /srv/<app>/incoming. Runs as root, through sudo:
#
#   sudo myapp-deploy myapp-<commit>.tar.zst
#
# Nothing the running version uses changes until the new one has started once and migrated the database; if either
# fails, `current` stays where it was.
set -euo pipefail

# Installed as /usr/local/sbin/<app>-deploy by add-app.sh: the name says which app, so no argument can point a sudo rule
# at another one.
app=${0##*/}
app=${app%-deploy}
[[ -f /etc/$app/app.env ]] || { echo "No app $app on this server (add-app.sh)." >&2; exit 1; }
# shellcheck source=/dev/null
source "/etc/$app/app.env"
user=${app//-/_}
root=/srv/$app
dumps=/var/backups/$app
name=$(basename -- "${1:?the uploaded release, such as $APP_BINARY-1a2b3c4d5e6f.tar.zst}")

if [[ ! $name =~ ^$APP_BINARY-[0-9a-f]{12}\.tar\.zst$ ]]; then
    echo "$name is no release of $APP_BINARY built by deploy/build-release.sh" >&2
    exit 1
fi
revision=${name#"$APP_BINARY"-}
revision=${revision%.tar.zst}
release=$root/releases/$revision

# In the app's own folder, which only root may write to, and readable by root alone: flock holds through a file that is
# only open for reading, so another app's deploy login could otherwise keep this app from deploying.
lock=$root/.deploy.lock
(umask 077 && : >> "$lock")
chmod 600 "$lock"
exec 9> "$lock"
flock -n 9 || { echo "Another deploy, rollback or restore is running." >&2; exit 1; }

if [[ $(readlink "$root/current" 2>/dev/null || true) == "releases/$revision" ]]; then
    echo "$revision is live already." >&2
    exit 1
fi

work=$(mktemp -d -p /var/tmp)
staging=$root/releases/.$revision.new
trap 'rm -rf -- "${work:?}" "${staging:?}"' EXIT

echo "== checking $name"
# The upload belongs to the deploy login, who could swap it after the check: from here on only root's copy is used.
# It is read with that login's rights, so a link to another app's files stays closed, and up to a limit, so a link to
# /dev/zero can't fill the disk the other apps and the database live on.
limit=$((256 * 1024 * 1024))
upload() { runuser -u "deploy-$app" -- head -c "$(($2 + 1))" -- "$root/incoming/$1"; }
upload "$name" "$limit" > "$work/release.tar.zst"
(($(wc -c < "$work/release.tar.zst") <= limit)) || { echo "$name is larger than 256 MiB." >&2; exit 1; }
expected=$(upload "$name.sha256" 1024 | cut -d ' ' -f 1)
actual=$(sha256sum < "$work/release.tar.zst" | cut -d ' ' -f 1)
[[ $actual == "$expected" ]] || { echo "$name does not match its checksum." >&2; exit 1; }

# A release holds plain files and folders only. Anything else, such as a device file, would be created by root.
# The listing is read whole first: grep -q stops at the first hit, and under pipefail tar's broken pipe would then
# count as "nothing found".
if grep -qv '^[-d]$' <<< "$(tar --zstd -tvf "$work/release.tar.zst" | cut -c 1)"; then
    echo "$name holds something other than files and folders." >&2
    exit 1
fi

rm -rf -- "${staging:?}"
install -d -m 755 "$staging"
tar --zstd -x -f "$work/release.tar.zst" -C "$staging" --strip-components=1 --no-same-owner --no-same-permissions
chmod -R go-w "$staging"
ln -s ../../shared/.env "$staging/.env"
ln -s ../../shared/storage "$staging/storage"
rm -rf -- "${release:?}"
mv -T "$staging" "$release"

as_app() { (cd "$release" && runuser -u "$user" -- "./$APP_BINARY" "$@"); }

echo "== does it start here?"
as_app list >/dev/null

echo "== database as it was before $revision"
install -d -m 700 "$dumps"
# Startup options go before what the app set for its database (ALTER DATABASE … SET): with role, pg_dump would read as
# the app, and a table with FORCE ROW LEVEL SECURITY would stop it; with local_preload_libraries naming a library that
# isn't there, no session would get in.
PGOPTIONS='-c role=none -c default_transaction_read_only=off -c statement_timeout=0 -c lock_timeout=0
    -c transaction_timeout=0 -c idle_session_timeout=0 -c idle_in_transaction_session_timeout=0
    -c local_preload_libraries=' \
    runuser -u postgres -- pg_dump --format=custom "$user" > "$dumps/before-$revision.dump"
# Only those of deploys: what a restore kept (before-restore-<time>.dump) is its way back, until someone deletes it.
ls -1t "$dumps"/before-[0-9a-f]*.dump | tail -n +4 | xargs -r rm -f --

echo "== migrating"
as_app migrate --force
# An app with tenants migrates each tenant's database as well, with the new release: the old one keeps serving them
# until the switch, so a migration has to suit both, as for the app's own database.
if [[ ${APP_TENANCY:-0} == 1 ]]; then
    as_app tenants:migrate
fi

echo "== switching to $revision"
old=$(readlink "$root/current" 2>/dev/null || true)
if [[ -n $old ]]; then
    ln -sfn "$old" "$root/previous"
fi
ln -sfn "releases/$revision" "$root/current.new"
mv -T "$root/current.new" "$root/current"

services=("$app-web.service" "$app-queue.service")
[[ ${APP_TENANCY:-0} == 1 ]] &&
    services+=("$app-tenants-work.service" "$app-tenants-schedule.service" "$app-tenants-provision.service")
systemctl restart "${services[@]}"
# add-app.sh only enables the timer: before the first release there is nothing for it to run. Started here, the
# scheduler runs from the first deploy on, not only after the next reboot.
systemctl start "$app-schedule.timer"

echo "== waiting for /up"
for _ in $(seq 60); do
    if curl -fs -o /dev/null "http://127.0.0.1:$APP_PORT/up"; then
        echo "   $revision answers"
        break
    fi
    sleep 0.5
done
curl -fs -o /dev/null "http://127.0.0.1:$APP_PORT/up" || {
    echo "$revision does not answer on /up: journalctl -u $app-web -n 50, then $app-rollback" >&2
    exit 1
}

echo "== tidying up"
rm -f -- "$root/incoming/${name:?}" "$root/incoming/${name:?}.sha256"
previous=$(readlink "$root/previous" 2>/dev/null || true)
ls -1t "$root/releases" | tail -n +6 | while read -r stale; do
    [[ $stale == "$revision" || "releases/$stale" == "$previous" ]] && continue
    rm -rf -- "$root/releases/${stale:?}"
done
