#!/usr/bin/env bash
# Brings back the database and the uploaded files from a backup, through sudo; `myapp-restore --help` says how.
#
# What is there now is kept next to it (a dump in /var/backups/myapp, storage.before-<time>), so a restore
# can itself be undone. The .env is restored next to the live one, not over it: a new server has its own.
#
# An app with tenants gets every tenant's database back from the same snapshot, with the app's own, so the two fit; a
# tenant whose database or role is gone, or a new server, gets them made again. A tenant made after the snapshot keeps
# its database, which no tenant of the restored app names any more. One tenant alone isn't restored yet.
set -euo pipefail
# Only root reads what it writes: the decrypted dumps as SQL, the dumps of what was there before.
umask 077

# Installed as /usr/local/sbin/<app>-restore by add-app.sh: the name says which app, so no argument can point a sudo
# rule at another one.
app=${0##*/}
app=${app%-restore}
[[ -f /etc/$app/app.env ]] || { echo "No app $app on this server (add-app.sh)." >&2; exit 1; }
# shellcheck source=/dev/null
source "/etc/$app/app.env"
user=${app//-/_}
root=/srv/$app
dumps=/var/backups/$app
now=$(date +%Y%m%d-%H%M%S)

usage() {
    cat <<EOF
Brings back the database and the uploaded files of $app. Without one of these it changes nothing:

  sudo $app-restore latest
      from the latest snapshot
  sudo $app-restore 4f2a9c1e
      from a snapshot of \`restic snapshots\`
  sudo $app-restore $dumps/before-<commit>.dump
      only the database, as it was before that release migrated it
EOF
}
refuse() { echo "$1" >&2; exit "${2:-1}"; }
# A restore replaces what is there: it starts only on a word that names what to bring back, never on none, and no
# option goes to restic as the name of a snapshot.
source=${1:-}
case $source in
    '') usage >&2; exit 2 ;;
    -h | --help) usage; exit ;;
    -*) refuse "No option $source. What there is: $app-restore --help" 2 ;;
esac
(($# == 1)) || refuse "Too many arguments. What there is: $app-restore --help" 2
[[ $source == latest || $source =~ ^[0-9a-f]+$ || -f $source ]] ||
    refuse "$source is neither a dump on this server nor the id of a snapshot."
# Shared with deploy.sh, which says why it lives here: a deploy or rollback in the middle would migrate the database and
# start the app while both are being replaced. Taken before anything else, so a second restore doesn't fetch a snapshot
# first, nor take the restoring role from the one that runs.
lock=$root/.deploy.lock
(umask 077 && : >> "$lock")
chmod 600 "$lock"
exec 9> "$lock"
flock -n 9 || { echo "Another deploy, rollback or restore is running." >&2; exit 1; }
# Shared with backup.sh, which says why: a backup that starts now waits until this restore is through.
install -d -m 700 "$dumps"
exec 8> "$dumps/.backup.lock"
flock -n 8 || {
    echo "A backup is running. Wait until it is through, or stop it: systemctl stop $app-backup.service" >&2
    exit 1
}
# What a killed run left of its decrypted snapshot goes: under the lock, no other restore of this app uses it.
find /var/tmp -mindepth 1 -maxdepth 1 -type d -user root -name "$app-restore.*" -exec rm -rf -- {} +
work=$(mktemp -d -p /var/tmp "$app-restore.XXXXXXXXXX")
services=("$app-web.service" "$app-queue.service" "$app-schedule.timer")
[[ ${APP_TENANCY:-0} == 1 ]] &&
    services+=("$app-tenants-work.service" "$app-tenants-schedule.service" "$app-tenants-provision.service")
# Where only this script was ended, the step it waited for goes on and holds the locks: restic would write the decrypted
# snapshot again after it was removed, psql would commit after the app started. Every step runs as a child of this
# shell, not in a subshell, so that this ends it, and waits for it.
end_what_still_runs() {
    # Without a child left, pkill fails, and under set -e the trap would end before it removed anything.
    pkill -P $$ || true
    for _ in {1..100}; do pgrep -P $$ >/dev/null || break; sleep 0.1; done
}
trap 'end_what_still_runs; rm -rf -- "${work:?}"' EXIT
# Ctrl-C ends the restore at every step. Where the step answers it with an exit code of its own, as psql and runuser
# do, bash would go on: in a tenant's load, whose failure it takes for the tenant's, to the next one.
trap 'exit 130' INT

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

# A tenant owns its database and may limit its connections to none, take its own CONNECT away or set role,
# default_transaction_read_only, a timeout or local_preload_libraries for it; each would stop a restore there, and
# with it every tenant after. Its database is made with none of that (laravel-rust-multi-tenant) and a dump carries
# none of it, so before the restore reads or loads a tenant's database, it is set back to that, and closed to every
# other role, one made by hand too.
as_made() {
    runuser -u postgres -- psql --quiet --set ON_ERROR_STOP=1 postgres >/dev/null <<SQL
ALTER DATABASE "$1" WITH CONNECTION LIMIT -1 IS_TEMPLATE false;
ALTER DATABASE "$1" RESET ALL;
REVOKE CONNECT, TEMPORARY ON DATABASE "$1" FROM PUBLIC;
GRANT CONNECT ON DATABASE "$1" TO "$(in_postgres "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '$1'")";
SQL
}

# A tenant's dump holds the tenant's code, which runs while it loads, as a CHECK does: loaded by postgres it could
# RESET ROLE or RESET SESSION AUTHORIZATION back to the superuser. So it loads signed in as a role made for this one
# tenant and run, which may be the tenant and nothing more. Its password lives only in this script's variables and
# psql's environment; the server gets its SCRAM verifier, so no log of the server can hold the password. The role
# expires within the hour even if this script is killed before it drops it, and the next run drops it then. No tenant
# can have its name: theirs are <user>_ and a slug, which starts with a letter or a digit (laravel-rust-multi-tenant).
restorer=${user}__restore
restorer_mark="made by $app-restore to load a tenant dump"
# Makes the role for the tenant $1 and prints its password.
make_restorer() {
    # In $( ), where set -e doesn't reach, so each failure ends it by hand.
    local password
    password=$(openssl rand -hex 24) || return
    runuser -u postgres -- psql --quiet --set ON_ERROR_STOP=1 --single-transaction postgres >/dev/null <<SQL || return
CREATE ROLE "$restorer" LOGIN PASSWORD '$(scram_verifier "$password")'
    VALID UNTIL '$(date -u -d '+1 hour' '+%F %T+00')';
COMMENT ON ROLE "$restorer" IS '$restorer_mark';
GRANT "$1" TO "$restorer" WITH INHERIT TRUE, SET TRUE;
SQL
    echo "$password"
}
# SCRAM-SHA-256 as PostgreSQL stores it (RFC 5802, RFC 7677): 4096 iterations, a 16-byte salt. Perl comes with
# PostgreSQL's own tools.
scram_verifier() {
    perl -MDigest::SHA=hmac_sha256,sha256 -MMIME::Base64 -e '
        chomp(my $password = <STDIN>);
        open my $random, "<:raw", "/dev/urandom" or die;
        read($random, my $salt, 16) == 16 or die;
        my $block = my $salted = hmac_sha256($salt . pack("N", 1), $password);
        for (2 .. 4096) { $block = hmac_sha256($block, $password); $salted ^= $block }
        printf "SCRAM-SHA-256\$4096:%s\$%s:%s\n", map { encode_base64($_, "") } $salt,
            sha256(hmac_sha256("Client Key", $salted)), hmac_sha256("Server Key", $salted);
    ' <<< "$1"
}
# Startup options go before what a database's owner, the app or a tenant, set for it with ALTER DATABASE … SET: role,
# which would make postgres's session the owner's, default_transaction_read_only, a timeout, or local_preload_libraries,
# which with a library that isn't there lets no session in.
over_owner_settings='-c role=none -c default_transaction_read_only=off -c statement_timeout=0 -c lock_timeout=0
    -c transaction_timeout=0 -c idle_session_timeout=0 -c idle_in_transaction_session_timeout=0
    -c local_preload_libraries='
# The role goes, and what the tenant's code made or was given as it goes to the tenant. That is in the databases of
# the tenant it is a member of, the only ones it could reach, also if the tenant took its own CONNECT away; the role
# can't make a database or be given another tenant. A session of it that a killed run left still runs the tenant's
# code: it ends first. A role of that name this script didn't make it leaves alone and stops.
drop_restorer() {
    local mark database tenant
    mark=$(in_postgres "SELECT coalesce(shobj_description(oid, 'pg_authid'), '-') FROM pg_roles
        WHERE rolname = '$restorer'")
    [[ -n $mark ]] || return 0
    if [[ $mark != "$restorer_mark" ]]; then
        echo "The role $restorer is there, not made by $app-restore; it is left as it is." >&2
        return 1
    fi
    in_postgres "ALTER ROLE \"$restorer\" NOLOGIN" >/dev/null
    in_postgres "SELECT pg_terminate_backend(pid, 10000) FROM pg_stat_activity WHERE usename = '$restorer'" >/dev/null
    while IFS='|' read -r database tenant; do
        PGOPTIONS=$over_owner_settings runuser -u postgres -- psql --quiet --set ON_ERROR_STOP=1 \
            -c "REASSIGN OWNED BY \"$restorer\" TO \"$tenant\"" -c "DROP OWNED BY \"$restorer\"" "$database" >/dev/null
    done < <(in_postgres "SELECT datname, pg_get_userbyid(datdba) FROM pg_database
        WHERE pg_has_role('$restorer', datdba, 'MEMBER')")
    in_postgres "DROP ROLE \"$restorer\"" >/dev/null
}

loads=("$restored_dump")
if [[ -n ${restored_tenants:-} ]]; then
    # Before anything changes: the restoring role a killed run left goes, and one not made here stops the restore.
    drop_restorer || { echo "Nothing was restored." >&2; exit 1; }
    # And a tenant's role this server lacks has to come from the snapshot.
    lacking=()
    for dump in "$restored_tenants"/*.dump; do
        [[ -e $dump ]] || continue
        loads+=("$dump")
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

echo "== reading the backup through"
# Before anything changes: a damaged dump is found while the app still runs, and the size of its SQL is known. as_sql
# writes one dump at a time, and the database that loads it grows by about as much beside what it replaces.
largest=0
for dump in "${loads[@]}"; do
    pg_restore --no-owner --file=- "$dump" | wc -c > "$work/size" || {
        echo "$(basename "$dump") can't be read to its end. Nothing was restored." >&2
        exit 1
    }
    size=$(< "$work/size")
    ((size <= largest)) || largest=$size
done
free=$(df --output=avail -B1 "$work" | tail -1)
if ((free < 2 * largest)); then
    echo "The restore needs $(numfmt --to=iec $((2 * largest))) free in /var/tmp, which has $(numfmt --to=iec "$free")." \
        "Nothing was restored." >&2
    exit 1
fi

# Writes the dump $1 as SQL to $work/load.sql, after the statements $2. Not through a pipe into psql: where pg_restore
# breaks off, psql would see no more than the end of its input, and commit half a database.
as_sql() {
    { echo "$2" && pg_restore --no-owner --file=- "$1"; } > "$work/load.sql"
}

# The key of the schema public in the database $1. Loading a dump makes it anew, in the load's transaction: a key other
# than before says the load came to its end, whether this script got to know it or was ended just before.
schema_key() {
    PGOPTIONS=$over_owner_settings runuser -u postgres -- psql -tA --set ON_ERROR_STOP=1 \
        -c "SELECT oid FROM pg_namespace WHERE nspname = 'public'" "$1"
}
# The databases as they are loaded, each with its key from before.
loading=()
declare -A key_before
# Prints, one a line, what is from the backup: the databases whose key changed, and the files once they are swapped.
from_backup() {
    local database key
    for database in "${loading[@]}"; do
        if ! key=$(schema_key "$database" 2>/dev/null); then
            echo "$database (PostgreSQL didn't answer, so perhaps)"
        elif [[ $key != "${key_before[$database]}" && $database == "$user" ]]; then
            echo "the app's database"
        elif [[ $key != "${key_before[$database]}" ]]; then
            echo "$database"
        fi
    done
    [[ ! -e $root/shared/storage.before-$now ]] || echo "the files"
}
# What the restore kept of what was there before.
kept() {
    printf '%s' "$dumps/before-restore-$now.dump" "${restored_shared:+ and $root/shared/storage.before-$now}" \
        "${restored_tenants:+, for the tenants $dumps/before-restore-$now/}"
}

# Each database is replaced in one transaction and the files at once, so after a step that failed each of them is
# whole, from the backup or as it was, and the app starts on them.
complete=
told=
failed=()
finish() {
    local replaced
    # To its end, whatever fails: with the SSH connection gone every message does, and a second Ctrl-C comes easily. The
    # app would stay off and the decrypted snapshot here.
    set +e
    trap '' HUP INT PIPE TERM
    end_what_still_runs
    # A load psql had sent before it ended may still run in the server, and would commit after the app has started.
    in_postgres "SELECT pg_terminate_backend(pid, 10000) FROM pg_stat_activity
        WHERE usename = '$user' AND application_name = '$app-restore'" >/dev/null
    drop_restorer || echo "The role $restorer is left; the next restore drops it." >&2
    # Stopped between the two moves of the files.
    [[ -e $root/shared/storage ]] || mv "$root/shared/storage.before-$now" "$root/shared/storage"
    if [[ -n $complete && -z $told ]]; then
        echo "The restore was ended while the app started, with the backup in place: the app starts on it." >&2
        [[ ${#failed[@]} == 0 ]] ||
            echo "Except the tenants whose dump failed to load, kept as they were: ${failed[*]}" >&2
        echo "What was there before: $(kept)." >&2
    elif [[ -z $complete ]]; then
        replaced=$(from_backup | paste -sd ',' | sed 's/,/, /g')
        if [[ -z $replaced ]]; then
            echo "The restore failed. Nothing was restored: the app starts on what was there before." >&2
        else
            echo "The restore failed halfway, and the app starts on a mix. From the backup: $replaced." >&2
            echo "Everything else is as it was. Remove the cause and restore again, or put the app's database from" \
                "before back: $app-restore $dumps/before-restore-$now.dump" >&2
            [[ -z ${restored_tenants:-} ]] || echo "The tenants' from before are in $dumps/before-restore-$now/." >&2
        fi
    fi
    systemctl start "${services[@]}" || echo "The app didn't start again: systemctl start ${services[*]}" >&2
    rm -rf -- "${work:?}" "${root:?}/shared/storage.new"
}
trap finish EXIT

echo "== stopping the app"
systemctl stop "${services[@]}"

echo "== keeping what is there now"
PGOPTIONS=$over_owner_settings runuser -u postgres -- pg_dump --format=custom "$user" \
    > "$dumps/before-restore-$now.dump"
if [[ -n ${restored_tenants:-} ]]; then
    install -d -m 700 "$dumps/before-restore-$now"
    while IFS= read -r database; do
        as_made "$database"
        PGOPTIONS=$over_owner_settings runuser -u postgres -- pg_dump --format=custom "$database" \
            > "$dumps/before-restore-$now/$database.dump"
    done < <(in_postgres "SELECT datname FROM pg_database WHERE datname LIKE '${user}\_%' ORDER BY datname")
fi

echo "== database"
# Emptying the schema first also drops what migrations newer than the backup added; --clean alone would leave it.
as_sql "$restored_dump" 'SET client_min_messages = warning; DROP SCHEMA public CASCADE; CREATE SCHEMA public;'
key_before[$user]=$(schema_key "$user")
loading+=("$user")
PGAPPNAME=$app-restore runuser -u "$user" -- psql --quiet --set ON_ERROR_STOP=1 --single-transaction "$user" \
    < "$work/load.sql" >/dev/null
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
        as_made "$database"
        key_before[$database]=$(schema_key "$database")
        loading+=("$database")
        # A dump that fails as it is written out or loaded, as when the tenant's code raises an error, leaves the
        # tenant's database as it was, in one transaction; the others and the files still come back, as a backup goes
        # on past a dump that fails.
        if as_sql "$dump" "SET client_min_messages = warning; SET ROLE \"$database\";
                DROP SCHEMA public CASCADE; CREATE SCHEMA public;" &&
            restorer_password=$(make_restorer "$database") &&
            PGPASSWORD=$restorer_password runuser -u "$user" -- psql --no-psqlrc --username="$restorer" --quiet \
                --set ON_ERROR_STOP=1 --single-transaction "$database" < "$work/load.sql" >/dev/null; then
            restored=$((restored + 1))
        else
            failed+=("$database")
        fi
        drop_restorer
    done
    echo "   $restored restored"
    # A tenant made after the snapshot, or while the backup ran, between the app's dump and the tenants' ones, has a
    # database the restored app names nowhere.
    # As the app: a view or function of the restored app named tenants is its code, not postgres's.
    named=$(runuser -u "$user" -- psql -tA --set ON_ERROR_STOP=1 -c "SELECT database FROM tenants" "$user")
    unnamed=()
    while IFS= read -r database; do
        grep -qxF "$database" <<< "$named" || unnamed+=("$database")
    done < <(in_postgres "SELECT datname FROM pg_database WHERE datname LIKE '${user}\_%' ORDER BY datname")
    [[ ${#unnamed[@]} == 0 ]] || echo "   Databases no tenant of the restored app names, kept: ${unnamed[*]}"
    # A tenant whose dump failed at the backup is named, but has no dump in the snapshot: its database stays as it is.
    undumped=()
    while IFS= read -r database; do
        [[ -z $database || -e $restored_tenants/$database.dump ]] || undumped+=("$database")
    done <<< "$named"
    [[ ${#undumped[@]} == 0 ]] ||
        echo "   Tenants whose dump failed at the backup, so not in the snapshot, kept with their content: ${undumped[*]}"
fi

if [[ -n $restored_shared ]]; then
    echo "== files"
    install -o root -g "$user" -m 640 "$restored_shared/.env" "$root/shared/.env.restored-$now"
    # Copied beside the live files first: a copy that fails, on a full disk say, leaves those as they are.
    rm -rf -- "${root:?}/shared/storage.new"
    cp -a "$restored_shared/storage" "$root/shared/storage.new"
    # A new server may have given the app's user another uid than the one the backup recorded.
    chown -R "$user:$user" "$root/shared/storage.new"
    mv "$root/shared/storage" "$root/shared/storage.before-$now"
    mv "$root/shared/storage.new" "$root/shared/storage"
fi
complete=1

echo "== starting the app"
systemctl start "${services[@]}"
for _ in $(seq 30); do curl -fs -o /dev/null "http://127.0.0.1:$APP_PORT/up" && break; sleep 1; done

echo "== newest content in the restored database"
runuser -u "$user" -- psql -tA "$user" -c "SELECT 'users: ' || count(*) || ', newest ' ||
    coalesce(to_char(max(created_at), 'YYYY-MM-DD HH24:MI') || ' UTC', '-') FROM users"
echo "   What was there before: $(kept)."
echo "   Once the restore is right, delete them: they are not part of the nightly backup."
if [[ -n $restored_shared ]]; then
    echo "   The backup's .env is $root/shared/.env.restored-$now; on a new server copy its APP_KEY into .env and restart."
fi
if [[ ${#failed[@]} -gt 0 ]]; then
    echo "Tenants whose dump failed to load (the error above), kept as they were: ${failed[*]}. Everything else is" \
        "from the backup." >&2
fi
told=1
[[ ${#failed[@]} == 0 ]] || exit 1
