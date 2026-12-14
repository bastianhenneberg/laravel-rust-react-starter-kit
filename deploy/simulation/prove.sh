#!/usr/bin/env bash
# Proves the recipe in deploy/README.md on a throwaway copy of the production setup (compose.yml): sets a fresh Ubuntu
# 26.04 up with setup-server.sh, adds two apps with add-app.sh, rolls releases out the way the README says, and checks
# every promise: HTTPS with the app's security headers, restarts after a crash and after the nightly reboot an update
# asks for, migrations on deploy, a failed deploy leaving the app alone, queue and scheduler, a real backup and restore,
# going back a release, and two apps that neither see nor stop each other.
#
#   deploy/simulation/prove.sh            # everything is removed at the end
#   KEEP=1 deploy/simulation/prove.sh     # keeps the containers to look around, and says how to remove them
#   COMPOSE_PROJECT_NAME=sim-2 SIM_WORK=/var/tmp/sim-2 deploy/simulation/prove.sh   # a second one beside the first
#
# Needs a clean working tree (releases are built from commits) and Docker. The log is $SIM_WORK/proof.log. Sourced, it
# only defines its helpers and checks: a counter-check runs a check against a simulation kept with KEEP=1, with the
# fix it guards taken out again, and sees it fail.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
SIM_WORK=${SIM_WORK:-$(mktemp -d)}
mkdir -p "$SIM_WORK"
export SIM_WORK
domain=myapp.test
# The second app is a second installation of the same release, under its own name, domain and port.
second="second-app"
second_domain=second.test
# Every release is built in a throwaway worktree; keyed by that worktree, its cache would start cold on each build
# and stay behind. They share the cache of this checkout instead, which build-release.sh locks per build.
export RELEASE_CACHE=${RELEASE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/myapp-release/simulation-$(printf %s "$root" | sha256sum | cut -c 1-8)}

compose() { docker compose -f "$here/compose.yml" "$@"; }
vps() { compose exec -T vps "$@"; }
# How often Caddy took a new configuration since it started: one more after each reload that changed something. A
# request with the configuration Caddy already runs ends in "load complete" as well, after "config is unchanged".
caddy_loads() {
    local journal
    journal=$(vps journalctl -u caddy -o cat --no-pager)
    echo $(($(grep -c '"msg":"load complete"' <<< "$journal") - $(grep -c '"msg":"config is unchanged"' <<< "$journal")))
}
client() { compose exec -T client "$@"; }
step() { printf '\n## %s\n\n' "$*"; }
show() { printf '$ %s\n' "$*"; "$@"; }
fail() {
    echo "FAILED: $*" >&2
    exit 1
}

teardown() {
    rm -f -- "$SIM_WORK/users-create.txt" "$SIM_WORK/otpauth" "$SIM_WORK/totp-step"
    if [[ ${KEEP:-} != 1 ]]; then
        compose down -v --rmi local >/dev/null 2>&1 || true
    else
        echo "Kept. Remove it with: docker compose -p ${COMPOSE_PROJECT_NAME:-deploy-sim} down -v"
    fi
}

# A release of HEAD, or of HEAD plus one migration, built in a throwaway worktree and copied to $SIM_WORK/releases.
build_release() {
    local label=$1 migration=${2:-}
    local tree
    tree=$(mktemp -d)
    git -C "$root" worktree add --quiet --detach "$tree" HEAD
    if [[ -n $migration ]]; then
        printf '%s\n' "$migration" > "$tree/database/migrations/2099_01_01_000000_${label}_probe.rs"
        git -C "$tree" add database/migrations
        git -C "$tree" -c user.name=simulation -c user.email=simulation@localhost commit --quiet -m "$label probe"
    fi
    if ! "$tree/deploy/build-release.sh" myapp > "$SIM_WORK/build-$label.log" 2>&1; then
        git -C "$root" worktree remove --force "$tree"
        fail "building $label, see $SIM_WORK/build-$label.log"
    fi
    install -d "$SIM_WORK/releases"
    cp "$tree"/dist/myapp-*.tar.zst* "$SIM_WORK/releases/"
    basename "$tree"/dist/myapp-*.tar.zst > "$SIM_WORK/releases/$label"
    git -C "$root" worktree remove --force "$tree"
}

