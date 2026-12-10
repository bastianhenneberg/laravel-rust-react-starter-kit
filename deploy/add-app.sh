#!/usr/bin/env bash
# Sets up one app on a server that setup-server.sh prepared, as root. Each app lives for itself: its own system user,
# database, folder under /srv, services, Caddy site, deploy login and backup. Running it again for the same app changes
# nothing that is in place; a new DEPLOY_KEY is how that app's key is changed. deploy/README.md explains each step.
#
#   APP_NAME=myapp APP_DOMAIN=app.example.com APP_PORT=8000 \
#       DEPLOY_KEY="ssh-ed25519 AAAA… ci@example" ./add-app.sh
#
# APP_BINARY names the program in the app's releases (myapp-<commit>.tar.zst holds myapp). It defaults to APP_NAME,
# the name `deploy/build-release.sh myapp` builds under; a second installation of releases built under another name sets
# it.
set -euo pipefail

: "${APP_NAME:?the name of the app on this server, such as myapp: lower case, digits and dashes}"
: "${APP_DOMAIN:?the domain the app answers on, such as app.example.com}"
: "${APP_PORT:?the local port its web server listens on, such as 8000; each app has its own}"
: "${DEPLOY_KEY:?the public SSH key that may upload releases of this app}"
APP_BINARY=${APP_BINARY:-$APP_NAME}

here=$(cd "$(dirname "$0")" && pwd)

refuse() {
    echo "$*" >&2
    exit 1
}

# A deploy login is deploy-<name> and may be 32 characters long.
[[ $APP_NAME =~ ^[a-z][a-z0-9-]{0,23}$ && $APP_NAME != *- ]] ||
    refuse "APP_NAME=$APP_NAME: lower case letters, digits and dashes, starting with a letter, at most 24"
[[ $APP_BINARY =~ ^[a-z][a-z0-9-]*$ ]] || refuse "APP_BINARY=$APP_BINARY is no program name"
if [[ ! $APP_PORT =~ ^[0-9]+$ ]] || ((APP_PORT < 1024 || APP_PORT > 65535)); then
    refuse "APP_PORT=$APP_PORT: a port from 1024 to 65535"
fi
[[ $APP_DOMAIN =~ ^[a-z0-9.-]+$ ]] || refuse "APP_DOMAIN=$APP_DOMAIN is no domain"

app=$APP_NAME
user=${app//-/_}
root=/srv/$app
etc=/etc/$app
deployer=deploy-$app

# The app's services run as $user and its settings go to /etc/$app: a name that is already there for something else
# would hand the app that account's rights, or put its files into another program's settings. Some names are taken
# before the program that uses them is even installed.
case $app in
root | daemon | bin | sys | adm | sudo | staff | users | nobody | admin | deploy | backup | ubuntu | www-data | sshd | \
    ssh | systemd | caddy | postgres | postgresql | redis | mysql | nginx | apache2 | restic | ufw | apt | cron)
    refuse "APP_NAME=$app is a name the server itself uses"
    ;;
esac
home_of() { getent passwd "$1" | cut -d : -f 6; }
if id "$user" >/dev/null 2>&1 && [[ $(home_of "$user") != "$root" ]]; then
    refuse "APP_NAME=$app: the user $user already exists on this server for something else"
fi
if ! id "$user" >/dev/null 2>&1 && getent group "$user" >/dev/null; then
    refuse "APP_NAME=$app: the group $user already exists on this server for something else"
fi
if id "$deployer" >/dev/null 2>&1 && [[ $(home_of "$deployer") != "/home/$deployer" ]]; then
    refuse "APP_NAME=$app: the user $deployer already exists on this server for something else"
fi
for folder in "$etc" "$root"; do
    if [[ -e $folder && ! -f $etc/app.env ]]; then
        refuse "APP_NAME=$app: $folder already exists on this server for something else"
    fi
done

