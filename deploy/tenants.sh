#!/usr/bin/env bash
# Makes, discards and deletes the tenants of an app with tenants (add-app.sh --tenancy), through sudo:
#
#   sudo myapp-tenants create acme --name Acme --admin boss@acme.example
#   sudo myapp-tenants discard acme
#   sudo myapp-tenants delete acme      # a suspended tenant, after its slug is typed again, dumped first
#
# Only these and `<app>-tenants-provision`, the console's worker, take the provisioning connection, from
# /etc/<app>/provision.env, which only root reads; they run as the app with it in their environment. The app's other
# commands run as the app without it.
set -euo pipefail

# Installed as /usr/local/sbin/<app>-tenants by add-app.sh: the name says which app, so no argument can point it at
# another one.
app=${0##*/}
app=${app%-tenants}
[[ -f /etc/$app/app.env ]] || { echo "No app $app on this server (add-app.sh)." >&2; exit 1; }
# shellcheck source=/dev/null
source "/etc/$app/app.env"
[[ ${APP_TENANCY:-0} == 1 ]] || { echo "$app serves no tenants (add-app.sh --tenancy)." >&2; exit 1; }
user=${app//-/_}

case ${1:-} in
    create | discard | delete) command=tenants:$1 ;;
    *)
        echo "Usage: sudo $app-tenants create <slug> --name <name> [--admin <email>] | discard <slug>" \
            "| delete <slug>" >&2
        exit 2
        ;;
esac
shift

set -a
# shellcheck source=/dev/null
source "/etc/$app/provision.env"
set +a
cd "/srv/$app/current"
exec runuser -u "$user" -- "./$APP_BINARY" "$command" "$@"
