#!/usr/bin/env bash
# Puts the previous release back in place, through sudo:
#
#   sudo myapp-rollback
#
# Migrations only go forward. The previous code runs on the newer database as long as the newer migrations only added
# things (tables, nullable columns, indexes). When they renamed or dropped something, also bring the database back as it
# was before: `sudo myapp-restore /var/backups/myapp/before-<commit>.dump` (deploy/README.md, 5).
set -euo pipefail

# Installed as /usr/local/sbin/<app>-rollback by add-app.sh: the name says which app, so no argument can point a sudo
# rule at another one.
app=${0##*/}
app=${app%-rollback}
[[ -f /etc/$app/app.env ]] || { echo "No app $app on this server (add-app.sh)." >&2; exit 1; }
# shellcheck source=/dev/null
source "/etc/$app/app.env"
root=/srv/$app
# Shared with deploy.sh, which says why it lives here.
lock=$root/.deploy.lock
(umask 077 && : >> "$lock")
chmod 600 "$lock"
exec 9> "$lock"
flock -n 9 || { echo "Another deploy, rollback or restore is running." >&2; exit 1; }
target=$(readlink "$root/previous" 2>/dev/null) || {
    echo "No previous release is recorded; nothing to go back to." >&2
    exit 1
}
current=$(readlink "$root/current")

echo "== back from ${current#releases/} to ${target#releases/}"
ln -sfn "$current" "$root/previous"
ln -sfn "$target" "$root/current.new"
mv -T "$root/current.new" "$root/current"
services=("$app-web.service" "$app-queue.service")
[[ ${APP_TENANCY:-0} == 1 ]] &&
    services+=("$app-tenants-work.service" "$app-tenants-schedule.service" "$app-tenants-provision.service")
systemctl restart "${services[@]}"

for _ in $(seq 60); do
    curl -fs -o /dev/null "http://127.0.0.1:$APP_PORT/up" && { echo "   ${target#releases/} answers"; exit 0; }
    sleep 0.5
done
echo "${target#releases/} does not answer on /up: journalctl -u $app-web -n 50" >&2
exit 1
