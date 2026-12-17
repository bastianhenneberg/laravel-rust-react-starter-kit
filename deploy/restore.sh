#!/usr/bin/env bash
# Brings back the database and the uploaded files from a backup, through sudo:
#
#   sudo myapp-restore            # the latest snapshot
#   sudo myapp-restore 4f2a9c1e   # a snapshot from `restic snapshots`
#   sudo myapp-restore /var/backups/myapp/before-1a2b3c4d5e6f.dump
#                                           # only the database, as it was before that release migrated it
#
# What is there now is kept next to it (a dump in /var/backups/myapp, storage.before-<time>), so a restore
# can itself be undone. The .env is restored next to the live one, not over it: a new server has its own.
#
# An app with tenants gets every tenant's database back from the same snapshot, with the app's own, so the two fit; a
# tenant whose database or role is gone, or a new server, gets them made again. A tenant made after the snapshot keeps
# its database, which no tenant of the restored app names any more. One tenant alone isn't restored yet.
set -euo pipefail

# Installed as /usr/local/sbin/<app>-restore by add-app.sh: the name says which app, so no argument can point a sudo
# rule at another one.
app=${0##*/}
app=${app%-restore}
[[ -f /etc/$app/app.env ]] || { echo "No app $app on this server (add-app.sh)." >&2; exit 1; }
# shellcheck source=/dev/null
source "/etc/$app/app.env"
user=${app//-/_}
source=${1:-latest}
root=/srv/$app
dumps=/var/backups/$app
now=$(date +%Y%m%d-%H%M%S)
work=$(mktemp -d -p /var/tmp)
services=("$app-web.service" "$app-queue.service" "$app-schedule.timer")
[[ ${APP_TENANCY:-0} == 1 ]] &&
    services+=("$app-tenants-work.service" "$app-tenants-schedule.service" "$app-tenants-provision.service")
trap 'rm -rf -- "${work:?}"' EXIT

if [[ -f $source ]]; then
    restored_dump=$source
    restored_shared=
else
    set -a
    # shellcheck source=/dev/null
    source "/etc/$app/backup.env"
    set +a

    echo "== fetching $source"
    restic restore "$source" --target "$work"
    restored_dump=$work$dumps/$user.dump
    restored_shared=$work$root/shared
    if [[ -d $work$dumps/tenants ]]; then restored_tenants=$work$dumps/tenants; fi
fi
in_postgres() { runuser -u postgres -- psql -tA --set ON_ERROR_STOP=1 -c "$1" "${2:-postgres}"; }

if [[ -n ${restored_tenants:-} ]]; then
    # Before anything changes: a tenant's role this server lacks has to come from the snapshot.
    lacking=()
    for dump in "$restored_tenants"/*.dump; do
        [[ -e $dump ]] || continue
        database=$(basename "$dump" .dump)
        [[ -n $(in_postgres "SELECT 1 FROM pg_roles WHERE rolname = '$database'") ]] ||
            grep -qE "^CREATE ROLE \"?$database\"? " "$restored_tenants/roles.sql" || lacking+=("$database")
    done
    if [[ ${#lacking[@]} -gt 0 ]]; then
        echo "The snapshot holds the database but not the role of ${lacking[*]}, and this server has no such role." >&2
        echo "Nothing was restored." >&2
        exit 1
    fi
fi

echo "== stopping the app"
systemctl stop "${services[@]}"
# Also when a step fails: the database is restored in one transaction, so it is then as it was, and so is storage.
trap 'systemctl start "${services[@]}"; rm -rf -- "${work:?}"' EXIT

echo "== keeping what is there now"
install -d -m 700 "$dumps"
runuser -u postgres -- pg_dump --format=custom "$user" > "$dumps/before-restore-$now.dump"
if [[ -n ${restored_tenants:-} ]]; then
    install -d -m 700 "$dumps/before-restore-$now"
    while IFS= read -r database; do
        runuser -u postgres -- pg_dump --format=custom "$database" > "$dumps/before-restore-$now/$database.dump"
    done < <(in_postgres "SELECT datname FROM pg_database WHERE datname LIKE '${user}\_%' ORDER BY datname")
fi

echo "== database"
# Emptying the schema first also drops what migrations newer than the backup added; --clean alone would leave it.
{
    echo 'SET client_min_messages = warning; DROP SCHEMA public CASCADE; CREATE SCHEMA public;'
    pg_restore --no-owner --file=- "$restored_dump"
} | runuser -u "$user" -- psql --quiet --set ON_ERROR_STOP=1 --single-transaction "$user" >/dev/null
# A database made anew by hand, as after losing it, lets every role connect until this, as add-app.sh closes it.
in_postgres "REVOKE CONNECT ON DATABASE \"$user\" FROM PUBLIC" >/dev/null

if [[ -n ${restored_tenants:-} ]]; then
    echo "== tenants' databases"
    restored=0
    for dump in "$restored_tenants"/*.dump; do
        [[ -e $dump ]] || continue
        database=$(basename "$dump" .dump)
        # Each tenant's database is its role's, named alike (laravel-rust-multi-tenant).
        if [[ -z $(in_postgres "SELECT 1 FROM pg_roles WHERE rolname = '$database'") ]]; then
            # A name of a to z, 0 to 9 and _ stands bare, one with a - in quotes.
            grep -E "^CREATE ROLE \"?$database\"? " "$restored_tenants/roles.sql" | runuser -u postgres -- psql \
                --quiet --set ON_ERROR_STOP=1 postgres >/dev/null
        fi
        if [[ -z $(in_postgres "SELECT 1 FROM pg_database WHERE datname = '$database'") ]]; then
            in_postgres "CREATE DATABASE \"$database\" OWNER \"$database\"" >/dev/null
        fi
        # Also one made by hand, which every role could open until this.
        in_postgres "REVOKE CONNECT, TEMPORARY ON DATABASE \"$database\" FROM PUBLIC" >/dev/null
        {
            printf 'SET client_min_messages = warning; SET ROLE "%s";\n' "$database"
            echo 'DROP SCHEMA public CASCADE; CREATE SCHEMA public;'
            pg_restore --no-owner --file=- "$dump"
        } | runuser -u postgres -- psql --quiet --set ON_ERROR_STOP=1 --single-transaction "$database" >/dev/null
        restored=$((restored + 1))
    done
    echo "   $restored restored"
    # A tenant made after the snapshot, or while the backup ran, between the app's dump and the tenants' ones, has a
    # database the restored app names nowhere.
    named=$(in_postgres "SELECT database FROM tenants" "$user")
    unnamed=()
    while IFS= read -r database; do
        grep -qxF "$database" <<< "$named" || unnamed+=("$database")
    done < <(in_postgres "SELECT datname FROM pg_database WHERE datname LIKE '${user}\_%' ORDER BY datname")
    [[ ${#unnamed[@]} == 0 ]] || echo "   Databases no tenant of the restored app names, kept: ${unnamed[*]}"
fi

if [[ -n $restored_shared ]]; then
    echo "== files"
    mv "$root/shared/storage" "$root/shared/storage.before-$now"
    cp -a "$restored_shared/storage" "$root/shared/storage"
    # A new server may have given the app's user another uid than the one the backup recorded.
    chown -R "$user:$user" "$root/shared/storage"
    install -o root -g "$user" -m 640 "$restored_shared/.env" "$root/shared/.env.restored-$now"
fi

echo "== starting the app"
systemctl start "${services[@]}"
for _ in $(seq 30); do curl -fs -o /dev/null "http://127.0.0.1:$APP_PORT/up" && break; sleep 1; done

echo "== newest content in the restored database"
runuser -u "$user" -- psql -tA "$user" -c "SELECT 'users: ' || count(*) || ', newest ' ||
    coalesce(to_char(max(created_at), 'YYYY-MM-DD HH24:MI') || ' UTC', '-') FROM users"
echo "   What was there before: $dumps/before-restore-$now.dump${restored_shared:+ and $root/shared/storage.before-$now}${restored_tenants:+, for the tenants $dumps/before-restore-$now/}."
echo "   Once the restore is right, delete them: they are not part of the nightly backup."
if [[ -n $restored_shared ]]; then
    echo "   The backup's .env is $root/shared/.env.restored-$now; on a new server copy its APP_KEY into .env and restart."
fi