release() { cat "$SIM_WORK/releases/$1"; }
revision() { local name; name=$(release "$1"); name=${name#myapp-}; echo "${name%.tar.zst}"; }

# Uploads a release as the app's deploy user and runs its deploy command, as deploy/README.md shows.
deploy() {
    local name app=${2:-myapp}
    name=$(release "$1")
    client sh -c "ssh -i /root/.ssh/$app deploy-$app@$domain upload $name < /sim/releases/$name \
        && ssh -i /root/.ssh/$app deploy-$app@$domain upload $name.sha256 < /sim/releases/$name.sha256"
    as_deployer "$app" deploy "$name"
}
# Over ssh with the app's deploy key, which runs nothing but <app>-ssh.
as_deployer() { local app=$1; shift; client ssh -i "/root/.ssh/$app" "deploy-$app@$domain" "$@"; }
# As if the deploy login had a shell after all: what stands behind the key has to hold on its own.
as_login() { local app=$1; shift; vps runuser -u "deploy-$app" -- "$@"; }

https() { client curl -sS --cacert /root/pebble-root.pem "$@"; }
status() { client curl -s --cacert /root/pebble-root.pem -o /dev/null -w '%{http_code}' "https://${2:-$domain}$1" || true; }
current() { vps cat "/srv/${1:-myapp}/current/REVISION"; }
setup_server() {
    vps env ACME_EMAIL="${2:-ops@$domain}" ACME_CA=https://pebble:14000/dir ADMIN_USER=admin TIMEZONE=Europe/Berlin \
        ADMIN_KEY="$(cat "$SIM_WORK/admin.pub")" "${1:-/root/deploy}/setup-server.sh"
}
add_app() {
    local app=$1 app_domain=$2 port=$3 folder=${4:-/root/deploy}
    vps env APP_NAME="$app" APP_DOMAIN="$app_domain" APP_PORT="$port" APP_BINARY=myapp \
        DEPLOY_KEY="$(cat "$SIM_WORK/$app.pub" 2>/dev/null || cat "$SIM_WORK/myapp.pub")" "$folder/add-app.sh"
}
# Asks the app over HTTPS for 40 s, from now on, and writes how many answers were not 200 to $SIM_WORK/$2.
keep_asking() {
    client sh -c "end=\$((\$(date +%s) + 40)); ok=0; bad=0; while [ \$(date +%s) -lt \$end ]; do
        c=\$(curl -s -o /dev/null -w '%{http_code}' --max-time 25 --cacert /root/pebble-root.pem https://$1/up)
        [ \"\$c\" = 200 ] && ok=\$((ok+1)) || bad=\$((bad+1)); sleep 0.1; done; echo \"$1: \$ok answered 200, \$bad did not\"" > "$SIM_WORK/$2" &
}
none_failed() { grep -q ', 0 did not$' "$SIM_WORK/$1" || fail "$(cat "$SIM_WORK/$1")"; }

# A token, code or secret a client put into the URL by mistake stays out of Caddy's access log, however it's spelled.
check_log_keeps_no_secrets() {
    local marker=leak-$RANDOM$RANDOM path
    for path in "/mcp?access_token=" "/oauth/token?Client_Secret=" "/login?state=x&code=" "/login?a=1;TOKEN=" \
        "/login?next=%2Fx%3Ftoken%3D"; do
        status "$path$marker" > /dev/null
    done
    sleep 2
    local log
    log=$(vps journalctl -u caddy --since "-5min" --no-pager -o cat)
    if grep -F "$marker" <<< "$log"; then
        fail "Caddy's access log kept a secret from the URL"
    fi
    # An empty journal would pass as well, so the requests have to be in it, blacked out.
    if ! grep -qF 'access_token=REDACTED' <<< "$log"; then
        fail "Caddy's access log doesn't show the requests at all"
    fi
    echo "   secrets in the URL, five spellings: blacked out in Caddy's access log"
}

# A host no app serves, over the TLS connection of one that is served or over plain HTTP, and one app's host over the
# other's TLS connection: each gets 421 Misdirected Request, not an empty 200 and not the other app.
check_misdirected_refused() {
    local code
    code=$(client curl -s -o /dev/null -w '%{http_code}' -H 'Host: foreign.test' "http://$domain/up" || true)
    [[ $code == 421 ]] || fail "a foreign host over HTTP got $code, not 421"
    for host in foreign.test "$second_domain"; do
        code=$(https -s -o /dev/null -w '%{http_code}' -H "Host: $host" "https://$domain/up" || true)
        [[ $code == 421 ]] || fail "$host over the TLS connection of $domain got $code, not 421"
    done
    if https -s -o /dev/null --connect-to "foreign.test:443:$domain:443" https://foreign.test/up 2>/dev/null; then
        fail "Caddy finished a TLS handshake for a name no app has"
    fi
    code=$(client curl -s -o /dev/null -w '%{http_code}' "http://$domain/up" || true)
    [[ $code == 308 && $(status /up) == 200 && $(status /up "$second_domain") == 200 ]] ||
        fail "the apps' own hosts no longer answer as before"
    echo "   a foreign host over HTTP and over an app's TLS connection, the other app's host over it: 421;"
    echo "   a name no app has: no TLS handshake; the apps' own hosts: 308 to HTTPS, 200"
}

# The deploy key uploads, deploys and rolls back; a stolen one does nothing else.
check_key_runs_nothing_else() {
    if as_deployer "$second" id >/dev/null 2>&1; then fail "the deploy key of $second runs a command of its choice"; fi
    if client scp -q -i "/root/.ssh/$second" /etc/hostname "deploy-$second@$domain:/srv/$second/incoming/" 2>/dev/null; then
        fail "the deploy key of $second copies files with scp"
    fi
    if client sh -c "echo ls | sftp -b - -i /root/.ssh/$second deploy-$second@$domain" >/dev/null 2>&1; then
        fail "the deploy key of $second opens sftp"
    fi
    if as_deployer "$second" upload ../shared/.env < /dev/null 2>/dev/null; then fail "the deploy key of $second uploads outside incoming"; fi
    if as_deployer "$second" "deploy myapp-aaaaaaaaaaaa.tar.zst; id" 2>/dev/null; then fail "the deploy key of $second runs a second command"; fi
    if as_deployer "$second" rollback now 2>/dev/null; then fail "the deploy key of $second passes arguments on to rollback"; fi
    if as_deployer "$second" $'upload myapp-aaaaaaaaaaa1.tar.zst\nid' < /dev/null 2>/dev/null; then
        fail "the deploy key of $second runs a command with a line break in it"
    fi
    echo "   the deploy key of $second runs id, scp, sftp, an upload outside incoming, a second command, rollback with an argument, a line break: refused"
}

# Uploads under ever new names: incoming keeps only the last release and its checksum, so the key can't fill the disk.
check_incoming_keeps_one() {
    local hash name left
    for hash in aaaaaaaaaaa1 aaaaaaaaaaa2 aaaaaaaaaaa3; do
        name=myapp-$hash.tar.zst
        client sh -c "head -c 1048576 /dev/urandom | ssh -i /root/.ssh/$second deploy-$second@$domain upload $name \
            && echo 0 | ssh -i /root/.ssh/$second deploy-$second@$domain upload $name.sha256"
    done
    # Everything but the upload lock, which stays; a half upload (.upload.*) would show up here too.
    left=$(vps sh -c "ls -A /srv/$second/incoming | grep -vx .upload.lock" | tr '\n' ' ')
    vps sh -c "rm -f /srv/$second/incoming/myapp-aaaaaaaaaaa*"
    [[ $left == "$name $name.sha256 " ]] || fail "three uploads under three names left in incoming: $left"
    echo "   three uploads under three names: incoming keeps $left"
    # One upload at a time: a slow one holds the next back.
    client sh -c "(sleep 6; echo x) | ssh -i /root/.ssh/$second deploy-$second@$domain upload myapp-aaaaaaaaaaa4.tar.zst" &
    local slow=$!
    sleep 3
    if client sh -c "echo x | ssh -i /root/.ssh/$second deploy-$second@$domain upload myapp-aaaaaaaaaaa5.tar.zst" 2>/dev/null; then
        fail "two uploads ran at once"
    fi
    wait "$slow"
    vps sh -c "rm -f /srv/$second/incoming/myapp-aaaaaaaaaaa*"
    echo "   a second upload while one runs: refused"
}

# Neither the key nor the folder it sits in, nor the shell's start files, can the login change.
check_key_stays_roots() {
    local home=/home/deploy-$second
    if as_login "$second" sh -c "echo x > $home/.ssh/authorized_keys || mv $home/.ssh $home/.ssh-old || echo x >> $home/.bashrc" 2>/dev/null; then
        fail "deploy-$second changes what its key may run"
    fi
    echo "   deploy-$second changes what its key may run: refused"
}

# Whatever deploy-$second can open or create of the deploy lock of myapp, the old place in /run/lock
# included, it holds: myapp-rollback must still get past the lock, to its own answer.
check_lock_is_own() {
    local out
    as_login "$second" bash -c 'for f in /run/lock/myapp-deploy.lock /srv/myapp/.deploy.lock; do
        (flock -n 9 && sleep 20) 9< "$f" 2>/dev/null &
        (flock -n 9 && sleep 20) 9>> "$f" 2>/dev/null &
    done
    wait' &
    sleep 2
    out=$(vps myapp-rollback 2>&1 || true)
    vps pkill -u "deploy-$second" -x sleep || true
    wait
    vps rm -f /run/lock/myapp-deploy.lock
    [[ $out == *"No previous release"* || $out == *"== back from"* ]] || fail "deploy-$second keeps myapp from rolling back: $out"
    echo "   deploy-$second holds the deploy lock of myapp: it can't, myapp-rollback says: $out"
}

# A link in the login's own incoming, deployed as $1 (a release name) pointing to $2: root must not follow it.
deploy_a_link() {
    local name=$1 target=$2 incoming=/srv/$second/incoming
    as_login "$second" sh -c "cd $incoming && ln -sf $target $name && echo 0 > $name.sha256"
    if as_login "$second" timeout 30 sudo -n "/usr/local/sbin/$second-deploy" "$name" 2>"$SIM_WORK/refused.txt"; then
        fail "a link to $target was deployed"
    fi
    vps rm -f "$incoming/$name" "$incoming/$name.sha256"
}

# To /dev/zero it would fill the disk every app and the database live on.
check_link_to_dev_zero() {
    deploy_a_link myapp-bbbbbbbbbbbb.tar.zst /dev/zero
    grep -q 'larger than 256 MiB' "$SIM_WORK/refused.txt" || fail "a link to /dev/zero: $(tail -3 "$SIM_WORK/refused.txt")"
    if grep -q . <<< "$(vps find /var/tmp -mindepth 1 -maxdepth 1 -name 'tmp.*')"; then fail "the refused upload left a copy in /var/tmp"; fi
    echo "   a link to /dev/zero: $(tail -1 "$SIM_WORK/refused.txt")"
}

# To another app's files it would let root read them for the login.
check_link_to_foreign_file() {
    deploy_a_link myapp-cccccccccccc.tar.zst /srv/myapp/shared/.env
    grep -q 'Permission denied' "$SIM_WORK/refused.txt" || fail "a link to another app's .env: $(tail -3 "$SIM_WORK/refused.txt")"
    echo "   a link to the .env of myapp: $(tail -1 "$SIM_WORK/refused.txt")"
}

# Names the server already uses: a user (postgres), one kept for a program (caddy), a folder in /etc (ssl).
check_taken_names() {
    local name folder=${1:-/root/deploy}
    for name in postgres caddy ssl; do
        if add_app "$name" "$name.test" 8002 "$folder" >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "an app named $name"; fi
        echo "   APP_NAME=$name: $(tail -1 "$SIM_WORK/refused.txt")"
    done
}

# A step after the Caddy site fails, here a sudo rule visudo refuses: the new site goes again.
check_site_goes_on_failure() {
    vps sh -c "rm -rf /root/deploy-broken && cp -a ${1:-/root/deploy} /root/deploy-broken && echo 'no sudo rule' > /root/deploy-broken/server/sudoers"
    if add_app fourth fourth.test 8003 /root/deploy-broken >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "a broken sudo rule was taken"; fi
    vps test ! -e /etc/caddy/apps/fourth.caddy || fail "the site of a half set up app stayed in /etc/caddy/apps"
    echo "   a step after the site fails: the new site is gone again"
    vps sh -c 'userdel -r deploy-fourth; userdel fourth; groupdel fourth; rm -rf /root/deploy-broken /etc/fourth /srv/fourth \
        /home/deploy-fourth /usr/local/sbin/fourth-*; runuser -u postgres -- dropdb fourth; runuser -u postgres -- dropuser fourth' \
        >/dev/null 2>&1 || true
}

# What the running Caddy serves, from its admin API: a file in /etc/caddy alone doesn't show it.
caddy_runs() { vps curl -fsS --unix-socket /run/caddy/admin.sock http://localhost/config/; }

# A run that stops after it wrote a changed configuration, then one that goes through: the running Caddy takes the
# change, though the files were the same before and after the second run.
check_stopped_run_is_taken() {
    local folder=${1:-/root/deploy}
    vps systemctl stop postgresql
    if add_app "$second" moved.test 8001 "$folder" > "$SIM_WORK/stopped-add-app.log" 2>&1; then
        vps systemctl start postgresql
        fail "add-app.sh went through without its database"
    fi
    vps systemctl start postgresql
    add_app "$second" moved.test 8001 "$folder" >> "$SIM_WORK/stopped-add-app.log" 2>&1 ||
        fail "add-app.sh after a stopped run, see $SIM_WORK/stopped-add-app.log"
    grep -q '"moved.test"' <<< "$(caddy_runs)" || fail "add-app.sh after a stopped run: the running Caddy doesn't serve moved.test"
    echo "   add-app.sh stops at the database with a new domain, then goes through: Caddy serves moved.test"
    vps sh -c "cp -a $folder /root/deploy-stops && sed -i 's/^systemctl enable caddy$/exit 1/' /root/deploy-stops/setup-server.sh"
    if setup_server /root/deploy-stops ops@moved.test > "$SIM_WORK/stopped-setup.log" 2>&1; then
        fail "the setup-server.sh that stops went through"
    fi
    vps rm -rf /root/deploy-stops
    setup_server "$folder" ops@moved.test >> "$SIM_WORK/stopped-setup.log" 2>&1 ||
        fail "setup-server.sh after a stopped run, see $SIM_WORK/stopped-setup.log"
    grep -q '"ops@moved.test"' <<< "$(caddy_runs)" ||
        fail "setup-server.sh after a stopped run: the running Caddy doesn't have the new ACME address"
    echo "   setup-server.sh stops after writing a new ACME address, then goes through: Caddy has it"
    { setup_server "$folder" && add_app "$second" "$second_domain" 8001 "$folder"; } >> "$SIM_WORK/stopped-setup.log" 2>&1 ||
        fail "setting $second and the ACME address back, see $SIM_WORK/stopped-setup.log"
    local running
    running=$(caddy_runs)
    if ! grep -q "\"$second_domain\"" <<< "$running" || grep -q moved.test <<< "$running"; then
        fail "the running Caddy didn't take $second_domain and ops@$domain back"
    fi
}

# A CI runner that died mid-upload would otherwise hold its app's upload lock for the kernel's two hours.
check_silent_clients_dropped() {
    local alive
    alive=$(vps sshd -T | grep -E '^clientalive(interval|countmax) ' | tr '\n' ' ')
    [[ $alive == "clientaliveinterval 30 clientalivecountmax 4 " ]] || fail "sshd keeps silent clients: $alive"
    echo "a client that went silent: dropped after 2 minutes ($alive)"
}

main() {
    git -C "$root" diff --quiet HEAD || fail "the working tree has changes; releases are built from commits"
    trap teardown EXIT
    echo "work folder: $SIM_WORK"

    step "Releases"
    build_release v1
    build_release v2 'use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'"'"'_>) -> laravel::Result<()> {
    tx.schema()
        .create("deploy_probes", |table| {
            table.id();
            table.string("note").nullable();
        })
        .await
}'
    build_release broken 'use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'"'"'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("a_table_that_does_not_exist", |table| {
            table.string("note").nullable();
        })
        .await
}'
    ls -l "$SIM_WORK/releases"

    step "A fresh Ubuntu 26.04, a Storage Box, an ACME server and a client"
    for key in admin myapp "$second" backup; do
        rm -f -- "$SIM_WORK/${key:?}" "$SIM_WORK/$key.pub"
        ssh-keygen -q -t ed25519 -N "" -C "$key@simulation" -f "$SIM_WORK/$key"
        chmod 644 "$SIM_WORK/$key"
    done
    compose up -d --build --quiet-pull
    vps systemctl is-system-running --wait || true
    # Only here: the test ACME server's own HTTPS certificate is signed by a CA no system trusts.
    compose cp pebble:/test/certs/pebble.minica.pem "$SIM_WORK/pebble-minica.pem"
    vps cp /sim/pebble-minica.pem /usr/local/share/ca-certificates/pebble-minica.crt
    vps update-ca-certificates >/dev/null

    step "Setting the server up, then two apps (deploy/README.md, 2 and 2b)"
    echo "as Hetzner hands it out:"
    show vps sh -c 'readlink -f /usr/bin/sudo; dpkg -s snapd | grep ^Status'
    compose cp "$root/deploy" vps:/root/
    setup_server > "$SIM_WORK/setup.log" 2>&1 || fail "setup-server.sh, see $SIM_WORK/setup.log"
    add_app myapp "$domain" 8000 >> "$SIM_WORK/setup.log" 2>&1 || fail "add-app.sh myapp, see $SIM_WORK/setup.log"
    caddy_pid=$(vps systemctl show -p MainPID --value caddy)
    add_app "$second" "$second_domain" 8001 >> "$SIM_WORK/setup.log" 2>&1 || fail "add-app.sh $second, see $SIM_WORK/setup.log"
    # A restart of Caddy leaves every app without an answer for a moment: here a fraction of a second, which a client
    # rarely hits, on a real server some 5 s. Its process staying the same is what shows the reload.
    [[ $(vps systemctl show -p MainPID --value caddy) == "$caddy_pid" ]] ||
        fail "add-app.sh restarted Caddy for $second, which leaves every app without an answer, instead of reloading it"
    grep '^==\|^   ' "$SIM_WORK/setup.log"
    echo "after the setup:"
    show vps sh -c 'readlink -f /usr/bin/sudo; dpkg -s snapd 2>&1 | head -1; systemctl is-active ssh.socket'
    # Only here: mail goes to Mailpit instead of the installation's SMTP server.
    for app in myapp "$second"; do
        vps sed -i -e 's/^MAIL_HOST=.*/MAIL_HOST=mailpit/' -e 's/^MAIL_PORT=.*/MAIL_PORT=1025/' "/srv/$app/shared/.env"
    done

    step "Backups to the Storage Box (deploy/README.md, 6)"
    vps install -d -m 700 /root/.ssh
    vps install -m 600 /sim/backup /root/.ssh/storagebox
    vps sh -c 'printf "Host storagebox\n    HostName storagebox\n    Port 2222\n    User backup\n    IdentityFile /root/.ssh/storagebox\n    StrictHostKeyChecking accept-new\n" > /root/.ssh/config'
    for app in myapp "$second"; do
        vps sh -c "openssl rand -base64 32 > /etc/$app/restic-password && chmod 600 /etc/$app/restic-password"
        vps sh -c "printf 'RESTIC_REPOSITORY=sftp:storagebox:$app\nRESTIC_PASSWORD_FILE=/etc/$app/restic-password\n' > /etc/$app/backup.env && chmod 600 /etc/$app/backup.env"
        vps sh -c "set -a; . /etc/$app/backup.env; restic init"
    done
    loads_before=$(caddy_loads)
    {
        setup_server && add_app myapp "$domain" 8000 && add_app "$second" "$second_domain" 8001
    } > "$SIM_WORK/setup-again.log" 2>&1 || fail "the setup a second time, see $SIM_WORK/setup-again.log"
    [[ $(caddy_loads) == "$loads_before" ]] || fail "the setup a second time reloaded Caddy, though nothing changed"
    echo "the setup a second time: Caddy left alone"
    show vps systemctl is-enabled myapp-backup.timer "$second-backup.timer"

    step "The client"
    client install -d -m 700 /root/.ssh
    for key in admin myapp "$second"; do client install -m 600 "/sim/$key" "/root/.ssh/$key"; done
    client sh -c 'printf "StrictHostKeyChecking accept-new\n" > /root/.ssh/config'
    client sh -c 'curl -sS --cacert /sim/pebble-minica.pem https://pebble:15000/roots/0 > /root/pebble-root.pem'

    step "First deploy: v1 ($(release v1))"
    deploy v1
    [[ $(status /up) == 200 ]] || fail "/up after the first deploy"
    vps systemctl is-active --quiet myapp-schedule.timer || fail "the scheduler does not run after the first deploy"
    show current

    step "1. HTTPS from a real ACME exchange, with the app's security headers"
    show https -I "https://$domain/login"
    headers=$(https -I "https://$domain/login")
    grep -qi '^strict-transport-security: max-age=' <<< "$headers" || fail "no HSTS"
    grep -qi "^content-security-policy: .*nonce-" <<< "$headers" || fail "no CSP with a nonce"
    grep -qi '^x-content-type-options: nosniff' <<< "$headers" || fail "no nosniff"
    check_log_keeps_no_secrets
    show client curl -sS -o /dev/null -w 'http:// answers %{http_code}, to %{redirect_url}\n' "http://$domain/login"
    show client sh -c "openssl s_client -connect $domain:443 -servername $domain </dev/null 2>/dev/null | openssl x509 -noout -issuer -subject -dates" || true
    https -sS -o /dev/null -w '/login over HTTP/%{http_version}\n' "https://$domain/login"

    step "2. Restarted after a crash"
    for unit in myapp-web myapp-queue; do
        pid=$(vps systemctl show -P MainPID "$unit")
        show vps kill -9 "$pid"
        sleep 4
        show vps systemctl show -P NRestarts "$unit"
        [[ $(vps systemctl is-active "$unit") == active ]] || fail "$unit did not come back"
    done
    [[ $(status /up) == 200 ]] || fail "/up after the crashes"
    echo "/up: 200"

    step "1b. The second app beside it: $second on $second_domain ($(release v1))"
    deploy v1 "$second"
    [[ $(status /up "$second_domain") == 200 ]] || fail "/up of $second"
    check_misdirected_refused
    show client sh -c "openssl s_client -connect $second_domain:443 -servername $second_domain </dev/null 2>/dev/null | openssl x509 -noout -issuer -ext subjectAltName"
    show vps ss -ltnH 'sport = :8000 or sport = :8001'
    echo "what one app may not do to the other:"
    if vps runuser -u second_app -- cat /srv/myapp/shared/.env >/dev/null 2>&1; then fail "$second reads the .env of myapp"; fi
    echo "   $second reads the .env of myapp: refused"
    if vps runuser -u second_app -- psql -h /run/postgresql -tAc 'SELECT 1' myapp >/dev/null 2>&1; then fail "the user of $second gets into the database of myapp"; fi
    echo "   the database user of $second connects to myapp: refused"
    if vps runuser -u myapp -- ls "/srv/$second/shared/storage" >/dev/null 2>&1; then fail "myapp sees the files of $second"; fi
    echo "   myapp lists the files of $second: refused"
    check_key_runs_nothing_else
    check_incoming_keeps_one
    echo "and as if deploy-$second had a shell:"
    if as_login "$second" sudo -n myapp-rollback 2>/dev/null; then fail "deploy-$second may roll back myapp"; fi
    echo "   deploy-$second, sudo myapp-rollback: refused"
    if as_login "$second" touch /srv/myapp/incoming/foreign 2>/dev/null; then fail "deploy-$second uploads to myapp"; fi
    echo "   deploy-$second uploads to myapp: refused"
    check_key_stays_roots
    check_lock_is_own

    step "1c. add-app.sh refuses what would break the others"
    if add_app third "$second_domain" 8002 >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "a second app on $second_domain"; fi
    echo "   same domain as $second: $(cat "$SIM_WORK/refused.txt")"
    if add_app third third.test 8000 >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "a second app on port 8000"; fi
    echo "   same port as myapp: $(cat "$SIM_WORK/refused.txt")"
    if add_app Third third.test 8002 >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "an app named Third"; fi
    echo "   a name that is no system user: $(cat "$SIM_WORK/refused.txt")"
    check_taken_names
    # A site Caddy cannot read: the running Caddy keeps the others, and the site does not stay behind.
    vps sh -c 'rm -rf /root/deploy-broken && cp -a /root/deploy /root/deploy-broken && echo "@DOMAIN@ { reverse_proxy {" > /root/deploy-broken/app.caddy'
    if add_app third third.test 8002 /root/deploy-broken >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "a broken Caddy site was taken"; fi
    echo "   a broken Caddy site: $(tail -1 "$SIM_WORK/refused.txt")"
    vps test ! -e /etc/caddy/apps/third.caddy || fail "the broken site stayed in /etc/caddy/apps"
    leftovers='id third || id deploy-third || id ssl || id deploy-postgres || test -e /etc/third || test -e /srv/third'
    for name in third postgres caddy ssl; do leftovers+=" || test -e /etc/caddy/apps/$name.caddy"; done
    if vps sh -c "$leftovers" >/dev/null 2>&1; then
        fail "the refused app left something behind"
    fi
    [[ $(vps systemctl is-active caddy) == active && $(status /up) == 200 && $(status /up "$second_domain") == 200 ]] ||
        fail "the others stopped answering"
    echo "   Caddy still runs, myapp and $second answer, nothing of third was set up"
    check_site_goes_on_failure
    check_stopped_run_is_taken
    # Even a reload can drop a request that arrives at the very moment of the switch: on a real server, two of three
    # reloads cost one request each. A run that changes nothing leaves Caddy alone.
    echo "adding an app again, while myapp is asked all the time:"
    loads_before=$(caddy_loads)
    keep_asking "$domain" during-add-app.txt
    add_app "$second" "$second_domain" 8001 > "$SIM_WORK/add-app-again.log" 2>&1 ||
        fail "add-app.sh again for $second, see $SIM_WORK/add-app-again.log"
    [[ $(caddy_loads) == "$loads_before" ]] || fail "add-app.sh reloaded Caddy, though the site stayed the same"
    wait
    none_failed during-add-app.txt
    echo "   Caddy left alone; $(cat "$SIM_WORK/during-add-app.txt")"

    step "2b. The nightly reboot an update asks for, and everything back after it"
    show vps apt-config dump Unattended-Upgrade::Automatic-Reboot Unattended-Upgrade::Automatic-Reboot-Time
    vps sh -c 'apt-get update -qq >/dev/null 2>&1; unattended-upgrade >/dev/null 2>&1 || true'
    if vps test -e /var/run/reboot-required; then
        echo "the updates just installed asked for a reboot themselves"
    elif vps test -e /run/systemd/shutdown/scheduled; then
        fail "a reboot was scheduled without /var/run/reboot-required"
    else
        echo "without /var/run/reboot-required: no reboot scheduled"
    fi
    vps touch /var/run/reboot-required
    vps sh -c 'unattended-upgrade >/dev/null 2>&1 || true'
    scheduled=$(vps sed -n 's/^USEC=//p' /run/systemd/shutdown/scheduled || true)
    [[ -n $scheduled ]] || fail "no reboot scheduled after an update that needs one"
    at=$(TZ=Europe/Berlin date -d "@$((scheduled / 1000000))" '+%H:%M')
    echo "with /var/run/reboot-required: reboot scheduled for $(TZ=Europe/Berlin date -d "@$((scheduled / 1000000))" '+%F %H:%M %Z'), server clock: $(vps date '+%Z')"
    [[ $at == 04:00 ]] || fail "the reboot is scheduled for $at, not 04:00"
    # The container cannot wait for 04:00: it reboots now, as the server would then.
    vps shutdown -c
    compose restart vps
    sleep 3
    for _ in $(seq 60); do [[ $(status /up) == 200 && $(status /up "$second_domain") == 200 ]] && break; sleep 1; done
    [[ $(status /up) == 200 ]] || fail "/up after the reboot"
    [[ $(status /up "$second_domain") == 200 ]] || fail "/up of $second after the reboot"
    show vps systemctl is-active myapp-web myapp-queue myapp-schedule.timer \
        "$second-web" "$second-queue" "$second-schedule.timer" caddy postgresql

    step "3. Migration on deploy: v2 ($(release v2)), while a client keeps asking both apps"
    keep_asking "$domain" during-deploy.txt
    keep_asking "$second_domain" during-deploy-second.txt
    sleep 3
    start=$(date +%s%N)
    deploy v2
    echo "deploy took $((($(date +%s%N) - start) / 1000000)) ms"
    wait
    cat "$SIM_WORK/during-deploy.txt" "$SIM_WORK/during-deploy-second.txt"
    none_failed during-deploy-second.txt
    show vps runuser -u postgres -- psql -tA myapp -c '\d deploy_probes'
    show current

    step "3b. A release whose migration fails leaves the running one alone ($(release broken))"
    if deploy broken; then fail "the broken release was deployed"; fi
    [[ $(current) == "$(release v2 | sed 's/myapp-//; s/.tar.zst//')" ]] || fail "current moved"
    [[ $(status /up) == 200 ]] || fail "/up after the failed deploy"
    echo "current is still $(current), /up: 200"

    step "4. Queue and scheduler"
    show vps systemctl list-timers myapp-schedule.timer --no-pager
    sleep 65
    show vps journalctl -u myapp-schedule.service --since "-2min" --no-pager -o cat
    echo "the first super admin, as deploy/README.md shows:"
    vps sh -c "cd /srv/myapp/current && runuser -u myapp -- ./myapp users:create probe@$domain --name Probe" \
        | tee "$SIM_WORK/users-create.txt" | sed -E 's/#token=[^&]+/#token=REDACTED/'
    link=$(grep -o "https://$domain/reset-password#[^[:space:]]*" "$SIM_WORK/users-create.txt") || fail "users:create showed no link"
    first_password=$(client python3 -c 'import json, sys, urllib.parse
fields = dict(urllib.parse.parse_qsl(sys.argv[1].split("#", 1)[1]))
print(json.dumps({"token": fields["token"], "email": fields["email"], "first": True,
    "password": sys.argv[2], "password_confirmation": sys.argv[2]}))' "$link" "correct horse battery")
    client browser fresh
    echo "first password through the link: $(client browser send PUT /reset-password "$first_password")"
    # The code of the authenticator app the probe set up, as any app computes it (RFC 6238). The app takes each time
    # step once (replay protection), and the backup restored later remembers the step that turned the factor on: a
    # code waits for a step the probe has not used yet.
    totp() {
        local period used step
        period=$(grep -oP '[?&]period=\K[0-9]+' "$SIM_WORK/otpauth" || echo 30)
        used=$(cat "$SIM_WORK/totp-step" 2>/dev/null || echo 0)
        while step=$(($(date +%s) / period)); ((step <= used)); do sleep 1; done
        echo "$step" > "$SIM_WORK/totp-step"
        client python3 -c 'import base64, hashlib, hmac, struct, sys, urllib.parse
query = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(sys.argv[1]).query))
key = base64.b32decode(query["secret"] + "=" * (-len(query["secret"]) % 8))
digits = int(query.get("digits", 6))
mac = hmac.new(key, struct.pack(">Q", int(sys.argv[2])), getattr(hashlib, query.get("algorithm", "SHA1").lower())).digest()
offset = mac[-1] & 15
print(str((struct.unpack(">I", mac[offset:offset + 4])[0] & 0x7FFFFFFF) % 10**digits).zfill(digits))' "$(cat "$SIM_WORK/otpauth")" "$step"
    }
    login() {
        client browser fresh
        signed_in=$(client browser send POST /login "{\"email\": \"probe@$domain\", \"password\": \"correct horse battery\"}")
        echo "sign-in: $signed_in"
        if [[ $signed_in == *two-factor-challenge* ]]; then
            echo "second factor: $(client browser send POST /two-factor-challenge "{\"code\": \"$(totp)\"}")"
        fi
    }
    profile() {
        local answer
        answer=$(client browser get /profile)
        echo "profile page: $answer"
        [[ $answer == 200 ]] || fail "the probe could not sign in"
    }
    login
    asked=$(client browser where /profile)
    echo "profile page before the second factor: $asked"
    [[ $asked == *profile/security* ]] || fail "the app let a super admin in without a second factor"
    echo "a super admin sets up a second factor first, as the app asks of everyone who manages others:"
    echo "password confirmed: $(client browser call POST /profile/confirm-password '{"password": "correct horse battery"}' | tail -1)"
    echo "setup started: $(client browser call POST /profile/two-factor | tail -1)"
    client browser call GET /profile/two-factor | head -n -1 | client jq -r .setup.otpauth_url > "$SIM_WORK/otpauth"
    grep -q '^otpauth://' "$SIM_WORK/otpauth" || fail "no setup to scan"
    echo "second factor on: $(client browser call PUT /profile/two-factor "{\"code\": \"$(totp)\"}" | tail -1)"
    profile
    echo "test mail (mail works, so password reset opens): $(client browser send POST /super-admin/test-mail)"
    client browser fresh
    echo "reset link asked for as a guest: $(client browser send POST /forgot-password "{\"email\": \"probe@$domain\"}")"
    mails() { client sh -c "curl -s 'http://mailpit:8025/api/v1/search?query=to:probe@$domain' | jq -r '.messages[].Subject'"; }
    arrived() { [[ $(mails) == *Testmail* && $(mails) == *"Neues Passwort"* ]]; }
    for _ in $(seq 30); do arrived && break; sleep 1; done
    echo "mails in Mailpit for probe@$domain, among them the test mail sent at once and the reset link by the worker:"
    mails
    arrived || fail "the test mail or the reset mail did not arrive"
    show vps runuser -u myapp -- psql -tA myapp -c "SELECT 'jobs waiting: ' || count(*) FROM jobs"

    step "5. Backup and restore, for real, while $second keeps answering"
    keep_asking "$second_domain" during-restore-second.txt
    vps sh -c 'echo "a file the app keeps" > /srv/myapp/shared/storage/app/probe.txt && chown myapp: /srv/myapp/shared/storage/app/probe.txt'
    show vps systemctl start myapp-backup.service
    show vps journalctl -u myapp-backup.service --no-pager -o cat -n 8
    echo "the disaster: the database and the file are gone"
    vps systemctl stop myapp-web myapp-queue myapp-schedule.timer
    vps runuser -u postgres -- dropdb --force myapp
    vps runuser -u postgres -- createdb --owner myapp myapp
    vps rm /srv/myapp/shared/storage/app/probe.txt
    vps systemctl start myapp-web myapp-queue myapp-schedule.timer
    echo "sign-in on the empty database: $(client browser send POST /login "{\"email\": \"probe@$domain\", \"password\": \"correct horse battery\"}")"
    show vps myapp-restore
    show vps cat /srv/myapp/shared/storage/app/probe.txt
    for _ in $(seq 30); do [[ $(status /up) == 200 ]] && break; sleep 1; done
    login
    profile
    wait
    cat "$SIM_WORK/during-restore-second.txt"
    none_failed during-restore-second.txt

    step "5b. $second backs up and restores its own, while myapp keeps answering"
    keep_asking "$domain" during-second-restore.txt
    vps sh -c "echo 'a file of $second' > /srv/$second/shared/storage/app/probe.txt && chown second_app: /srv/$second/shared/storage/app/probe.txt"
    show vps systemctl start "$second-backup.service"
    vps rm "/srv/$second/shared/storage/app/probe.txt"
    show vps "$second-restore"
    show vps cat "/srv/$second/shared/storage/app/probe.txt"
    vps test -e /srv/myapp/shared/storage/app/probe.txt || fail "the restore of $second touched myapp"
    show vps sh -c "set -a; . /etc/$second/backup.env; restic snapshots --compact | tail -3"
    wait
    cat "$SIM_WORK/during-second-restore.txt"
    none_failed during-second-restore.txt

    step "6. Back to the previous release"
    show vps readlink /srv/myapp/current /srv/myapp/previous
    vps rm -f /srv/myapp/incoming/"$(release broken)" /srv/myapp/incoming/"$(release broken)".sha256
    as_deployer myapp rollback
    show current
    [[ $(status /login) == 200 ]] || fail "/login after going back"
    echo "/login: 200 on $(current) with the newer database"

    echo "v2 dropped something, say: the database goes back to before v2 too, then v2 comes again"
    show vps myapp-restore "/var/backups/myapp/before-$(revision v2).dump"
    if grep -q . <<< "$(vps runuser -u postgres -- psql -tA myapp -c '\d deploy_probes')"; then
        fail "deploy_probes outlived the restore"
    fi
    echo "deploy_probes: gone"
    deploy v2
    show vps runuser -u postgres -- psql -tA myapp -c '\d deploy_probes'
    [[ $(current) == "$(revision v2)" ]] || fail "v2 again"
    echo "$second goes back on its own, myapp stays on $(current):"
    keep_asking "$domain" during-second-rollback.txt
    deploy v2 "$second"
    as_deployer "$second" rollback
    [[ $(current "$second") == "$(revision v1)" ]] || fail "$second is not back on v1"
    [[ $(current) == "$(revision v2)" ]] || fail "myapp moved with $second"
    echo "$second: $(current "$second"), myapp: $(current)"
    wait
    cat "$SIM_WORK/during-second-rollback.txt"
    none_failed during-second-rollback.txt

    step "7. Guard rails, logs, updates"
    if client ssh -o BatchMode=yes "root@$domain" true 2>/dev/null; then fail "root may log in"; fi
    echo "root over ssh: refused"
    grep -qx 'x11forwarding no' <<< "$(vps sshd -T)" || fail "sshd forwards X11"
    echo "X11 forwarding: off"
    check_silent_clients_dropped
    show client ssh -i /root/.ssh/admin "admin@$domain" sudo -n systemctl is-active caddy
    if as_login myapp sudo -n systemctl stop caddy 2>/dev/null; then fail "deploy may do more than deploy"; fi
    echo "deploy user, sudo systemctl stop caddy: refused"
    if vps runuser -u deploy-myapp -- curl -fs -o /dev/null http://127.0.0.1:2019/config/; then fail "Caddy's admin API is open"; fi
    admin_api=(curl -fs -o /dev/null --unix-socket /run/caddy/admin.sock http://localhost/config/)
    for who in deploy-myapp myapp admin; do
        if vps runuser -u "$who" -- "${admin_api[@]}"; then fail "$who reaches Caddy's admin API"; fi
    done
    vps "${admin_api[@]}" || fail "root does not reach Caddy's admin API"
    echo "Caddy's admin API: no port, its socket only for root and Caddy"
    # A package the deploy user made, holding a device file that root would otherwise create, world-writable.
    evil=myapp-0123456789ab.tar.zst
    vps sh -c "mkdir -p /root/evil/x && mknod -m 666 /root/evil/x/disk b 8 0 && tar --zstd -cf /srv/myapp/incoming/$evil -C /root/evil x \
        && cd /srv/myapp/incoming && sha256sum $evil > $evil.sha256 && chown deploy-myapp: $evil $evil.sha256"
    if as_deployer myapp deploy "$evil"; then fail "a package with a device file was deployed"; fi
    if grep -q . <<< "$(vps find /srv/myapp/releases ! -type f ! -type d ! -type l)"; then fail "a device file was unpacked"; fi
    echo "package with a device file: refused, nothing unpacked"
    echo "links in the incoming of $second, as if its deploy login had a shell:"
    check_link_to_dev_zero
    check_link_to_foreign_file
    status "/reset-password/a-secret-token?email=someone@example.com" >/dev/null
    logged=$(vps journalctl -u caddy -o cat --no-pager | grep -o '"uri":"/reset-password/[^"]*"' | tail -1)
    echo "a reset link in Caddy's log: $logged"
    [[ $logged != *a-secret-token* && $logged != *someone* ]] || fail "the access log keeps reset tokens"
    show vps ufw status
    show vps sh -c 'install --version | head -1; sudo --version | head -1; systemctl is-active ssh.socket; dpkg -s snapd 2>&1 | head -1' 
    show vps systemd-analyze security myapp-web.service --no-pager | tail -1
    show vps journalctl -u myapp-web -n 3 --no-pager -o cat
    show vps journalctl -u caddy -n 1 --no-pager -o cat
    show vps unattended-upgrades --dry-run

    step "8. Measured"
    for unit in myapp-web myapp-queue "$second-web" "$second-queue"; do
        echo "$unit: $(($(vps systemctl show -P MemoryCurrent "$unit") / 1024 / 1024)) MiB"
    done
    https -o /dev/null -w '/login over Caddy: %{time_total} s\n' "https://$domain/login"
    du -h "$SIM_WORK/releases/$(release v1)"
    echo
    echo "PROVEN"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main 2>&1 | tee "$SIM_WORK/proof.log"
    exit "${PIPESTATUS[0]}"
fi
