#!/usr/bin/env bash
# Backs up an app's database, uploaded files and settings into the restic repository named in /etc/<app>/backup.env;
# for an app with tenants (add-app.sh --tenancy) also every tenant's database and role, whichever tenants there are now.
# Runs every night as <app>-backup.service; by hand: `sudo myapp-backup`.
set -euo pipefail

# Installed as /usr/local/sbin/<app>-backup by add-app.sh: the name says which app, so no argument can point a sudo rule
# at another one.
app=${0##*/}
app=${app%-backup}
[[ -f /etc/$app/app.env ]] || { echo "No app $app on this server (add-app.sh)." >&2; exit 1; }
# shellcheck source=/dev/null
source "/etc/$app/app.env"
user=${app//-/_}
set -a
# shellcheck source=/dev/null
source "/etc/$app/backup.env"
set +a

dumps=/var/backups/$app
install -d -m 700 "$dumps"

echo "== database"
runuser -u postgres -- pg_dump --format=custom "$user" > "$dumps/$user.dump.new"
mv "$dumps/$user.dump.new" "$dumps/$user.dump"
backed_up=("$dumps/$user.dump")

if [[ ${APP_TENANCY:-0} == 1 ]]; then
    # After the app's own database: a tenant made in between has a database no row of the dump names, which a restore
    # leaves aside, rather than a row whose database is missing.
    tenants=$dumps/tenants
    rm -rf -- "${tenants:?}.new"
    install -d -m 700 "$tenants.new"
    in_postgres() { runuser -u postgres -- psql -tA --set ON_ERROR_STOP=1 -c "$1" postgres; }
    trap 'rm -f -- "$tenants/roles.sql" "$tenants.new/roles.sql"' EXIT
    # Each dump is consistent in itself; they are taken one after another, not at one moment across all databases.
    count=0
    while IFS= read -r database; do
        runuser -u postgres -- pg_dump --format=custom "$database" > "$tenants.new/$database.dump"
        count=$((count + 1))
    done < <(in_postgres "SELECT datname FROM pg_database WHERE datname LIKE '${user}\_%' ORDER BY datname")
    # The tenants' roles with their password verifiers, for a server that has none of them yet, read after the
    # databases, so that each dumped database's role is there. Only root may read the file, and it goes once it is in
    # the encrypted repository, also when the backup fails (the trap above). One line each, which restore.sh finds by
    # its name.
    (umask 077 && in_postgres "SELECT format('CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT '
        'NOREPLICATION NOBYPASSRLS PASSWORD %L;', rolname, rolpassword) FROM pg_authid
        WHERE rolname LIKE '${user}\_%' AND rolname NOT IN ('${user}__provisioner', '${user}__restore') ORDER BY rolname" \
        > "$tenants.new/roles.sql")
    rm -rf -- "${tenants:?}"
    mv "$tenants.new" "$tenants"
    echo "== $count tenants' databases"
    backed_up+=("$tenants")
fi

echo "== into $RESTIC_REPOSITORY"
restic backup --quiet --tag scheduled --exclude "/srv/$app/shared/storage.before-*" \
    "${backed_up[@]}" "/srv/$app/shared"
restic forget --quiet --tag scheduled --keep-daily 7 --keep-weekly 4 --keep-monthly 12
# Pruning rewrites packs on the Storage Box, so once a week is enough; check reads a sample of the data the other days.
if [[ $(date +%u) == 7 ]]; then
    restic prune --quiet
    restic check --quiet
else
    restic check --quiet --read-data-subset=1%
fi
restic snapshots --latest 1 --compact
