#!/usr/bin/env bash
# Sets up a fresh Ubuntu 26.04 LTS server for apps of this recipe, as root, once per server: packages, your admin login,
# ssh, the firewall, automatic updates, PostgreSQL and Caddy. Each app then comes with add-app.sh. Running it again
# changes nothing that is in place, so it also brings an older server up to the current recipe. deploy/README.md
# explains each step.
#
#   ACME_EMAIL=ops@example.com ADMIN_USER=you TIMEZONE=Europe/Berlin ./setup-server.sh
#
# TIMEZONE is optional: the server's clock, after which the backups (03:15 to 03:30) and the reboot an update asks for
# (04:00) run. Without it the image's stays, UTC on Hetzner.
# Run it from the unpacked deploy/ folder: it installs the files next to it.
set -euo pipefail

: "${ACME_EMAIL:?the address for notices from Let’s Encrypt}"
: "${ADMIN_USER:?your own login with sudo, since root may no longer sign in over SSH}"
ADMIN_KEY=${ADMIN_KEY:-$(head -1 /root/.ssh/authorized_keys 2>/dev/null || true)}
: "${ADMIN_KEY:?the public SSH key of $ADMIN_USER; by default the first key of root}"
ACME_CA=${ACME_CA:-https://acme-v02.api.letsencrypt.org/directory}

here=$(cd "$(dirname "$0")" && pwd)

# A broken sudoers file locks out sudo, and root no longer signs in over SSH: check before installing.
install_sudoers() {
    visudo -cqf "$1" >/dev/null
    install -m 440 "$1" "$2"
}

echo "== packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
# What is installed keeps its version, Caddy below as well: run again, the setup would otherwise bring in what apt has
# newer, and a newer Caddy drops every connection, needrestart restarts what uses a newer library. Updates come the
# ways section 9 of the README names.
apt-get install -y -q --no-upgrade --no-install-recommends \
    ca-certificates curl gnupg tzdata openssl postgresql restic zstd openssh-server sudo-rs ufw unattended-upgrades

if [[ ! -f /usr/share/keyrings/caddy-stable-archive-keyring.gpg ]]; then
    curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/gpg.key |
        gpg --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
    curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt \
        -o /etc/apt/sources.list.d/caddy-stable.list
    apt-get update -q
fi
apt-get install -y -q --no-upgrade caddy

# Nothing here comes as a snap; snapd would be a second source of updates with a service of its own.
if dpkg -s snapd >/dev/null 2>&1; then
    apt-get purge -y -q snapd
fi
install -m 644 "$here/server/no-snapd.pref" /etc/apt/preferences.d/no-snapd.pref

if [[ -n ${TIMEZONE:-} ]]; then
    echo "== clock: $TIMEZONE"
    timedatectl set-timezone "$TIMEZONE"
fi

echo "== automatic security updates, a reboot at 04:00 only when one needs it"
install -m 644 "$here/server/20auto-upgrades" /etc/apt/apt.conf.d/20auto-upgrades
install -m 644 "$here/server/52reboot" /etc/apt/apt.conf.d/52reboot

echo "== admin login"
id "$ADMIN_USER" >/dev/null 2>&1 || adduser --disabled-password --gecos "" "$ADMIN_USER"
usermod -aG sudo "$ADMIN_USER"
install -d -o "$ADMIN_USER" -g "$ADMIN_USER" -m 700 "/home/$ADMIN_USER/.ssh"
grep -qxF "$ADMIN_KEY" "/home/$ADMIN_USER/.ssh/authorized_keys" 2>/dev/null ||
    echo "$ADMIN_KEY" >> "/home/$ADMIN_USER/.ssh/authorized_keys"
chown "$ADMIN_USER:$ADMIN_USER" "/home/$ADMIN_USER/.ssh/authorized_keys"
chmod 600 "/home/$ADMIN_USER/.ssh/authorized_keys"
# The login has a key and no password, so sudo asks for none: whoever holds the key is root.
admin_rule=$(mktemp)
echo "$ADMIN_USER ALL=(ALL) NOPASSWD: ALL" > "$admin_rule"
install_sudoers "$admin_rule" "/etc/sudoers.d/admin-$ADMIN_USER"
rm -f -- "${admin_rule:?}"

echo "== ssh: keys only, no root"
install -m 644 "$here/server/sshd-hardening.conf" /etc/ssh/sshd_config.d/10-hardening.conf
sshd -t
# Ubuntu starts sshd through ssh.socket at the first connection; a running sshd picks up the new settings on reload.
systemctl enable --now ssh.socket
systemctl try-reload-or-restart ssh.service

echo "== firewall"
ufw allow 22/tcp
ufw allow 80/tcp
ufw allow 443/tcp
ufw allow 443/udp
ufw --force enable

echo "== logs"
install -d /etc/systemd/journald.conf.d
install -m 644 "$here/server/journald.conf" /etc/systemd/journald.conf.d/recipe.conf
systemctl restart systemd-journald

echo "== the memory the apps share"
install -m 644 "$here/systemd/apps.slice" /etc/systemd/system/apps.slice
systemctl daemon-reload

echo "== database"
systemctl enable --now postgresql

echo "== caddy"
install -m 644 "$here/Caddyfile" /etc/caddy/Caddyfile
install -d -m 755 /etc/caddy/apps /etc/caddy/global /etc/caddy/fallback
# Every host no app's domain takes gets 421, unless an app with tenants takes them (add-app.sh --tenancy).
if ! grep -qx 'APP_TENANCY=1' /etc/*/app.env 2>/dev/null; then
    install -m 644 "$here/fallback.caddy" /etc/caddy/fallback/421.caddy
fi
printf 'ACME_EMAIL=%s\nACME_CA=%s\n' "$ACME_EMAIL" "$ACME_CA" > /etc/caddy/acme.env
install -d /etc/systemd/system/caddy.service.d
printf '[Service]\nEnvironmentFile=/etc/caddy/acme.env\n' > /etc/systemd/system/caddy.service.d/acme.conf
# The folder of the admin socket: Caddy's user alone may open it.
printf '[Service]\nRuntimeDirectory=caddy\nRuntimeDirectoryMode=0700\n' \
    > /etc/systemd/system/caddy.service.d/admin-socket.conf
systemctl daemon-reload
(set -a && . /etc/caddy/acme.env && caddy validate --config /etc/caddy/Caddyfile >/dev/null)
systemctl enable caddy
# The first time, the package's Caddy still listens elsewhere and is restarted. After that a reload takes a changed
# configuration while the apps keep answering. Caddy reloads only when it differs from the one it runs: even a reload
# can drop a request that arrives at the very moment of the switch. Compared with the running Caddy, not with the files
# before this run, a change that a run which stopped halfway wrote is still taken. `systemctl reload caddy` would reload
# regardless (the unit passes --force).
if [[ ! -S /run/caddy/admin.sock ]]; then
    systemctl restart caddy
else
    (set -a && . /etc/caddy/acme.env && caddy reload --config /etc/caddy/Caddyfile)
fi

echo "== done. Next: add-app.sh for each app (deploy/README.md, 2 and 2b)."