# Two apps on one port or one domain would each answer for the other.
for other in /etc/*/app.env; do
    [[ -e $other ]] || continue
    name=$(basename "$(dirname "$other")")
    [[ $name == "$app" ]] && continue
    grep -qx "APP_PORT=$APP_PORT" "$other" && refuse "$name already listens on port $APP_PORT"
    grep -qx "APP_DOMAIN=$APP_DOMAIN" "$other" && refuse "$name already answers on $APP_DOMAIN"
done

render() {
    sed -e "s|@APP@|$app|g" -e "s|@USER@|$user|g" -e "s|@BINARY@|$APP_BINARY|g" \
        -e "s|@DOMAIN@|$APP_DOMAIN|g" -e "s|@PORT@|$APP_PORT|g" "$1"
}

echo "== $app: caddy site"
site=/etc/caddy/apps/$app.caddy
site_was_there=
if [[ -f $site ]]; then
    site_was_there=1
    cp -p "$site" "$site.before"
fi
render "$here/app.caddy" > "$site.new"
mv -T "$site.new" "$site"
# Checked before anything else is set up: a site Caddy refuses leaves nothing of the app behind, and the running Caddy
# never sees it.
if ! (set -a && . /etc/caddy/acme.env && caddy validate --config /etc/caddy/Caddyfile >/dev/null); then
    if [[ -f $site.before ]]; then mv -T "$site.before" "$site"; else rm -f -- "$site"; fi
    refuse "Caddy refuses the site of $app; nothing changed for the running ones"
fi
rm -f -- "$site.before"
# Should a later step fail, a new site goes again: after Caddy's next reload it would send visitors to a port nothing
# listens on. Running the script again sets it up anew.
set_up=
trap '[[ -n $set_up || -n $site_was_there ]] || rm -f -- "$site"' EXIT

echo "== $app: settings in $etc"
install -d -m 755 "$etc"
printf 'APP_BINARY=%s\nAPP_PORT=%s\nAPP_DOMAIN=%s\n' "$APP_BINARY" "$APP_PORT" "$APP_DOMAIN" > "$etc/app.env.new"
chmod 644 "$etc/app.env.new"
mv -T "$etc/app.env.new" "$etc/app.env"

echo "== $app: users"
id "$user" >/dev/null 2>&1 ||
    adduser --system --group --home "$root" --no-create-home --shell /usr/sbin/nologin "$user"
id "$deployer" >/dev/null 2>&1 || adduser --disabled-password --gecos "" "$deployer"
# Its home belongs to root, the key and the shell's start files with it (bash reads .bashrc even for a command over
# ssh), so the login can't change what its key may run. It writes nowhere but /srv/<app>/incoming.
install -d -m 755 "/home/$deployer/.ssh"
chown -R root:root "/home/$deployer"
# Readable for the login all the same: sshd reads the key with its rights.
chmod -R u=rwX,go=rX "/home/$deployer"
# Replaced, not added to: a new DEPLOY_KEY is how the key is changed. `restrict` takes away forwarding and terminals,
# command= everything but the upload, deploy and rollback that <app>-ssh offers.
echo "restrict,command=\"/usr/local/sbin/$app-ssh\" $DEPLOY_KEY" > "/home/$deployer/.ssh/authorized_keys.new"
chmod 644 "/home/$deployer/.ssh/authorized_keys.new"
mv -T "/home/$deployer/.ssh/authorized_keys.new" "/home/$deployer/.ssh/authorized_keys"

echo "== $app: database"
grep -qx 1 <<< "$(runuser -u postgres -- psql -tAc "SELECT 1 FROM pg_roles WHERE rolname = '$user'")" ||
    runuser -u postgres -- createuser "$user"
grep -qx 1 <<< "$(runuser -u postgres -- psql -tAc "SELECT 1 FROM pg_database WHERE datname = '$user'")" ||
    runuser -u postgres -- createdb --owner "$user" "$user"
# Every role may connect to a new database until this; then only its owner can, not another app's user.
runuser -u postgres -- psql -qc "REVOKE CONNECT ON DATABASE \"$user\" FROM PUBLIC"

echo "== $app: folders"
install -d -o root -g root -m 755 "$root" "$root/releases"
install -d -o "$deployer" -g "$deployer" -m 755 "$root/incoming"
install -d -o root -g "$user" -m 750 "$root/shared"
install -d -o "$user" -g "$user" -m 750 "$root/shared/storage" "$root/shared/storage/app" "$root/shared/storage/logs"
if [[ ! -f $root/shared/.env ]]; then
    install -o root -g "$user" -m 640 "$here/env.production" "$root/shared/.env"
    sed -i -e "s|^APP_URL=.*|APP_URL=https://$APP_DOMAIN|" \
        -e "s|^APP_KEY=.*|APP_KEY=base64:$(openssl rand -base64 32)|" \
        -e "s|^SERVER_PORT=.*|SERVER_PORT=$APP_PORT|" \
        -e "s|^DATABASE_URL=.*|DATABASE_URL=postgres://$user@localhost/$user?host=/run/postgresql|" "$root/shared/.env"
    echo "   $root/shared/.env written with a new APP_KEY: keep a copy of it in the password manager, set the mail settings"
fi

echo "== $app: deploy, rollback, backup and restore commands, and the deploy key's entry"
for command in deploy rollback backup restore ssh; do
    install -m 755 "$here/$command.sh" "/usr/local/sbin/$app-$command"
done
rule=$(mktemp)
render "$here/server/sudoers" > "$rule"
visudo -cqf "$rule" >/dev/null
install -m 440 "$rule" "/etc/sudoers.d/$app"
rm -f -- "${rule:?}"

echo "== $app: services"
for unit in web queue schedule; do
    install -d "/etc/systemd/system/$app-$unit.service.d"
    render "$here/systemd/hardening.conf" > "/etc/systemd/system/$app-$unit.service.d/hardening.conf"
done
for unit in web.service queue.service schedule.service schedule.timer backup.service backup.timer; do
    render "$here/systemd/$unit" > "/etc/systemd/system/$app-$unit"
done
systemctl daemon-reload
systemctl enable "$app-web.service" "$app-queue.service" "$app-schedule.timer"
install -d -m 700 /var/backups/"$app"
if [[ -f $etc/backup.env ]]; then
    systemctl enable --now "$app-backup.timer"
else
    echo "   no $etc/backup.env yet: backups stay off (deploy/README.md, 6)"
fi

# A reload, not a restart: the other apps keep answering while Caddy takes the new site. Caddy reloads only when the
# configuration differs from the one it runs: even a reload can drop a request that arrives at the very moment of the
# switch. Compared with the running Caddy, not with the files before this run, a changed site that a run which stopped
# halfway left behind is still taken. `systemctl reload caddy` would reload regardless (the unit passes --force).
echo "== $app: caddy takes the site"
(set -a && . /etc/caddy/acme.env && caddy reload --config /etc/caddy/Caddyfile)
set_up=1

echo "== $app: done. Next: the mail settings in $root/shared/.env, then deploy a release (deploy/README.md, 4)."
