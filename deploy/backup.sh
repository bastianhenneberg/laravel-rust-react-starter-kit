#!/usr/bin/env bash
# Backs up an app's database, uploaded files and settings into the restic repository named in /etc/<app>/backup.env.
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

echo "== into $RESTIC_REPOSITORY"
restic backup --quiet --tag scheduled --exclude "/srv/$app/shared/storage.before-*" \
    "$dumps/$user.dump" "/srv/$app/shared"
restic forget --quiet --tag scheduled --keep-daily 7 --keep-weekly 4 --keep-monthly 12
# Pruning rewrites packs on the Storage Box, so once a week is enough; check reads a sample of the data the other days.
if [[ $(date +%u) == 7 ]]; then
    restic prune --quiet
    restic check --quiet
else
    restic check --quiet --read-data-subset=1%
fi
restic snapshots --latest 1 --compact
