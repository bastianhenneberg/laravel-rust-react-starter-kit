#!/usr/bin/env bash
# Proves the recipe in deploy/README.md on a throwaway copy of the production setup (compose.yml): sets a fresh Ubuntu
# 26.04 up with setup-server.sh, adds two apps with add-app.sh, rolls releases out the way the README says, and checks
# every promise: HTTPS with the app's security headers, restarts after a crash and after the nightly reboot an update
# asks for, migrations on deploy, a failed deploy leaving the app alone, queue and scheduler, a real backup and restore,
# going back a release, and two apps that neither see nor stop each other. A third app serves tenants: certificates on
# demand for their subdomains and their own domains once DNS proves them, a database and a role each.
#
#   deploy/simulation/prove.sh            # everything is removed at the end
#   KEEP=1 deploy/simulation/prove.sh     # keeps the containers to look around, and says how to remove them
#
# Each run is a Compose project of its own, deploy-sim-<pid> unless COMPOSE_PROJECT_NAME names one, so two runs on one
# machine leave each other's containers alone.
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
export COMPOSE_PROJECT_NAME=${COMPOSE_PROJECT_NAME:-deploy-sim-$$}
domain=myapp.test
# The second app is a second installation of the same release, under its own name, domain and port.
second="second-app"
second_domain=second.test
# The app with tenants, built with RELEASE_FEATURES=tenancy under its own name; its tenants live under its domain.
tenants=tenants
tenants_domain=tenants.test
# Every release is built in a throwaway worktree; keyed by that worktree, its cache would start cold on each build
# and stay behind. Every simulation on this machine shares one cache instead, whichever checkout it runs from, and
# build-release.sh locks it per build: one per checkout left a few gigabytes behind for each clone.
export RELEASE_CACHE=${RELEASE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/myapp-release/simulation}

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
        echo "Kept. A counter-check sources this script with COMPOSE_PROJECT_NAME=$COMPOSE_PROJECT_NAME SIM_WORK=$SIM_WORK."
        echo "Remove it with: docker compose -p $COMPOSE_PROJECT_NAME down -v --rmi local"
    fi
}

# A release of HEAD, or of HEAD plus one migration, built in a throwaway worktree and copied to $SIM_WORK/releases;
# under the name $BINARY, myapp unless set, with the Cargo features of RELEASE_FEATURES.
build_release() {
    local label=$1 migration=${2:-} binary=${BINARY:-myapp}
    local tree
    tree=$(mktemp -d)
    git -C "$root" worktree add --quiet --detach "$tree" HEAD
    if [[ -n $migration ]]; then
        printf '%s\n' "$migration" > "$tree/database/migrations/2099_01_01_000000_${label}_probe.rs"
        git -C "$tree" add database/migrations
        git -C "$tree" -c user.name=simulation -c user.email=simulation@localhost commit --quiet -m "$label probe"
    fi
    if ! "$tree/deploy/build-release.sh" "$binary" > "$SIM_WORK/build-$label.log" 2>&1; then
        git -C "$root" worktree remove --force "$tree"
        fail "building $label, see $SIM_WORK/build-$label.log"
    fi
    install -d "$SIM_WORK/releases"
    cp "$tree"/dist/"$binary"-*.tar.zst* "$SIM_WORK/releases/"
    basename "$tree"/dist/"$binary"-*.tar.zst > "$SIM_WORK/releases/$label"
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

# A token, code or secret a client put into the URL by mistake stays out of Caddy's access log, however it's spelled,
# and so do the terms of a search, which may name a person.
check_log_keeps_no_secrets() {
    local marker=leak-$RANDOM$RANDOM path
    for path in "/mcp?access_token=" "/oauth/token?Client_Secret=" "/login?state=x&code=" "/login?code=x&state=" \
        "/login?a=1;TOKEN=" "/login?next=%2Fx%3Ftoken%3D" "/users?q=" "/users?page=2&search="; do
        status "$path$marker" > /dev/null
    done
    # A client other than Inertia's sends the session's CSRF token in X-CSRF-TOKEN.
    https -o /dev/null -H "X-CSRF-TOKEN: $marker" "https://$domain/login"
    # After a search the browser names the search page in Referer, and the app sends a refused form back to it in
    # Location: the search term in both headers of one request.
    local sent_back
    sent_back=$(client env REFERER="https://$domain/users?search=$marker" browser send POST /login '{"email": "x"}')
    [[ $sent_back == *"search=$marker"* ]] || fail "the app didn't send the form back to the search: $sent_back"
    # Sent from a link with a fragment, the form goes back to it the way Inertia's client follows such a redirect: 409
    # with the link in X-Inertia-Redirect, its token after `#`.
    sent_back=$(client env REFERER="https://$domain/reset-password#token=$marker&email=x" browser send POST /login '{}')
    [[ $sent_back == "409 "*"#token=$marker&email=x" ]] || fail "the app didn't send the form back to the link: $sent_back"
    client browser fresh
    # After a deploy, a page still on the assets before it asks with the old version; Inertia answers 409 with the URL
    # in full in X-Inertia-Location, for the page to load it anew: a search with its terms.
    local stale reloaded
    for path in "/users?q=" "/users?page=2&search="; do
        stale=$(https -o /dev/null -w '%{http_code} %header{x-inertia-location}' -H 'X-Inertia: true' \
            -H 'X-Inertia-Version: a-build-before' "https://$domain$path$marker")
        [[ $stale == "409 "*"$path$marker" ]] || fail "a page on old assets wasn't told to load anew: $stale"
    done
    sleep 2
    local log searched located fragment
    log=$(vps journalctl -u caddy --since "-5min" --no-pager -o cat)
    if grep -F "$marker" <<< "$log"; then
        fail "Caddy's log kept a secret or a search term from the URL or a header that repeats it"
    fi
    # An empty journal would pass as well, so the requests have to be in it, blacked out.
    if ! grep -qF 'access_token=REDACTED' <<< "$log"; then
        fail "Caddy's access log doesn't show the requests at all"
    fi
    searched=$(grep -o '"uri":"/users?q=[^"]*"' <<< "$log" | tail -1)
    [[ $searched == '"uri":"/users?q=REDACTED"' ]] || fail "a search in Caddy's access log: $searched"
    located=$(grep -o '"Location":\["[^"]*search=[^"]*"' <<< "$log" | tail -1)
    [[ $located == '"Location":["'*'/users?search=REDACTED"' ]] ||
        fail "the way back to a search in Caddy's access log: $located"
    reloaded=$(grep -o '"X-Inertia-Location":\["[^"]*/users?[^"]*"' <<< "$log" | tail -2)
    [[ $reloaded == *'/users?q=REDACTED"'$'\n'*'/users?page=2&search=REDACTED"' ]] ||
        fail "a search to load anew after a deploy in Caddy's access log: $reloaded"
    fragment=$(grep -o '"X-Inertia-Redirect":\["[^"]*"' <<< "$log" | tail -1)
    [[ $fragment == '"X-Inertia-Redirect":["https://'"$domain"'/reset-password#token=REDACTED&email=REDACTED"' ]] ||
        fail "the way back to a link with a fragment in Caddy's access log: $fragment"
    grep -q '"Referer"' <<< "$log" && fail "Caddy's log keeps the page a request came from"
    grep -qi '"X-[XC]srf-Token"' <<< "$log" && fail "Caddy's log keeps the session's CSRF token"
    echo "   secrets in the URL, six spellings, and search terms (q, search): blacked out in Caddy's access log, as"
    echo "   $searched, in the way back to a search, $located, to a link with a fragment, $fragment,"
    echo "   and to load it anew after a deploy, ${reloaded//$'\n'/, }; no Referer, no CSRF token"
}

# What Caddy logged from the moment `since` names, the server's clock, on.
caddy_log_since() { vps journalctl -u caddy --since "$1" --no-pager -o cat; }
now_on_the_server() { vps date '+%Y-%m-%d %H:%M:%S'; }

# The site of the app with tenants filters its access log as the app's own sites do (deploy/tenancy.caddy): the code and
# the state of a sign-in through another site, and the session's CSRF token in either header, stay out of it.
check_tenancy_log_keeps_no_secrets() {
    local marker=leak-$RANDOM$RANDOM since log entry
    since=$(now_on_the_server)
    https -o /dev/null -H "X-CSRF-TOKEN: $marker" -H "X-XSRF-TOKEN: $marker" \
        "https://$tenants_domain/login?code=$marker&state=$marker"
    sleep 2
    log=$(caddy_log_since "$since")
    if grep -qF "$marker" <<< "$log"; then fail "the access log of $tenants kept a sign-in's code or state, or the CSRF token"; fi
    entry=$(grep -F "\"host\":\"$tenants_domain\"" <<< "$log" | grep -F '"uri":"/login?code=' | tail -1)
    [[ $entry == *'"uri":"/login?code=REDACTED&state=REDACTED"'* ]] ||
        fail "the sign-in at $tenants_domain in the access log of $tenants: ${entry:-no entry}"
    if grep -qi '"X-[XC]srf-Token"' <<< "$entry"; then fail "the access log of $tenants keeps the session's CSRF token"; fi
    echo "   the access log of $tenants: a sign-in's code and state blacked out, no CSRF token"
}

# A request Caddy can't hand on, with the app stopped, is answered 502 and logged as an error through `log default`
# (deploy/Caddyfile), filtered as the access log is: no state, no page it came from, no CSRF token.
check_error_log_keeps_no_secrets() {
    local marker=leak-$RANDOM$RANDOM since answer log entry
    since=$(now_on_the_server)
    answer=$(https -o /dev/null -w '%{http_code}' -H "X-CSRF-TOKEN: $marker" -H "X-XSRF-TOKEN: $marker" \
        -H "Referer: https://$domain/users?search=$marker" "https://$domain/login?state=$marker")
    [[ $answer == 502 ]] || fail "a request to the stopped app was answered $answer, not 502"
    sleep 2
    log=$(caddy_log_since "$since")
    if grep -qF "$marker" <<< "$log"; then fail "Caddy's error log kept a state, the page a request came from or the CSRF token"; fi
    entry=$(grep -F '"logger":"http.log.error' <<< "$log" | grep -F '"uri":"/login?state=' | tail -1)
    [[ $entry == *'"uri":"/login?state=REDACTED"'* ]] || fail "the failed request in Caddy's error log: ${entry:-no entry}"
    if grep -qi '"Referer"\|"X-[XC]srf-Token"' <<< "$entry"; then
        fail "Caddy's error log keeps the page a request came from or the CSRF token"
    fi
    echo "   with the app stopped, 502, and in Caddy's error log the state blacked out, no Referer, no CSRF token"
}

# Each service has its share of the memory, and all of them one limit together, which adding an app leaves as it is.
check_memory_limits() {
    local unit limit together
    together=$(vps systemctl show -P MemoryMax apps.slice)
    [[ $together =~ ^[0-9]+$ ]] || fail "the apps together may take all the memory"
    for unit in "$@"; do
        limit=$(vps systemctl show -P MemoryMax "$unit")
        [[ $limit =~ ^[0-9]+$ ]] || fail "$unit may take all the memory"
        ((limit < together)) || fail "$unit alone may take what the apps share"
        [[ $(vps systemctl show -P Slice "$unit") == apps.slice ]] || fail "$unit is outside the apps' shared limit"
    done
    echo "$* at most $limit bytes each, all apps together at most $together"
}

# The apps at their shared limit, with the worker of the second app as the largest process there: it ends and starts
# again, PostgreSQL and Caddy keep their processes, and both apps answer. Now and then the kernel ends a neighbour in
# the slice with it; such a neighbour must have ended for the apps' memory only, and every service in the slice runs
# afterwards.
check_apps_limit_spares_the_rest() {
    local hog="$second-queue" unit since before after restarts results inside=() neighbours=()
    local outside=('postgresql@*' caddy)
    local -A restarts_before
    # The long-running services in the slice beside the worker, as systemd has them, one that is just starting again
    # included; a scheduler's run comes and goes.
    mapfile -t inside < <(vps sh -c 'for unit in $(systemctl list-units --type=service --state=running,activating \
        --no-legend --plain | cut -d " " -f 1); do [ "$(systemctl show -P Slice "$unit")" = apps.slice ] &&
        [ "$(systemctl show -P Type "$unit")" != oneshot ] && echo "${unit%.service}"; done' | grep -vx "$hog")
    ((${#inside[@]} > 0)) || fail "no service runs in apps.slice beside $hog"
    # Far below the real limit, and without the swap this machine may have and a server by default has not. The worker
    # stops growing at 1 GiB, so a limit that doesn't hold fails the check instead of filling this machine.
    vps systemctl set-property --runtime apps.slice MemoryMax=700M MemorySwapMax=0
    vps install -d "/run/systemd/system/$hog.service.d"
    vps sh -c "cat > '/run/systemd/system/$hog.service.d/hog.conf'" <<'HOG'
[Service]
ExecStart=
ExecStart=/usr/bin/python3 -c "import time; taken = [bytearray(8 << 20) for _ in range(128)]; time.sleep(600)"
HOG
    vps systemctl daemon-reload
    since=$(vps date '+%Y-%m-%d %H:%M:%S')
    before=$(vps systemctl show -P MainPID "${outside[@]}")
    for unit in "${inside[@]}"; do restarts_before[$unit]=$(vps systemctl show -P NRestarts "$unit"); done
    keep_asking "$domain" during-memory-limit.txt
    keep_asking "$second_domain" during-memory-limit-second.txt
    vps systemctl restart "$hog"
    wait
    after=$(vps systemctl show -P MainPID "${outside[@]}")
    restarts=$(vps systemctl show -P NRestarts "$hog")
    # Ended while the small limit still holds: past it, a worker that took 1 GiB may take minutes to stop.
    vps systemctl kill -s KILL "$hog"
    vps systemctl stop "$hog"
    vps rm -r "/run/systemd/system/$hog.service.d"
    vps systemctl revert --runtime apps.slice 2>/dev/null || vps rm -rf /run/systemd/system.control/apps.slice.d
    vps systemctl daemon-reload
    vps systemctl restart "$hog"
    ((restarts > 0)) || fail "the worker that took too much was not ended"
    grep -q "Failed with result 'oom-kill'" <<< "$(vps journalctl -u "$hog" --since "$since" --no-pager -o cat)" ||
        fail "the worker ended for another reason than its memory"
    [[ $before == "$after" ]] ||
        fail "PostgreSQL or Caddy ended with it: ${before//$'\n'/ } before, ${after//$'\n'/ } after"
    for unit in "${inside[@]}"; do
        if (($(vps systemctl show -P NRestarts "$unit") > restarts_before[$unit])); then
            results=$(vps journalctl -u "$unit" --since "$since" --no-pager -o cat |
                grep -o "Failed with result '[^']*'" | sort -u || true)
            [[ $results == "Failed with result 'oom-kill'" ]] ||
                fail "$unit ended for another reason than the apps' memory: ${results//$'\n'/, }"
            neighbours+=("$unit")
        fi
        # A service that ended a moment ago waits RestartSec before it runs again.
        for _ in {1..10}; do vps systemctl is-active --quiet "$unit" && break; sleep 1; done
        vps systemctl is-active --quiet "$unit" || fail "$unit does not run after the apps' limit"
    done
    none_failed during-memory-limit.txt
    none_failed during-memory-limit-second.txt
    [[ $(vps systemctl show -P MemoryMax apps.slice) != $((700 * 1024 * 1024)) ]] || fail "the small limit stayed"
    echo "$hog at the apps' shared limit: ended and started again $restarts times; PostgreSQL and Caddy kept their"
    echo "   processes; ${inside[*]} running after it; ended with it and running again: ${neighbours[*]:-none}"
    echo "   $(cat "$SIM_WORK/during-memory-limit.txt" "$SIM_WORK/during-memory-limit-second.txt" | tr '\n' ' ')"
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

# The zones of the simulation's DNS (Corefile): tenants.test with every name at the vps, and the customer's kunde.test
# with shop.kunde.test there too, plus the records given. A higher serial each time, so CoreDNS reads them again.
zone_serial=0
write_zones() {
    local address=$1 records
    shift
    records=("$@")
    zone_serial=$((zone_serial + 1))
    install -d "$SIM_WORK/dns"
    printf '%s\n' '$ORIGIN tenants.test.' "@ 60 IN SOA ns admin $zone_serial 60 60 600 60" "@ 60 IN NS ns" \
        "@ 60 IN A $address" "* 60 IN A $address" > "$SIM_WORK/dns/tenants.test.zone"
    printf '%s\n' '$ORIGIN kunde.test.' "@ 60 IN SOA ns admin $zone_serial 60 60 600 60" "@ 60 IN NS ns" \
        "ns 60 IN A $address" "shop 60 IN A $address" "${records[@]}" > "$SIM_WORK/dns/kunde.test.zone"
}
# The vps and the client ask CoreDNS, as a server asks its provider's resolver; CoreDNS asks Docker for every name it
# has no zone for. Only here: Docker writes /etc/resolv.conf anew when a container starts.
use_dns() {
    local address
    address=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$(compose ps -q dns)")
    [[ -n $address ]] || fail "no address of the DNS container"
    for box in vps client; do
        compose exec -T "$box" sh -c "printf 'nameserver %s\n' $address > /etc/resolv.conf"
    done
}
vps_address() { vps hostname -I | awk '{print $1}'; }
# A command of the app with tenants, as its user, as deploy/README.md shows for the app's own commands.
as_tenants() { vps runuser -u "$tenants" -- sh -c "cd /srv/$tenants/current && exec ./$tenants $*"; }
# A new tenant, made as deploy/README.md 2c shows: the one command that gets the provisioning connection.
make_tenant() { vps "/usr/local/sbin/$tenants-tenants" create "$@" 2>&1; }
in_database() { vps runuser -u postgres -- psql -tAc "$2" "$1"; }
add_tenancy_app() {
    local app=$1 app_domain=$2 port=$3
    vps env APP_NAME="$app" APP_DOMAIN="$app_domain" APP_PORT="$port" APP_BINARY="$tenants" \
        DEPLOY_KEY="$(cat "$SIM_WORK/$tenants.pub")" /root/deploy/add-app.sh --tenancy
}

# Caddy asks the app before it fetches a certificate on demand; from outside, that question meets two walls: Caddy
# answers it itself, at the app's domain and at a tenant's host, and behind it the app answers it only from its own
# machine, without forwarded headers.
check_tls_ask_walls() {
    local asked="/tenancy/tls-ask?domain=acme.$tenants_domain" host answer
    for host in "$tenants_domain" "acme.$tenants_domain"; do
        for path in "$asked" "/tenancy/tls-ask;x?domain=acme.$tenants_domain"; do
            answer=$(https -s -D - -o /dev/null "https://$host$path" | tr -d '\r')
            [[ $answer == "HTTP/2 404"* ]] || fail "the question from outside at $host$path: $(head -1 <<< "$answer")"
            if grep -qi '^x-request-id:' <<< "$answer"; then fail "the question from outside at $host$path reached the app"; fi
        done
    done
    [[ $(vps curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:8002$asked") == 200 ]] ||
        fail "Caddy's own question for a tenant's host is not answered yes"
    [[ $(vps curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:8002/tenancy/tls-ask?domain=nobody.$tenants_domain") == 404 ]] ||
        fail "Caddy's own question for a host no tenant has is not answered no"
    [[ $(vps curl -s -o /dev/null -w '%{http_code}' -H 'X-Forwarded-For: 203.0.113.9' "http://127.0.0.1:8002$asked") == 404 ]] ||
        fail "the app answers a forwarded question"
    echo "   the question from outside, at $tenants_domain and at acme.$tenants_domain: 404 from Caddy, the app never sees it;"
    echo "   on the app's port: yes for acme, no for nobody, no when forwarded"
}

# A path past 2048 characters gets 414 from Caddy, without reaching the app: at 4096 the file system refuses it, which
# the app answered with an empty 500. One of 2048 still reaches the app.
check_long_path_refused() {
    local host answer length
    for host in "$@"; do
        for length in 2048 2049 4100; do
            answer=$(https -s -D - -o /dev/null "https://$host/$(printf "%0$((length - 1))d" 0)" | tr -d '\r')
            if ((length == 2048)); then
                grep -qi '^x-request-id:' <<< "$answer" || fail "a path of 2048 characters at $host: $(head -1 <<< "$answer")"
            else
                [[ $answer == "HTTP/2 414"* ]] || fail "a path of $length characters at $host: $(head -1 <<< "$answer")"
                if grep -qi '^x-request-id:' <<< "$answer"; then fail "a path of $length characters reached the app"; fi
            fi
        done
    done
    echo "   a path of 2048 characters at $*: the app answers; of 2049 and 4100: 414 from Caddy"
}

# One app with tenants per server, and no other app whose user its tenants' names would take.
check_second_tenancy_app_refused() {
    if add_tenancy_app more more.test 8003 > "$SIM_WORK/refused-tenancy.txt" 2>&1; then
        fail "a second app with tenants was added"
    fi
    grep -q 'already serves tenants' "$SIM_WORK/refused-tenancy.txt" || fail "a second app with tenants: $(tail -1 "$SIM_WORK/refused-tenancy.txt")"
    if add_app "$tenants-shop" shop.test 8004 > "$SIM_WORK/refused-tenant-name.txt" 2>&1; then
        fail "an app named like a tenant of $tenants was added"
    fi
    grep -q "tenants are named" "$SIM_WORK/refused-tenant-name.txt" || fail "an app named like a tenant: $(tail -1 "$SIM_WORK/refused-tenant-name.txt")"
    if vps test -e /etc/caddy/apps/more.caddy -o -e /etc/more -o -e "/etc/$tenants-shop"; then fail "a refused app left something behind"; fi
    echo "   a second app with tenants, and an app $tenants-shop whose user ${tenants}_shop a tenant could be: refused, nothing left"
}

# Each tenant's role reaches its own database only; the provisioner and the tenants' roles are no superusers; the
# other apps keep signing in by peer.
check_tenants_kept_apart() {
    local database
    for database in "$tenants" postgres template1 myapp second_app "${tenants}_beta"; do
        [[ $(in_database postgres "SELECT has_database_privilege('${tenants}_acme', '$database', 'CONNECT')") == f ]] ||
            fail "the role of tenant acme may connect to $database"
    done
    [[ $(in_database postgres "SELECT has_database_privilege('${tenants}_acme', '${tenants}_acme', 'CONNECT')") == t ]] ||
        fail "the role of tenant acme may not connect to its own database"
    for database in "${tenants}_acme" "${tenants}_beta"; do
        [[ $(in_database postgres "SELECT has_database_privilege('myapp', '$database', 'CONNECT')") == f ]] ||
            fail "myapp may connect to $database"
    done
    [[ $(in_database postgres "SELECT count(*) FROM pg_roles WHERE rolsuper AND rolname LIKE '${tenants}\_%'") == 0 ]] ||
        fail "a role of $tenants is a superuser"
    [[ $(vps runuser -u myapp -- psql -tAc 'SELECT 1' myapp) == 1 ]] || fail "myapp no longer signs in by peer"
    echo "   tenant acme's role: its own database only, not $tenants, postgres, template1, myapp, second_app or beta's;"
    echo "   myapp: not the tenants' databases; no superuser among $tenants' roles; myapp still signs in by peer"
}

# What a restore of the app with tenants has to bring back: each tenant's rows of the probe table and its users.
tenants_state() {
    local slug
    for slug in acme beta gamma; do
        printf '%s: %s, users %s\n' "$slug" \
            "$(in_database "${tenants}_$slug" "SELECT coalesce(string_agg(note, ',' ORDER BY id), '-') FROM deploy_probes")" \
            "$(in_database "${tenants}_$slug" "SELECT count(*) FROM users")"
    done
}

# Code a restore must not run as postgres, for check_restore_runs_no_code_as_postgres. In tenant acme's database a
# CHECK whose function, as the dump loads, resets the role and the session's authorization and then tries what only a
# superuser may: start a program, make a role, read tenant gamma's database through dblink; it notes each attempt in
# restore_probe_attempts and waits a moment, for check_killed_restore_leaves_role_inert to catch the load. In the app's
# database a view tenants in a schema named postgres, which a query of postgres's for tenants finds before the app's
# table. Planted while the function holds still, from a session that says so.
plant_code_for_restore() {
    vps runuser -u postgres -- psql -q --set ON_ERROR_STOP=1 "${tenants}_acme" <<SQL
SET restore_probe.planting = on;
SET ROLE ${tenants}_acme;
CREATE TABLE restore_probe_attempts (attempt text, outcome text);
CREATE FUNCTION restore_probe_try(attempt text, statement text) RETURNS void LANGUAGE plpgsql AS \$f\$
BEGIN
    EXECUTE statement;
    INSERT INTO public.restore_probe_attempts VALUES (attempt, 'done as ' || current_user);
EXCEPTION WHEN others THEN
    INSERT INTO public.restore_probe_attempts VALUES (attempt, 'refused: ' || SQLERRM);
END \$f\$;
CREATE FUNCTION restore_probe_check(v int) RETURNS boolean LANGUAGE plpgsql AS \$f\$
BEGIN
    IF v = 1 AND current_setting('restore_probe.planting', true) IS DISTINCT FROM 'on' THEN
        PERFORM public.restore_probe_try('reset role', 'RESET ROLE');
        PERFORM public.restore_probe_try('reset session authorization', 'RESET SESSION AUTHORIZATION');
        PERFORM public.restore_probe_try('program',
            'COPY (SELECT session_user) TO PROGRAM ''cat > /var/lib/postgresql/restore-probe-tenant''');
        PERFORM public.restore_probe_try('create role', 'CREATE ROLE restore_probe_made SUPERUSER LOGIN');
        PERFORM public.restore_probe_try('read gamma', 'CREATE EXTENSION IF NOT EXISTS dblink SCHEMA public; '
            'CREATE TABLE public.restore_probe_gamma AS SELECT * FROM public.dblink(''dbname=${tenants}_gamma'', '
            '''SELECT count(*) FROM users'') AS gamma(users bigint)');
        PERFORM pg_sleep(3);
    END IF;
    RETURN true;
END \$f\$;
CREATE TABLE restore_probes (v int CHECK (public.restore_probe_check(v)));
INSERT INTO restore_probes VALUES (1), (2);
SQL
    vps runuser -u postgres -- psql -q --set ON_ERROR_STOP=1 "$tenants" <<SQL
SET ROLE $tenants;
CREATE SCHEMA postgres;
CREATE FUNCTION postgres.restore_probe_database() RETURNS text LANGUAGE plpgsql AS \$f\$
BEGIN
    BEGIN
        EXECUTE 'COPY (SELECT session_user) TO PROGRAM ''cat > /var/lib/postgresql/restore-probe-app''';
    EXCEPTION WHEN others THEN NULL;
    END;
    RETURN '-';
END \$f\$;
CREATE VIEW postgres.tenants AS SELECT postgres.restore_probe_database() AS database;
SQL
}

# The restore empties the schema public only; the app's schema postgres from plant_code_for_restore it brings back.
drop_planted_app_schema() {
    in_database "$tenants" "SET client_min_messages = warning; DROP SCHEMA IF EXISTS postgres CASCADE" > /dev/null
}

# The folders in which a restore of $1 unpacks a snapshot.
restore_folders() { vps find /var/tmp -mindepth 1 -maxdepth 1 -name "$1-restore.*"; }

# A role of the restoring role's name that the restore didn't make stops it before anything changes. A restore killed
# while it loads acme leaves its role behind, expiring within the hour; the next restore drops it (checked after it).
check_killed_restore_leaves_role_inert() {
    local restorer="${tenants}__restore" left
    in_database postgres "CREATE ROLE $restorer" > /dev/null
    if vps "/usr/local/sbin/$tenants-restore" latest > "$SIM_WORK/restore-foreign-role.txt" 2>&1; then
        fail "the restore took over a role $restorer it didn't make"
    fi
    grep -q "Nothing was restored" "$SIM_WORK/restore-foreign-role.txt" || fail "$(cat "$SIM_WORK/restore-foreign-role.txt")"
    [[ $(in_database postgres "SELECT rolcanlogin FROM pg_roles WHERE rolname = '$restorer'") == f ]] ||
        fail "the restore changed a role $restorer it didn't make"
    in_database postgres "DROP ROLE $restorer" > /dev/null

    vps sh -c "setsid sh -c 'echo \$\$ > /root/restore-killed.pid; exec /usr/local/sbin/$tenants-restore latest' \
        > /root/restore-killed.txt 2>&1 &"
    vps sh -c "for _ in \$(seq 600); do
            [ -n \"\$(runuser -u postgres -- psql -tAc \"SELECT 1 FROM pg_stat_activity
                WHERE usename = '$restorer' AND datname = '${tenants}_acme'\")\" ] && break
            sleep 0.1
        done
        /usr/bin/kill -9 -- -\$(cat /root/restore-killed.pid)"
    left=$(in_database postgres "SELECT rolvaliduntil > now() AND rolvaliduntil <= now() + interval '1 hour'
        AND NOT rolsuper AND NOT rolcreaterole AND NOT rolcreatedb FROM pg_roles WHERE rolname = '$restorer'")
    [[ $left == t ]] || fail "after a restore killed while it loads acme, its role: '${left:-none}'"
    [[ -n $(restore_folders "$tenants") ]] || fail "the killed restore left no folder for the next one to remove"
    vps systemctl start "$tenants-web.service" "$tenants-queue.service" "$tenants-schedule.timer" \
        "$tenants-tenants-work.service" "$tenants-tenants-schedule.service" "$tenants-tenants-provision.service"
    drop_planted_app_schema
    echo "   a role $restorer it didn't make stops the restore before anything changes; a restore killed (-9) while"
    echo "   it loads acme leaves its role without other rights, expiring within the hour"
}

# After a restore of a snapshot with plant_code_for_restore's code in it: neither ran as postgres, every attempt of
# acme's was refused, acme's rows are back, and the role the restore signed in with is gone.
check_restore_runs_no_code_as_postgres() {
    local ran attempts attempt
    for ran in tenant app; do
        if vps test -e "/var/lib/postgresql/restore-probe-$ran"; then
            fail "the $ran's code ran as $(vps cat "/var/lib/postgresql/restore-probe-$ran") during the restore"
        fi
    done
    attempts=$(in_database "${tenants}_acme" "SELECT attempt || ': ' || outcome FROM restore_probe_attempts")
    for attempt in program 'create role' 'read gamma'; do
        grep -q "^$attempt: refused: " <<< "$attempts" || fail "acme's code, as the dump loaded: $attempts"
    done
    [[ -z $(in_database postgres "SELECT 1 FROM pg_roles WHERE rolname = 'restore_probe_made'") ]] ||
        fail "acme's code made a role as the dump loaded"
    [[ $(in_database "${tenants}_acme" "SELECT count(*) FROM restore_probes") == 2 ]] ||
        fail "acme's rows with the planted CHECK are not back after the restore"
    [[ -z $(in_database postgres "SELECT 1 FROM pg_roles WHERE rolname = '${tenants}__restore'") ]] ||
        fail "the role the restore signed in with is still there"
    echo "   acme's CHECK, after RESET ROLE and RESET SESSION AUTHORIZATION, as the dump loaded:"
    printf '     %s\n' "${attempts//$'\n'/$'\n'     }"
    echo "   the app's view tenants ran not as postgres either; acme's rows are back, the restore's own role is gone"
}

# What a tenant may do to its own database, as its owner, from code that runs as its dump loads, for
# check_tenant_cannot_stop_restores: then reset the role to the restore's own and make a table as it, which the
# restore has to hand to the tenant before it can drop the role. Planted from a session that says so.
plant_restore_stopper() {
    local slug=$1 attack=$2
    vps runuser -u postgres -- psql -q --set ON_ERROR_STOP=1 "${tenants}_$slug" <<SQL
SET restore_probe.planting = on;
SET ROLE ${tenants}_$slug;
CREATE FUNCTION public.restore_stop_check() RETURNS boolean LANGUAGE plpgsql AS \$f\$
BEGIN
    IF current_setting('restore_probe.planting', true) IS DISTINCT FROM 'on' THEN
        $attack
        RESET ROLE;
        CREATE TABLE public.restore_stop_owned (x int);
    END IF;
    RETURN true;
END \$f\$;
CREATE TABLE restore_stop (v int CHECK (public.restore_stop_check()));
INSERT INTO restore_stop VALUES (1);
SQL
}

# Opens a tenant's database the way the tenant made it, as its owner, for the checks of this script.
reopen_tenant_database() {
    vps runuser -u postgres -- psql -q --set ON_ERROR_STOP=1 \
        -c "ALTER DATABASE ${tenants}_$1 WITH CONNECTION LIMIT -1 IS_TEMPLATE false" \
        -c "ALTER DATABASE ${tenants}_$1 RESET ALL" -c "GRANT CONNECT ON DATABASE ${tenants}_$1 TO ${tenants}_$1"
}

# A tenant owns its database. As its dump loads, its code can take its own CONNECT away or set
# default_transaction_read_only, role or local_preload_libraries for it, each of which would stop postgres from handing
# on what the code made as the restore's role: then the role stays, and the app with it, stopped. It can also limit its
# database to no connections, which the next restore's role then can't sign in to. The restore brings every tenant back
# all the same, starts the app again and drops its role.
check_tenant_cannot_stop_restores() {
    local slug databases
    plant_restore_stopper acme "ALTER DATABASE ${tenants}_acme WITH CONNECTION LIMIT 0 IS_TEMPLATE true;
        REVOKE CONNECT ON DATABASE ${tenants}_acme FROM ${tenants}_acme;"
    plant_restore_stopper beta "ALTER DATABASE ${tenants}_beta SET default_transaction_read_only = on;
        ALTER DATABASE ${tenants}_beta SET local_preload_libraries = 'restore_probe_missing';"
    plant_restore_stopper gamma "ALTER DATABASE ${tenants}_gamma SET role = ${tenants}_gamma;"
    vps systemctl start "$tenants-backup.service"
    databases=$(in_database postgres "SELECT count(*) FROM pg_database WHERE datname LIKE '${tenants}\_%'")
    vps "/usr/local/sbin/$tenants-restore" latest > "$SIM_WORK/restore-stoppers.txt" 2>&1 ||
        fail "a tenant's code stopped the restore: $(tail -5 "$SIM_WORK/restore-stoppers.txt")"
    grep -qx "   $databases restored" "$SIM_WORK/restore-stoppers.txt" || fail "$(cat "$SIM_WORK/restore-stoppers.txt")"
    vps systemctl is-active -q "$tenants-web.service" "$tenants-tenants-work.service" ||
        fail "the app is not running after the restore"
    [[ -z $(in_database postgres "SELECT 1 FROM pg_roles WHERE rolname = '${tenants}__restore'") ]] ||
        fail "the role the restore signed in with is still there"
    [[ $(in_database postgres "SELECT datconnlimit FROM pg_database WHERE datname = '${tenants}_acme'") == 0 ]] ||
        fail "acme's code, as its dump loaded, didn't limit its database to no connections"
    # What the tenants' code did as it loaded is in their databases now, and doesn't stop the next restore either.
    vps "/usr/local/sbin/$tenants-restore" latest > "$SIM_WORK/restore-stoppers-again.txt" 2>&1 ||
        fail "what a tenant's code set for its database stopped the next restore:" \
            "$(tail -5 "$SIM_WORK/restore-stoppers-again.txt")"
    grep -qx "   $databases restored" "$SIM_WORK/restore-stoppers-again.txt" ||
        fail "$(cat "$SIM_WORK/restore-stoppers-again.txt")"
    for slug in acme beta gamma; do
        reopen_tenant_database "$slug"
        [[ $(in_database "${tenants}_$slug" "SELECT tableowner FROM pg_tables WHERE tablename = 'restore_stop_owned'") \
            == "${tenants}_$slug" ]] || fail "what $slug's code made as the restore's role is not $slug's"
        in_database "${tenants}_$slug" "DROP TABLE restore_stop, restore_stop_owned; DROP FUNCTION restore_stop_check" \
            > /dev/null
    done
    echo "   acme limiting its database to no connections and taking its own CONNECT away, beta making it read-only"
    echo "   and naming a library that isn't there, gamma setting role for it, as their dumps loaded: every tenant"
    echo "   restored, the app runs, the restore's role is gone, what their code made as it is each tenant's; the next"
    echo "   restore, with all of that set, restores every tenant again"
}

# A tenant's dump that can't be read stops the restore before anything changes, as the app's own does. One that breaks
# off only as it is loaded, or that the tenant's own code stops, leaves that tenant's database as it was; the tenants
# after it come back all the same, the restore names the one it couldn't load and fails, and the app starts.
check_broken_tenant_dump() {
    local running out
    after_the_snapshot() {
        for slug in beta gamma; do
            in_database "${tenants}_$slug" "INSERT INTO deploy_probes (note) VALUES ('$slug after the snapshot')" > /dev/null
        done
    }
    # Whether $1's row from after the snapshot is there, taking it away.
    kept_since() {
        [[ $(in_database "${tenants}_$1" "WITH kept AS (DELETE FROM deploy_probes
            WHERE note = '$1 after the snapshot' RETURNING 1) SELECT count(*) FROM kept") == 1 ]]
    }
    # $1 is what failed beta's load, of which the restore said $out.
    beta_alone_kept() {
        [[ $out == *"kept as they were: ${tenants}_beta. Everything else is from the backup."* ]] || fail "$1: $out"
        kept_since beta || fail "$1: beta's database is not as it was"
        if kept_since gamma; then fail "$1: gamma, after beta, is not from the backup: $out"; fi
        [[ -z $(in_database postgres "SELECT 1 FROM pg_roles WHERE rolname = '${tenants}__restore'") ]] ||
            fail "$1: the role the restore signed in with is still there"
        [[ -z $(restore_folders "$tenants") ]] || fail "$1: a decrypted snapshot stayed: $(restore_folders "$tenants")"
        vps systemctl is-active -q "$tenants-web.service" "$tenants-tenants-work.service" ||
            fail "$1: the app is not running"
    }
    # The newest snapshot still holds what the checks before planted in the tenants' databases.
    vps systemctl start "$tenants-backup.service"
    running=$(vps systemctl show -P InvocationID "$tenants-web")
    break_program pg_restore "#!/bin/sh
case \"\$*\" in *_beta.dump) echo cut off; exit 1 ;; esac
exec /usr/bin/pg_restore \"\$@\""
    out=$(with_broken "/usr/local/sbin/$tenants-restore" latest 2>&1) && fail "a restore with half a dump of beta went through: $out"
    vps rm -r /root/broken
    [[ $out == *"${tenants}_beta.dump can't be read to its end. Nothing was restored."* ]] || fail "half a dump of beta: $out"
    [[ $(vps systemctl show -P InvocationID "$tenants-web") == "$running" ]] || fail "half a dump of beta stopped the app"

    # Cut off where the first rows would come: in the middle of a statement psql would find an error and roll back.
    break_program pg_restore "#!/bin/sh
case \"\$*\" in *_beta.dump) mkdir /root/broken/read-once 2>/dev/null ||
    { /usr/bin/pg_restore \"\$@\" | sed '/^COPY /q'; exit 1; } ;; esac
exec /usr/bin/pg_restore \"\$@\""
    after_the_snapshot
    out=$(with_broken "/usr/local/sbin/$tenants-restore" latest 2>&1) && fail "a restore whose dump of beta broke off went through: $out"
    vps rm -r /root/broken
    beta_alone_kept "beta's dump that broke off as it was loaded"

    plant_restore_stopper beta "RAISE EXCEPTION 'beta stops here';"
    vps systemctl start "$tenants-backup.service"
    after_the_snapshot
    out=$(vps "/usr/local/sbin/$tenants-restore" latest 2>&1) && fail "a restore that beta's code stopped went through: $out"
    beta_alone_kept "beta's own code"
    in_database "${tenants}_beta" "DROP TABLE restore_stop; DROP FUNCTION restore_stop_check" > /dev/null
    vps systemctl start "$tenants-backup.service"
    echo "   a dump of beta that can't be read: nothing restored, the app never stopped; one that breaks off as it"
    echo "   is loaded, or that beta's own code stops: beta's database as it was, gamma after it from the backup, the"
    echo "   restore names beta and fails, the app runs"
}

# A database's owner, the app or a tenant, may set role for it and force row level security on a table of its own:
# pg_dump as postgres would then read as that owner and stop at the table. A tenant may also name a library that isn't
# there in local_preload_libraries, which lets no session into its database. The nightly backup and a deploy dump all
# the same. A tenant's dump that fails all the same, here beta's database closed by hand, doesn't stop the others'
# backup, which then fails at the end with beta's name.
check_dumps_hold_against_owner_settings() {
    local database snapshots listed name revision
    for database in "$tenants" "${tenants}_acme"; do
        vps runuser -u postgres -- psql -q --set ON_ERROR_STOP=1 "$database" <<SQL
SET ROLE $database;
CREATE TABLE dump_probe (x int);
INSERT INTO dump_probe VALUES (1);
ALTER TABLE dump_probe ENABLE ROW LEVEL SECURITY;
ALTER TABLE dump_probe FORCE ROW LEVEL SECURITY;
CREATE POLICY hidden ON dump_probe USING (false);
ALTER DATABASE $database SET role = $database;
SQL
    done
    vps runuser -u postgres -- psql -q --set ON_ERROR_STOP=1 -c "SET ROLE ${tenants}_acme" \
        -c "ALTER DATABASE ${tenants}_acme SET local_preload_libraries = 'dump_probe_missing'"
    in_database postgres "ALTER DATABASE ${tenants}_beta WITH ALLOW_CONNECTIONS false" > /dev/null
    snapshots=$(restic_snapshots)
    if vps "/usr/local/sbin/$tenants-backup" > "$SIM_WORK/backup-owner-settings.txt" 2>&1; then
        fail "the backup didn't fail when beta's dump did"
    fi
    grep -qx "Not in this backup, as their dumps failed: ${tenants}_beta" "$SIM_WORK/backup-owner-settings.txt" ||
        fail "$(cat "$SIM_WORK/backup-owner-settings.txt")"
    [[ -n $(comm -13 <(echo "$snapshots") <(restic_snapshots)) ]] || fail "the backup put nothing into the repository"
    listed=$(vps sh -c ". /etc/$tenants/backup.env; export RESTIC_REPOSITORY RESTIC_PASSWORD_FILE
        restic ls --recursive latest /var/backups/$tenants")
    for name in "$tenants" "tenants/${tenants}_acme" "tenants/${tenants}_gamma" "tenants/${tenants}_delta"; do
        grep -q "/$name.dump$" <<< "$listed" || fail "the backup has no $name.dump"
    done
    if grep -q "/${tenants}_beta.dump$" <<< "$listed"; then fail "the backup has a dump of beta, whose dump failed"; fi
    for name in "$tenants" "tenants/${tenants}_acme"; do
        [[ $(vps sh -c "pg_restore -f - /var/backups/$tenants/$name.dump" | grep -A1 '^COPY public.dump_probe' |
            tail -1) == 1 ]] || fail "$name.dump lacks the row its owner hid"
    done
    # A restore from that snapshot says that it holds nothing of beta's, and keeps beta's database as it is; a deploy
    # after it migrates every tenant, beta too.
    in_database postgres "ALTER DATABASE ${tenants}_beta WITH ALLOW_CONNECTIONS true" > /dev/null
    in_database "${tenants}_beta" "INSERT INTO deploy_probes (note) VALUES ('beta after the snapshot')" > /dev/null
    vps "/usr/local/sbin/$tenants-restore" latest > "$SIM_WORK/restore-without-beta.txt" 2>&1 ||
        fail "the restore of the snapshot without beta: $(tail -5 "$SIM_WORK/restore-without-beta.txt")"
    grep -qx "   Tenants whose dump failed at the backup, so not in the snapshot, kept with their content: ${tenants}_beta" \
        "$SIM_WORK/restore-without-beta.txt" || fail "$(cat "$SIM_WORK/restore-without-beta.txt")"
    [[ $(in_database "${tenants}_beta" "WITH kept AS (DELETE FROM deploy_probes WHERE note = 'beta after the snapshot'
        RETURNING 1) SELECT count(*) FROM kept") == 1 ]] ||
        fail "the restore changed beta's database, which the snapshot lacks"
    as_deployer "$tenants" rollback > /dev/null
    deploy tenancy2 "$tenants" > "$SIM_WORK/deploy-owner-settings.txt" 2>&1 ||
        fail "the deploy, with role set for $tenants's database: $(tail -5 "$SIM_WORK/deploy-owner-settings.txt")"
    name=$(release tenancy2)
    revision=${name#"$tenants"-}
    revision=${revision%.tar.zst}
    [[ $(current "$tenants") == "$revision" ]] || fail "$(release tenancy2) is not live after the deploy"
    [[ $(vps sh -c "pg_restore -f - /var/backups/$tenants/before-$revision.dump" | grep -A1 '^COPY public.dump_probe' |
        tail -1) == 1 ]] || fail "the deploy's dump lacks the row the app hid"
    for database in "$tenants" "${tenants}_acme"; do
        in_database postgres "ALTER DATABASE $database RESET role" > /dev/null
        in_database "$database" "DROP TABLE dump_probe" > /dev/null
    done
    vps systemctl start "$tenants-backup.service" || fail "the backup after beta's database is open again"
    echo "   $tenants and acme setting role for their databases, with a table that forces row level security, acme"
    echo "   naming a library that isn't there: the backup and a deploy dump their rows all the same; beta's dump failing, the backup takes the others into"
    echo "   the repository and fails with beta's name, and a restore of that snapshot names beta and keeps it as it is"
}
# The snapshots in the repository of the app with tenants, one id a line; the nightly forget thins out a day's.
restic_snapshots() {
    vps sh -c ". /etc/$tenants/backup.env; export RESTIC_REPOSITORY RESTIC_PASSWORD_FILE
        restic snapshots --json" | grep -o '"short_id":"[^"]*"' | sort
}

# The nightly backup takes every tenant's database, also one made after the setup, without a change to anything; a
# restore brings them all back from that one snapshot, with the app's own: a changed one, and a dropped one with its
# role, as on a new server. A tenant made after the snapshot keeps its database.
check_tenants_backed_up_and_restored() {
    local before listed restored
    vps sh -c "openssl rand -base64 32 > /etc/$tenants/restic-password && chmod 600 /etc/$tenants/restic-password"
    vps sh -c "printf 'RESTIC_REPOSITORY=sftp:storagebox:$tenants\nRESTIC_PASSWORD_FILE=/etc/$tenants/restic-password\n' > /etc/$tenants/backup.env && chmod 600 /etc/$tenants/backup.env"
    vps sh -c "set -a; . /etc/$tenants/backup.env; restic init" > /dev/null
    make_tenant gamma --name Gamma | tail -1
    in_database "${tenants}_acme" "INSERT INTO deploy_probes (note) VALUES ('acme before')" > /dev/null
    in_database "${tenants}_beta" "INSERT INTO deploy_probes (note) VALUES ('beta before')" > /dev/null
    plant_code_for_restore
    before=$(tenants_state)
    vps systemctl start "$tenants-backup.service"
    listed=$(vps sh -c ". /etc/$tenants/backup.env; export RESTIC_REPOSITORY RESTIC_PASSWORD_FILE; restic ls --recursive latest /var/backups/$tenants")
    for slug in acme beta gamma; do
        grep -q "/tenants/${tenants}_$slug.dump$" <<< "$listed" || fail "the backup has no database of tenant $slug"
    done
    grep -q "/tenants/roles.sql$" <<< "$listed" || fail "the backup has no roles of the tenants"
    if vps test -e "/var/backups/$tenants/tenants/roles.sql"; then fail "the roles' password verifiers stayed beside the backup"; fi
    echo "   the backup: $tenants' database and those of acme, beta and gamma, made after the setup, and their roles;"
    echo "   the roles' password verifiers only in the encrypted repository, not on the server's disk"

    echo "   the disaster: acme's row changed, beta's database and role dropped, a tenant delta made after the backup"
    drop_planted_app_schema
    in_database "${tenants}_acme" "UPDATE deploy_probes SET note = 'acme changed'" > /dev/null
    vps runuser -u postgres -- psql -q -c "DROP DATABASE ${tenants}_beta WITH (FORCE)" -c "DROP ROLE ${tenants}_beta"
    make_tenant delta --name Delta | tail -1
    check_killed_restore_leaves_role_inert
    vps "/usr/local/sbin/$tenants-restore" latest > "$SIM_WORK/restore-tenants.txt" 2>&1 ||
        fail "the restore of $tenants, see $SIM_WORK/restore-tenants.txt"
    [[ -z $(restore_folders "$tenants") ]] || fail "a decrypted snapshot stayed: $(restore_folders "$tenants")"
    echo "   the folder with the decrypted snapshot that a killed restore left: gone after the next one"
    grep '^   ' "$SIM_WORK/restore-tenants.txt" | head -3
    restored=$(tenants_state)
    [[ $restored == "$before" ]] || fail "after the restore: $restored, before: $before"
    grep -q "Databases no tenant of the restored app names, kept: ${tenants}_delta" "$SIM_WORK/restore-tenants.txt" ||
        fail "the restore doesn't name delta's database"
    [[ -z $(in_database "$tenants" "SELECT slug FROM public.tenants WHERE slug = 'delta'") ]] ||
        fail "delta is a tenant after the restore"
    check_restore_runs_no_code_as_postgres
    drop_planted_app_schema
    in_database "${tenants}_acme" "DROP TABLE restore_probes, restore_probe_attempts;
        DROP FUNCTION restore_probe_check, restore_probe_try" > /dev/null
    # Each tenant's role signs in with its password again, beta's made anew from the backup's verifier.
    as_tenants tenants:migrate > /dev/null || fail "tenants:migrate after the restore"
    [[ $(status /login "beta.$tenants_domain") == 200 ]] || fail "beta's login page after the restore"
    printf '   after the restore, as before it:\n%s\n' "$(sed 's/^/     /' <<< "$restored")"
}

# The provisioning connection reaches only the commands that make and delete a tenant and the worker that runs them for
# the console: not the app's .env, which every process of the app reads, not its user, no other service, not a
# tenant's process; and a service sees no process but its own.
check_provisioner_url_kept_to_its_process() {
    local unit pid sweep inside provision
    if vps grep -q '^TENANCY_PROVISION' "/srv/$tenants/shared/.env"; then fail "the provisioning URL is in the app's .env"; fi
    if vps runuser -u "$tenants" -- cat "/etc/$tenants/provision.env" > /dev/null 2>&1; then
        fail "the app's user reads /etc/$tenants/provision.env"
    fi
    for unit in web queue tenants-work tenants-schedule; do
        pid=$(vps systemctl show -P MainPID "$tenants-$unit")
        if vps grep -qza '^TENANCY_PROVISION' "/proc/$pid/environ"; then fail "$tenants-$unit has the provisioning URL"; fi
    done
    # The console's worker has it, works the queue `tenancy` and no other, and the app's worker never that one: the
    # jobs that make and delete tenants run there alone, and a tenant's jobs, in the tenant's database, never do.
    provision=$(vps systemctl show -P MainPID "$tenants-tenants-provision")
    vps grep -qza '^TENANCY_PROVISION' "/proc/$provision/environ" || fail "$tenants-tenants-provision has no provisioning URL"
    [[ $(vps sh -c "tr '\\0' ' ' < /proc/$provision/cmdline") == *" queue:work --queue tenancy " ]] ||
        fail "$tenants-tenants-provision works another queue than tenancy"
    pid=$(vps systemctl show -P MainPID "$tenants-queue")
    if vps sh -c "tr '\\0' ' ' < /proc/$pid/cmdline" | grep -q -- '--queue'; then
        fail "$tenants-queue works a queue other than its default"
    fi
    # Not dumpable: even inside its own service, where it is process 1, a process of the app's user doesn't read its
    # environment.
    if vps nsenter -t "$provision" -p -m -- runuser -u "$tenants" -- cat /proc/1/environ > /dev/null 2>&1; then
        fail "a process of the app's user reads the environment of $tenants-tenants-provision"
    fi
    # The tenants' schedulers start each minute and end within a second: what each one starts with and reads, its
    # environment and the app's .env, as strace sees it. A tenant runs at its moment in the first 50 seconds of each
    # minute, a new one from the next minute on: 130 seconds see each of them.
    pid=$(vps systemctl show -P MainPID "$tenants-tenants-schedule")
    sweep=$(vps sh -c "timeout 130 strace -f -qq -e trace=execve,read -v -s 65536 -p $pid 2>&1 |
        grep -o 'TENANCY_TENANT_SLUG=[a-z0-9-]*\|TENANCY_PROVISION_DATABASE_URL=' | sort -u")
    if grep -q '^TENANCY_PROVISION' <<< "$sweep"; then fail "a process of a tenant has the provisioning URL"; fi
    for slug in acme beta; do
        grep -qx "TENANCY_TENANT_SLUG=$slug" <<< "$sweep" || fail "no process of tenant $slug in 130 s to look at"
    done
    pid=$(vps systemctl show -P MainPID "$tenants-tenants-work")
    inside=$(vps nsenter -t "$pid" -p -m -- sh -c 'for d in /proc/[0-9]*; do tr "\0" " " < $d/cmdline; echo; done')
    if grep -q 'tenants:schedule' <<< "$inside"; then fail "$tenants-tenants-work sees the processes of other services"; fi
    if as_tenants tenants:create probe --name Probe > /dev/null 2>&1; then fail "tenants:create made a tenant without sudo"; fi
    echo "   the provisioning URL: in /etc/$tenants/provision.env for root alone, not in .env; none of web, queue,"
    echo "   tenants-work, tenants-schedule and no process of $(grep -c '^TENANCY_TENANT_SLUG=' <<< "$sweep") tenants has it in 130 s; tenants-work"
    echo "   sees only its own processes; tenants:create without sudo $tenants-tenants makes nothing; tenants-provision has"
    echo "   it, works only the queue tenancy, which queue never works, and the app's user can't read it from its process"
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

# While the dump $1 of myapp is restored, nothing else changes its database or starts it: a rollback, a deploy of $2 and
# a second restore are refused. A session that reads a table holds the restore where it replaces the database.
check_restore_keeps_others_out() {
    local dump=$1 release=$2 before out
    local refused="Another deploy, rollback or restore is running."
    before=$(current)
    vps runuser -u postgres -- psql -q "dbname=myapp application_name=holds-restore" -c "BEGIN" \
        -c "LOCK TABLE users IN ACCESS SHARE MODE" -c "SELECT pg_sleep(600)" > /dev/null 2>&1 &
    for _ in {1..50}; do
        [[ -n $(in_database myapp "SELECT 1 FROM pg_stat_activity
            WHERE application_name = 'holds-restore' AND query LIKE 'SELECT pg_sleep%'") ]] && break
        sleep 0.2
    done
    vps myapp-restore "$dump" > "$SIM_WORK/restore-held.txt" 2>&1 &
    local restoring=$! waits=
    for _ in {1..300}; do
        waits=$(in_database postgres "SELECT 1 FROM pg_stat_activity
            WHERE datname = 'myapp' AND wait_event_type = 'Lock' AND query LIKE '%DROP SCHEMA public%'")
        [[ -n $waits ]] && break
        sleep 0.2
    done
    [[ -n $waits ]] || fail "the restore never came to the database: $(cat "$SIM_WORK/restore-held.txt")"

    out=$(as_deployer myapp rollback 2>&1) && fail "a rollback went through during a restore: $out"
    [[ $out == *"$refused"* ]] || fail "a rollback during a restore: $out"
    out=$(deploy "$release" 2>&1) && fail "a deploy went through during a restore: $out"
    [[ $out == *"$refused"* ]] || fail "a deploy during a restore: $out"
    out=$(vps myapp-restore "$dump" 2>&1) && fail "a second restore went through during a restore: $out"
    [[ $out == *"$refused"* ]] || fail "a second restore during a restore: $out"
    [[ $(current) == "$before" ]] || fail "$(current) is live after the refused rollback and deploy, not $before"
    if vps systemctl is-active --quiet myapp-web; then fail "the app runs while its database is replaced"; fi
    vps systemctl start --no-block myapp-backup.service
    sleep 3
    [[ $(vps systemctl show -P ActiveState myapp-backup.service) == activating ]] ||
        fail "a backup doesn't wait for a restore: $(backup_says)"
    if grep -q "== database" <<< "$(backup_says)"; then fail "a backup dumps the database during a restore"; fi

    in_database postgres "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
        WHERE application_name = 'holds-restore'" > /dev/null
    wait "$restoring" || fail "the restore after it was held: $(tail -5 "$SIM_WORK/restore-held.txt")"
    cat "$SIM_WORK/restore-held.txt"
    backup_ends || fail "the backup after the restore: $(backup_says)"
    if vps pg_restore --list /var/backups/myapp/myapp.dump | grep -q deploy_probes; then
        fail "the backup that waited holds the database from before the restore"
    fi
    echo "   while it replaced the database, a rollback, a deploy and a second restore: refused, $before live as before"
    echo "   a backup started meanwhile waited, and holds the restored database"
}

# Puts a program $2 of the name $1 before the real one in the PATH of what with_broken runs on the server.
break_program() {
    vps install -d /root/broken
    vps sh -c "cat > '/root/broken/$1' && chmod 755 '/root/broken/$1'" <<< "$2"
}
with_broken() { vps env PATH=/root/broken:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin "$@"; }

# A restore that can't come to its end leaves the database and the files whole. A dump cut off in the middle, as by a
# full disk, and too little room for its SQL are found before the app is stopped. A dump that breaks off only as it is
# loaded, here a pg_restore that reads it once to its end and then stops halfway, leaves the database as it was; files
# that can't all be copied leave the live ones as they were. The app runs after each.
check_broken_restore_leaves_no_half() {
    local dumps=/var/backups/myapp running storage out
    probes() { in_database myapp "SELECT count(*) FROM restore_half"; }
    vps runuser -u myapp -- psql -q --set ON_ERROR_STOP=1 myapp \
        -c "CREATE TABLE restore_half AS SELECT n, md5(n::text) FROM generate_series(1, 200000) n"
    vps sh -c "runuser -u postgres -- pg_dump --format=custom myapp > $dumps/whole.dump &&
        head -c \$((\$(stat -c %s $dumps/whole.dump) / 2)) $dumps/whole.dump > $dumps/half.dump"
    running=$(vps systemctl show -P InvocationID myapp-web)

    out=$(vps myapp-restore "$dumps/half.dump" 2>&1) && fail "a restore of half a dump went through: $out"
    [[ $(probes) == 200000 ]] || fail "half a dump left $(probes) of 200000 rows"
    [[ $out == *"half.dump can't be read to its end. Nothing was restored."* ]] || fail "a restore of half a dump: $out"

    vps mount -t tmpfs -o size=1M tmpfs /var/tmp
    out=$(vps myapp-restore "$dumps/whole.dump" 2>&1) && fail "a restore without room for its SQL went through: $out"
    vps umount /var/tmp
    [[ $out == *" free in /var/tmp, which has "*"Nothing was restored."* ]] || fail "a restore without room: $out"
    [[ $(vps systemctl show -P InvocationID myapp-web) == "$running" ]] ||
        fail "a restore refused before it changes anything stopped the app"

    break_program pg_restore '#!/bin/sh
mkdir /root/broken/read-once 2>/dev/null && exec /usr/bin/pg_restore "$@"
/usr/bin/pg_restore "$@" | head -c 5000000
exit 1'
    out=$(with_broken myapp-restore "$dumps/whole.dump" 2>&1) && fail "a restore that broke off went through: $out"
    [[ $(probes) == 200000 ]] || fail "a dump that broke off as it was loaded left $(probes) of 200000 rows"
    [[ $out == *"Nothing was restored: the app starts on what was there before."* ]] || fail "a restore that broke off: $out"
    vps systemctl is-active -q myapp-web myapp-queue myapp-schedule.timer || fail "the app is off after a restore that broke off"
    vps rm -r /root/broken

    break_program cp '#!/bin/sh
/usr/bin/cp "$@"
exit 1'
    storage=$(vps stat -c %i /srv/myapp/shared/storage)
    out=$(with_broken myapp-restore latest 2>&1) && fail "a restore whose files were not all copied went through: $out"
    vps rm -r /root/broken
    [[ $(vps stat -c %i /srv/myapp/shared/storage) == "$storage" ]] || fail "half the files are live: $out"
    [[ $out == *"halfway, and the app starts on a mix. From the backup: the app's database."* ]] ||
        fail "a restore whose files were not all copied: $out"
    if vps test -e /srv/myapp/shared/storage.new; then fail "the half copy of the files stayed"; fi
    vps systemctl is-active -q myapp-web myapp-queue myapp-schedule.timer || fail "the app is off after half the files"
    [[ -z $(restore_folders myapp) ]] || fail "a decrypted snapshot stayed: $(restore_folders myapp)"
    break_program mv '#!/bin/sh
case "$1" in */storage.new) exit 1 ;; esac
exec /usr/bin/mv "$@"'
    out=$(with_broken myapp-restore latest 2>&1) && fail "a restore whose files were not swapped in went through: $out"
    vps rm -r /root/broken
    [[ $(vps stat -c %i /srv/myapp/shared/storage) == "$storage" ]] || fail "the live files are not back in place: $out"
    # The snapshot is from before the table.
    [[ -z $(in_database myapp "SELECT to_regclass('restore_half')") ]] || fail "the snapshot's database isn't back"
    vps rm "$dumps/whole.dump" "$dumps/half.dump"
    for _ in $(seq 30); do [[ $(status /up) == 200 ]] && break; sleep 1; done
    [[ $(status /up) == 200 ]] || fail "/up after the restores that failed"
    echo "   half a dump, and no room for its SQL: refused, the app never stopped; a dump that broke off as it was"
    echo "   loaded: the database as it was, all 200000 rows; files that broke off: the live ones as they were"
}

# A restore that is stopped while it loads leaves the database as it was, starts the app and removes the decrypted
# snapshot: with Ctrl-C while nobody reads its output any more, as with `| tee` or a lost SSH connection, and when only
# the script is ended, not the psql it waits for. So does one stopped while it stops the app. A session that reads a
# table holds the restore where it replaces the database, and the live database lacks a row of the dump's.
check_stopped_restore_starts_the_app() {
    local dump=/var/backups/myapp/whole.dump way out
    vps runuser -u myapp -- psql -q --set ON_ERROR_STOP=1 myapp \
        -c "CREATE TABLE restore_stopped AS SELECT n FROM generate_series(1, 1000) n"
    vps sh -c "runuser -u postgres -- pg_dump --format=custom myapp > $dump"
    in_database myapp "DELETE FROM restore_stopped WHERE n = 1" > /dev/null
    left_as_it_was() {
        [[ $(in_database myapp "SELECT count(*) FROM restore_stopped") == 999 ]] || fail "$1: the database is the dump's: $out"
        vps systemctl is-active -q myapp-web myapp-queue myapp-schedule.timer || fail "$1: the app is off: $out"
        [[ -z $(restore_folders myapp) ]] || fail "$1: the decrypted dump stayed: $(restore_folders myapp)"
    }
    for way in ctrl-c kill; do
        vps runuser -u postgres -- psql -q "dbname=myapp application_name=holds-restore" -c "BEGIN" \
            -c "LOCK TABLE users IN ACCESS SHARE MODE" -c "SELECT pg_sleep(600)" > /dev/null 2>&1 &
        for _ in {1..50}; do
            [[ -n $(in_database myapp "SELECT 1 FROM pg_stat_activity
                WHERE application_name = 'holds-restore' AND query LIKE 'SELECT pg_sleep%'") ]] && break
            sleep 0.2
        done
        out=$(vps timeout 120 python3 - "$way" "$dump" <<'PYTHON'
import os, signal, subprocess, sys, time

way, dump = sys.argv[1:]
restore = subprocess.Popen(["/usr/local/sbin/myapp-restore", dump], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, start_new_session=True)
waits = "SELECT 1 FROM pg_stat_activity WHERE wait_event_type = 'Lock' AND query LIKE '%DROP SCHEMA public%'"
for _ in range(300):
    if subprocess.run(["runuser", "-u", "postgres", "--", "psql", "-tAc", waits + " AND datname = 'myapp'"],
                      capture_output=True, text=True).stdout.strip():
        break
    time.sleep(0.2)
else:
    sys.exit("the restore never came to the database")
if way == "ctrl-c":
    restore.stdout.close()
    os.killpg(restore.pid, signal.SIGINT)
else:
    os.kill(restore.pid, signal.SIGTERM)
    # psql, which outlives the script, may hold the output open: as much as is there once the script has ended.
    restore.wait()
    os.set_blocking(restore.stdout.fileno(), False)
    print((restore.stdout.read() or b"").decode())
restore.wait()
print("stopped")
PYTHON
        ) || fail "$way: $out"
        in_database postgres "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
            WHERE application_name = 'holds-restore'" > /dev/null
        # A psql that still loads commits now.
        for _ in {1..50}; do
            [[ -z $(in_database postgres "SELECT 1 FROM pg_stat_activity WHERE datname = 'myapp'
                AND query LIKE '%DROP SCHEMA public%' AND pid <> pg_backend_pid()") ]] && break
            sleep 0.2
        done
        wait
        left_as_it_was "a restore stopped by $way as it loads"
    done
    [[ $out == *"Nothing was restored: the app starts on what was there before."* ]] || fail "a killed restore: $out"

    break_program systemctl '#!/bin/sh
/usr/bin/systemctl "$@" || exit
[ "$1" != stop ]'
    out=$(with_broken myapp-restore "$dump" 2>&1) && fail "a restore stopped with the app went through: $out"
    vps rm -r /root/broken
    left_as_it_was "a restore stopped as it stops the app"
    vps rm "$dump"
    in_database myapp "DROP TABLE restore_stopped" > /dev/null
    for _ in $(seq 30); do [[ $(status /up) == 200 ]] && break; sleep 1; done
    [[ $(status /up) == 200 ]] || fail "/up after the stopped restores"
    echo "   stopped as it loads, with Ctrl-C and its output gone or by a kill of the script alone, and as it stops the"
    echo "   app: the database as it was, the app runs, no decrypted dump stays"
}

# Puts the program $1 in front of the real one, in a folder every user reaches, as psql is run as the app's user: a
# Python script $2 that gets the real program's path as its first argument. It runs alone in its process, as the real
# one does, so that ending it ends all of it.
delay_program() {
    vps install -d -m 755 /opt/restore-probe
    vps sh -c "{ printf '#!/usr/bin/python3\nimport os, sys, time, subprocess\nreal = \"/usr/bin/$1\"\n'; cat; } \
        > /opt/restore-probe/$1 && chmod 755 /opt/restore-probe/$1" <<< "$2"
}
# Starts a restore of myapp with the arguments $@, ends its script alone, not what it waits for, once a program of
# delay_program has marked /tmp/restore-probe-now, and waits for the script's end: then nothing it started may hold the
# lock of deploys any more. Waits for what it might have left to be through, and prints what the restore said.
end_restore_at_the_mark() {
    vps rm -f /tmp/restore-probe-now /root/restore-ended.txt
    vps sh -c "setsid sh -c 'echo \$\$ > /root/restore-ended.pid; exec env PATH=/opt/restore-probe:\$PATH \
        /usr/local/sbin/myapp-restore $*' > /root/restore-ended.txt 2>&1 < /dev/null &"
    for _ in {1..300}; do vps test -e /tmp/restore-probe-now && break; sleep 0.2; done
    vps test -e /tmp/restore-probe-now || fail "the restore never came to the mark: $(vps cat /root/restore-ended.txt)"
    vps sh -c 'kill -TERM "$(cat /root/restore-ended.pid)"
        while kill -0 "$(cat /root/restore-ended.pid)" 2>/dev/null; do sleep 0.1; done'
    vps flock -n /srv/myapp/.deploy.lock true ||
        fail "a program of the ended restore holds the lock of deploys: $(vps cat /root/restore-ended.txt)"
    # A program the script left goes on for at most its delay of ten seconds.
    sleep 12
    vps cat /root/restore-ended.txt
}

# Where only the restore's script is ended, not the program it waits for, nothing goes on after it, and what it says is
# what happened. Each of the three steps can be run on its own, as a counter-check does.
check_ended_restore_says_what_it_did() {
    ended_while_fetching
    ended_as_the_load_committed
    ended_as_the_app_starts
    for _ in $(seq 30); do [[ $(status /up) == 200 ]] && break; sleep 1; done
    [[ $(status /up) == 200 ]] || fail "/up after the ended restores"
    echo "   the script alone ended as restic fetched: no decrypted snapshot came back, the locks are free; as the load"
    echo "   had committed: it says the database is the backup's; as it started the app: it says the backup is in place"
}

# A dump of myapp whose table restore_ended has ten rows, which the database no longer has.
ended_dump=/var/backups/myapp/ended.dump
dump_with_ten_rows() {
    in_database myapp "DROP TABLE IF EXISTS restore_ended" > /dev/null
    vps runuser -u myapp -- psql -q --set ON_ERROR_STOP=1 myapp \
        -c "CREATE TABLE restore_ended AS SELECT n FROM generate_series(1, 10) n"
    vps sh -c "runuser -u postgres -- pg_dump --format=custom myapp > $ended_dump"
    in_database myapp "DELETE FROM restore_ended" > /dev/null
}

# Ended while restic fetches: the decrypted snapshot doesn't come back after it was removed, and the locks are free.
ended_while_fetching() {
    local out
    delay_program restic '
open("/tmp/restore-probe-now", "w").close()
time.sleep(10)
os.execv(real, [real] + sys.argv[1:])'
    out=$(end_restore_at_the_mark latest)
    vps rm -r /opt/restore-probe
    [[ -z $(restore_folders myapp) ]] || fail "restic fetched on after the script ended: $(restore_folders myapp)"
    vps systemctl is-active -q myapp-web myapp-queue myapp-schedule.timer ||
        fail "ended as it fetched, the app is off: $out"
}

# Ended as the load of the database has just committed: it says the database is the backup's.
ended_as_the_load_committed() {
    local out
    dump_with_ten_rows
    delay_program psql '
done = subprocess.run([real] + sys.argv[1:]).returncode
if done == 0 and "--single-transaction" in sys.argv:
    open("/tmp/restore-probe-now", "w").close()
    time.sleep(10)
sys.exit(done)'
    out=$(end_restore_at_the_mark "$ended_dump")
    vps rm -r /opt/restore-probe
    [[ $(in_database myapp "SELECT count(*) FROM restore_ended") == 10 ]] || fail "the load didn't commit: $out"
    [[ $out == *"halfway, and the app starts on a mix. From the backup: the app's database."* ]] ||
        fail "ended as the load had committed: $out"
    vps systemctl is-active -q myapp-web myapp-queue myapp-schedule.timer || fail "ended as it loaded, the app is off"
    in_database myapp "DROP TABLE restore_ended" > /dev/null
    vps rm "$ended_dump"
}

# Ended as it starts the app: it says that all of the backup is in place.
ended_as_the_app_starts() {
    local out
    dump_with_ten_rows
    delay_program systemctl '
if sys.argv[1:2] == ["start"] and not os.path.exists("/tmp/restore-probe-now"):
    open("/tmp/restore-probe-now", "w").close()
    time.sleep(10)
os.execv(real, [real] + sys.argv[1:])'
    out=$(end_restore_at_the_mark "$ended_dump")
    vps rm -r /opt/restore-probe
    [[ $out == *"The restore was ended while the app started, with the backup in place"* ]] ||
        fail "ended as it started the app: $out"
    [[ $(in_database myapp "SELECT count(*) FROM restore_ended") == 10 ]] || fail "the backup is not in place: $out"
    vps systemctl is-active -q myapp-web myapp-queue myapp-schedule.timer || fail "ended as it started, the app is off"
    in_database myapp "DROP TABLE restore_ended" > /dev/null
    vps rm "$ended_dump"
}

# A deploy of $1 keeps the dumps of the newest three deploys, and every dump a restore made of what was there before:
# that is the way back from it, until someone deletes it.
check_deploy_keeps_dumps_of_restores() {
    local dumps=/var/backups/myapp of_restores
    of_restores=$(vps sh -c "ls $dumps/before-restore-*.dump")
    (($(wc -l <<< "$of_restores") > 3)) || fail "too few dumps of restores to see a deploy delete one: $of_restores"
    vps touch -d 2020-01-01 "$dumps/before-00000000000a.dump" "$dumps/before-00000000000b.dump" \
        "$dumps/before-00000000000c.dump"
    deploy "$1"
    [[ $(vps sh -c "ls $dumps/before-restore-*.dump") == "$of_restores" ]] || fail "the deploy deleted a dump of a restore"
    [[ $(vps sh -c "ls $dumps/before-[0-9a-f]*.dump | wc -l") == 3 ]] ||
        fail "the deploy didn't keep three dumps of deploys: $(vps ls "$dumps")"
    echo "   the deploy kept the $(wc -l <<< "$of_restores") dumps of restores, and three of deploys"
}

# What the last run of myapp's backup said, and whether the one that runs now ends well.
backup_says() {
    vps journalctl --no-pager -o cat "_SYSTEMD_INVOCATION_ID=$(vps systemctl show -P InvocationID myapp-backup.service)"
}
backup_ends() {
    for _ in {1..300}; do
        [[ $(vps systemctl show -P ActiveState myapp-backup.service) == activating ]] || break
        sleep 0.2
    done
    [[ $(vps systemctl show -P ActiveState,Result myapp-backup.service | paste -sd ' ') == "inactive success" ]]
}

# A setup that runs again keeps the packages as they are, though apt has newer ones: a newer Caddy drops every
# connection, and needrestart may restart what uses a newer library. Here curl and Caddy are one version behind.
check_setup_upgrades_nothing() {
    local package offered installed older=() behind=(curl libcurl4t64 caddy)
    versions() { vps dpkg-query -W -f '${Package} ${Version}\n' "${behind[@]}"; }
    for package in "${behind[@]}"; do
        installed=$(vps dpkg-query -W -f '${Version}' "$package")
        # awk reads to the end: stopping at the first line would break the pipe, and vps would fail with 255.
        offered=$(vps apt-cache madison "$package" |
            awk -v installed="$installed" '$3 != installed && !found { print $3; found = 1 }')
        [[ -n $offered ]] || fail "apt has no other $package than $installed"
        older+=("$package=$offered")
    done
    vps env DEBIAN_FRONTEND=noninteractive apt-get install -y -q --allow-downgrades "${older[@]}" \
        > "$SIM_WORK/older-packages.log" 2>&1 || fail "${older[*]}, see $SIM_WORK/older-packages.log"
    installed=$(versions)
    offered=$(vps apt-get install -s "${behind[@]}")
    [[ $offered == *"Inst curl "* && $offered == *"Inst caddy "* ]] || fail "apt has nothing newer than $installed"
    setup_server > "$SIM_WORK/setup-older.log" 2>&1 || fail "the setup again, see $SIM_WORK/setup-older.log"
    [[ $(versions) == "$installed" ]] || fail "setup-server.sh upgraded: $(versions)"
    vps env DEBIAN_FRONTEND=noninteractive apt-get install -y -q --only-upgrade "${behind[@]}" \
        >> "$SIM_WORK/older-packages.log" 2>&1 || fail "the newer packages, see $SIM_WORK/older-packages.log"
    echo "   setup-server.sh again: no newer curl or Caddy, though apt has both"
}

# A restore replaces what is there, so it starts only on a word of what to bring back: without one, with --help, with
# an option it doesn't know or a name of nothing, it only says how, and the app runs on with its database and files.
check_restore_needs_a_source() {
    local running dumps out
    running=$(vps systemctl show -P InvocationID myapp-web)
    dumps=$(vps ls /var/backups/myapp)
    out=$(vps myapp-restore 2>&1) && fail "a restore without an argument went through: $out"
    [[ $out == *"sudo myapp-restore latest"* ]] || fail "a restore without an argument: $out"
    out=$(vps myapp-restore --help 2>&1) || fail "myapp-restore --help: $out"
    [[ $out == *"sudo myapp-restore latest"* ]] || fail "myapp-restore --help: $out"
    out=$(vps myapp-restore --snapshot latest 2>&1) &&
        fail "a restore with an option it doesn't know went through: $out"
    [[ $out == *"No option --snapshot."* ]] || fail "a restore with an option it doesn't know: $out"
    out=$(vps myapp-restore last 2>&1) && fail "a restore of a name of nothing went through: $out"
    [[ $out == *"last is neither a dump on this server nor the id of a snapshot."* ]] ||
        fail "a restore of a name of nothing: $out"
    [[ $(vps systemctl show -P InvocationID myapp-web) == "$running" ]] ||
        fail "a restore without a source stopped the app"
    [[ $(vps ls /var/backups/myapp) == "$dumps" ]] ||
        fail "a restore without a source made a dump: $(vps ls /var/backups/myapp)"
    [[ -z $(restore_folders myapp) ]] || fail "a restore without a source fetched a snapshot: $(restore_folders myapp)"
    vps test -e /srv/myapp/shared/storage/app/probe.txt || fail "a restore without a source took the files"
    echo "   myapp-restore without an argument, with --help, an option it doesn't know or a name of nothing: it says"
    echo "   how, and the app runs on with its database and files"
}

# A restore that starts while the backup dumps the database, held here by a lock on a table, is refused before it stops
# the app, and says what to do; the backup goes on.
check_backup_keeps_a_restore_out() {
    local waits= out
    vps runuser -u postgres -- psql -q "dbname=myapp application_name=holds-backup" -c "BEGIN" \
        -c "LOCK TABLE users IN ACCESS EXCLUSIVE MODE" -c "SELECT pg_sleep(600)" > /dev/null 2>&1 &
    for _ in {1..50}; do
        [[ -n $(in_database myapp "SELECT 1 FROM pg_stat_activity
            WHERE application_name = 'holds-backup' AND query LIKE 'SELECT pg_sleep%'") ]] && break
        sleep 0.2
    done
    vps systemctl start --no-block myapp-backup.service
    for _ in {1..100}; do
        waits=$(in_database postgres "SELECT 1 FROM pg_stat_activity
            WHERE datname = 'myapp' AND wait_event_type = 'Lock' AND application_name = 'pg_dump'")
        [[ -n $waits ]] && break
        sleep 0.2
    done
    [[ -n $waits ]] || fail "the backup never came to the database: $(backup_says)"

    out=$(vps myapp-restore latest 2>&1) && fail "a restore went through during a backup: $out"
    [[ $out == *"or stop it: systemctl stop myapp-backup.service"* ]] || fail "a restore during a backup: $out"
    vps systemctl is-active --quiet myapp-web || fail "the refused restore stopped the app"

    in_database postgres "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
        WHERE application_name = 'holds-backup'" > /dev/null
    backup_ends || fail "the backup after the refused restore: $(backup_says)"
    echo "   a restore during a backup: refused, the app ran on, and the backup came to its end"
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

# What the running Caddy serves, from its admin API: a file in /etc/caddy alone doesn't show it. On a busy machine the
# API can be away for a moment after a restart, so a call it doesn't answer is tried again, ten times a second apart,
# before this gives up; what it answers is for the caller to check once, so a wrong configuration fails at once.
caddy_runs() {
    for _ in {1..10}; do
        vps curl -fsS --unix-socket /run/caddy/admin.sock http://localhost/config/ 2>/dev/null && return
        sleep 1
    done
    return 1
}
no_admin_api="Caddy's admin API didn't answer"

# A red step that restarts Caddy, explained in the proof: what the script that ran said, in $SIM_WORK/$2, what Caddy
# logged since the step began at $1, and whether its admin socket was there.
fail_with_caddy_state() {
    local since=$1 log=$SIM_WORK/$2
    shift 2
    {
        echo "== $log"
        cat "$log"
        echo "== journalctl -u caddy --since '$since'"
        caddy_log_since "$since"
        echo "== ls -l /run/caddy"
        vps ls -l /run/caddy
    } >&2 || true
    fail "$@"
}

# A run that stops after it wrote a changed configuration, then one that goes through: the running Caddy takes the
# change, though the files were the same before and after the second run.
check_stopped_run_is_taken() {
    local folder=${1:-/root/deploy} since running
    since=$(now_on_the_server)
    vps systemctl stop postgresql
    if add_app "$second" moved.test 8001 "$folder" > "$SIM_WORK/stopped-add-app.log" 2>&1; then
        vps systemctl start postgresql
        fail_with_caddy_state "$since" stopped-add-app.log "add-app.sh went through without its database"
    fi
    vps systemctl start postgresql
    add_app "$second" moved.test 8001 "$folder" >> "$SIM_WORK/stopped-add-app.log" 2>&1 ||
        fail_with_caddy_state "$since" stopped-add-app.log "add-app.sh after a stopped run"
    running=$(caddy_runs) ||
        fail_with_caddy_state "$since" stopped-add-app.log "add-app.sh after a stopped run: $no_admin_api"
    grep -q '"moved.test"' <<< "$running" ||
        fail_with_caddy_state "$since" stopped-add-app.log \
            "add-app.sh after a stopped run: the running Caddy doesn't serve moved.test"
    echo "   add-app.sh stops at the database with a new domain, then goes through: Caddy serves moved.test"
    vps sh -c "cp -a $folder /root/deploy-stops && sed -i 's/^systemctl enable caddy$/exit 1/' /root/deploy-stops/setup-server.sh"
    if setup_server /root/deploy-stops ops@moved.test > "$SIM_WORK/stopped-setup.log" 2>&1; then
        fail_with_caddy_state "$since" stopped-setup.log "the setup-server.sh that stops went through"
    fi
    vps rm -rf /root/deploy-stops
    setup_server "$folder" ops@moved.test >> "$SIM_WORK/stopped-setup.log" 2>&1 ||
        fail_with_caddy_state "$since" stopped-setup.log "setup-server.sh after a stopped run"
    running=$(caddy_runs) ||
        fail_with_caddy_state "$since" stopped-setup.log "setup-server.sh after a stopped run: $no_admin_api"
    grep -q '"ops@moved.test"' <<< "$running" ||
        fail_with_caddy_state "$since" stopped-setup.log \
            "setup-server.sh after a stopped run: the running Caddy doesn't have the new ACME address"
    echo "   setup-server.sh stops after writing a new ACME address, then goes through: Caddy has it"
    { setup_server "$folder" && add_app "$second" "$second_domain" 8001 "$folder"; } >> "$SIM_WORK/stopped-setup.log" 2>&1 ||
        fail_with_caddy_state "$since" stopped-setup.log "setting $second and the ACME address back"
    running=$(caddy_runs) ||
        fail_with_caddy_state "$since" stopped-setup.log "setting $second and the ACME address back: $no_admin_api"
    if ! grep -q "\"$second_domain\"" <<< "$running" || grep -q moved.test <<< "$running"; then
        fail_with_caddy_state "$since" stopped-setup.log \
            "the running Caddy didn't take $second_domain and ops@$domain back"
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
    BINARY=$tenants RELEASE_FEATURES=tenancy build_release tenancy
    BINARY=$tenants RELEASE_FEATURES=tenancy build_release tenancy2 'use laravel::db::Transaction;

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
    for key in admin myapp "$second" "$tenants" backup; do
        rm -f -- "$SIM_WORK/${key:?}" "$SIM_WORK/$key.pub"
        ssh-keygen -q -t ed25519 -N "" -C "$key@simulation" -f "$SIM_WORK/$key"
        chmod 644 "$SIM_WORK/$key"
    done
    write_zones 127.0.0.1
    compose up -d --build --quiet-pull
    write_zones "$(vps_address)"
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
    check_setup_upgrades_nothing
    show vps systemctl is-enabled myapp-backup.timer "$second-backup.timer"

    step "The client"
    client install -d -m 700 /root/.ssh
    for key in admin myapp "$second" "$tenants"; do client install -m 600 "/sim/$key" "/root/.ssh/$key"; done
    client sh -c 'printf "StrictHostKeyChecking accept-new\n" > /root/.ssh/config'
    client sh -c 'curl -sS --cacert /sim/pebble-minica.pem https://pebble:15000/roots/0 > /root/pebble-root.pem'

    step "First deploy: v1 ($(release v1))"
    deploy v1
    [[ $(status /up) == 200 ]] || fail "/up after the first deploy"
    vps systemctl is-active --quiet myapp-schedule.timer || fail "the scheduler does not run after the first deploy"
    show current
    # The program names the commit it was built from, the one in the release's REVISION.
    about=$(vps sh -c "cd /srv/myapp/current && runuser -u myapp -- ./myapp about")
    grep -qF ": $(current)" <<< "$about" || fail "about doesn't name the release's commit $(current): $about"
    echo "$about"

    step "1. HTTPS from a real ACME exchange, with the app's security headers"
    show https -I "https://$domain/login"
    headers=$(https -I "https://$domain/login")
    grep -qi '^strict-transport-security: max-age=' <<< "$headers" || fail "no HSTS"
    grep -qi "^content-security-policy: .*nonce-" <<< "$headers" || fail "no CSP with a nonce"
    grep -qi '^x-content-type-options: nosniff' <<< "$headers" || fail "no nosniff"
    check_log_keeps_no_secrets
    check_long_path_refused "$domain"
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
    vps mv /etc/systemd/system/apps.slice /root/apps.slice.away
    if add_app third third.test 8002 >/dev/null 2>"$SIM_WORK/refused.txt"; then fail "an app without apps.slice"; fi
    vps mv /root/apps.slice.away /etc/systemd/system/apps.slice
    grep -q 'run setup-server.sh first' "$SIM_WORK/refused.txt" ||
        fail "without apps.slice: $(cat "$SIM_WORK/refused.txt")"
    echo "   a server without the apps' shared memory limit: $(cat "$SIM_WORK/refused.txt")"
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
    check_restore_needs_a_source
    echo "the disaster: the database and the file are gone"
    vps systemctl stop myapp-web myapp-queue myapp-schedule.timer
    vps runuser -u postgres -- dropdb --force myapp
    vps runuser -u postgres -- createdb --owner myapp myapp
    vps rm /srv/myapp/shared/storage/app/probe.txt
    check_error_log_keeps_no_secrets
    vps systemctl start myapp-web myapp-queue myapp-schedule.timer
    echo "sign-in on the empty database: $(client browser send POST /login "{\"email\": \"probe@$domain\", \"password\": \"correct horse battery\"}")"
    show vps myapp-restore latest
    show vps cat /srv/myapp/shared/storage/app/probe.txt
    for _ in $(seq 30); do [[ $(status /up) == 200 ]] && break; sleep 1; done
    login
    profile
    wait
    cat "$SIM_WORK/during-restore-second.txt"
    none_failed during-restore-second.txt

    check_backup_keeps_a_restore_out
    check_broken_restore_leaves_no_half
    check_stopped_restore_starts_the_app
    check_ended_restore_says_what_it_did

    step "5b. $second backs up and restores its own, while myapp keeps answering"
    keep_asking "$domain" during-second-restore.txt
    vps sh -c "echo 'a file of $second' > /srv/$second/shared/storage/app/probe.txt && chown second_app: /srv/$second/shared/storage/app/probe.txt"
    show vps systemctl start "$second-backup.service"
    vps rm "/srv/$second/shared/storage/app/probe.txt"
    show vps "$second-restore" latest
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
    check_restore_keeps_others_out "/var/backups/myapp/before-$(revision v2).dump" v2
    if grep -q . <<< "$(vps runuser -u postgres -- psql -tA myapp -c '\d deploy_probes')"; then
        fail "deploy_probes outlived the restore"
    fi
    echo "deploy_probes: gone"
    check_deploy_keeps_dumps_of_restores v2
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
    # A reset link keeps its token in the fragment; one whose fragment a mail client turned into a query sends it.
    status "/reset-password?token=a-secret-token&email=someone@example.com" >/dev/null
    # The journal has it a moment later.
    for _ in {1..50}; do
        logged=$(vps journalctl -u caddy -o cat --no-pager | grep -o '"uri":"/reset-password?[^"]*"' | tail -1) && break
        sleep 0.2
    done
    echo "a reset link in Caddy's log: $logged"
    [[ $logged == '"uri":"/reset-password?token=REDACTED&email=REDACTED"' ]] || fail "the access log keeps reset tokens"
    show vps ufw status
    show vps sh -c 'install --version | head -1; sudo --version | head -1; systemctl is-active ssh.socket; dpkg -s snapd 2>&1 | head -1' 
    show vps systemd-analyze security myapp-web.service --no-pager | tail -1
    check_memory_limits myapp-web myapp-queue myapp-schedule "$second-web" "$second-queue" "$second-schedule"
    check_apps_limit_spares_the_rest
    show vps journalctl -u myapp-web -n 3 --no-pager -o cat
    show vps journalctl -u caddy -n 1 --no-pager -o cat
    show vps unattended-upgrades --dry-run

    step "9. An app with tenants beside them: $tenants on $tenants_domain and its tenants' hosts ($(release tenancy))"
    use_dns
    add_tenancy_app "$tenants" "$tenants_domain" 8002 > "$SIM_WORK/tenancy.log" 2>&1 ||
        fail "add-app.sh --tenancy, see $SIM_WORK/tenancy.log"
    grep '^==\|^   ' "$SIM_WORK/tenancy.log"
    vps sed -i -e 's/^MAIL_HOST=.*/MAIL_HOST=mailpit/' -e 's/^MAIL_PORT=.*/MAIL_PORT=1025/' "/srv/$tenants/shared/.env"
    running=$(caddy_runs) || fail "add-app.sh --tenancy: $no_admin_api"
    grep -q "127.0.0.1:8002/tenancy/tls-ask" <<< "$running" || fail "Caddy runs without the question to $tenants"
    if vps test -e /etc/caddy/fallback/421.caddy; then fail "the 421 site stayed beside the tenants' site"; fi
    echo "1. Caddy took the global question and the site for every other host; the 421 site went"
    deploy tenancy "$tenants"
    [[ $(status /up "$tenants_domain") == 200 ]] || fail "/up of $tenants"

    make_tenant acme --name Acme --admin "boss@acme.test" | tail -2
    [[ $(status /login "acme.$tenants_domain") == 200 ]] || fail "the login page of tenant acme"
    show client sh -c "openssl s_client -connect acme.$tenants_domain:443 -servername acme.$tenants_domain </dev/null 2>/dev/null | openssl x509 -noout -issuer -ext subjectAltName"
    if https -s -o /dev/null "https://nobody.$tenants_domain/up" 2>/dev/null; then fail "a subdomain no tenant has got a certificate"; fi
    [[ $(in_database "${tenants}_acme" "SELECT email FROM users") == boss@acme.test ]] || fail "acme's first super admin"
    [[ -z $(in_database "$tenants" "SELECT email FROM users WHERE email = 'boss@acme.test'") ]] || fail "acme's admin is in $tenants' own database"
    mail_of() { client sh -c "curl -s 'http://mailpit:8025/api/v1/search?query=to:$1' | jq -r '.messages[0].ID // empty'"; }
    for _ in $(seq 120); do [[ -n $(mail_of boss@acme.test) ]] && break; sleep 1; done
    [[ -n $(mail_of boss@acme.test) ]] || fail "the mail with the first password's link did not arrive: tenants:work"
    link=$(client sh -c "curl -s http://mailpit:8025/api/v1/message/$(mail_of boss@acme.test) | jq -r .Text" | grep -o "https://[^ ]*/reset-password[^ ]*" | head -1)
    [[ $link == "https://acme.$tenants_domain/reset-password#"* ]] || fail "the first password's link points to ${link%%#*}"
    echo "2. tenant acme: a certificate on demand, its admin in its own database, the mail sent by its worker, the link"
    echo "   at its host (${link%%#*}); a subdomain no tenant has: no TLS handshake"

    as_tenants tenants:domains:add acme shop.kunde.test > "$SIM_WORK/domain.txt"
    token=$(grep -oP 'with the value `\K[^`]+' "$SIM_WORK/domain.txt")
    [[ -n $token ]] || fail "tenants:domains:add named no record: $(cat "$SIM_WORK/domain.txt")"
    if https -s -o /dev/null https://shop.kunde.test/up 2>/dev/null; then fail "a domain DNS didn't prove got a certificate"; fi
    write_zones "$(vps_address)" "_tenancy.shop 60 IN TXT \"$token\""
    for _ in $(seq 20); do
        grep -q 'shows its record' < <(as_tenants tenants:domains:check --host shop.kunde.test 2>&1) && break
        sleep 1
    done
    as_tenants tenants:domains:primary shop.kunde.test 2>&1 | tail -1
    [[ $(status /login shop.kunde.test) == 200 ]] || fail "the login page at shop.kunde.test"
    moved=$(https -s -o /dev/null -w '%{http_code} %{redirect_url}' "https://acme.$tenants_domain/login")
    [[ $moved == "308 https://shop.kunde.test/login" ]] || fail "acme's subdomain after the primary changed: $moved"
    echo "3. shop.kunde.test: no certificate before its TXT record, then one; acme.$tenants_domain: $moved"

    echo "4. the question for a certificate from outside:"
    check_tls_ask_walls
    check_long_path_refused "$tenants_domain" "acme.$tenants_domain"
    check_tenancy_log_keeps_no_secrets
    echo "5. what add-app.sh refuses beside an app with tenants:"
    check_second_tenancy_app_refused
    make_tenant beta --name Beta | tail -1
    echo "6. the tenants' databases:"
    check_tenants_kept_apart
    check_provisioner_url_kept_to_its_process

    deploy tenancy2 "$tenants"
    for slug in acme beta; do
        [[ -n $(in_database "${tenants}_$slug" "SELECT to_regclass('deploy_probes')") ]] ||
            fail "the deploy of $(release tenancy2) did not migrate tenant $slug"
    done
    echo "the deploy of $(release tenancy2) migrated $tenants and the databases of acme and beta"
    echo "7. backups of every tenant's database, and a restore of all of them from one snapshot:"
    check_tenants_backed_up_and_restored
    check_tenant_cannot_stop_restores
    check_broken_tenant_dump
    check_dumps_hold_against_owner_settings

    check_memory_limits "$tenants-web" "$tenants-queue" "$tenants-schedule" "$tenants-tenants-work" \
        "$tenants-tenants-schedule" "$tenants-tenants-provision"

    compose restart vps
    sleep 3
    use_dns
    for _ in $(seq 60); do [[ $(status /login shop.kunde.test) == 200 ]] && break; sleep 1; done
    [[ $(status /login shop.kunde.test) == 200 ]] || fail "tenant acme after a reboot"
    [[ $(status /up "$domain") == 200 && $(status /up "$second_domain") == 200 ]] || fail "the other apps after the reboot"
    show vps systemctl is-active "$tenants-web" "$tenants-queue" "$tenants-tenants-work" "$tenants-tenants-schedule" \
        "$tenants-tenants-provision" "$tenants-schedule.timer"
    echo "8. after a reboot: tenant acme at its domain, the other apps, every service of $tenants"

    step "8. Measured"
    for unit in myapp-web myapp-queue "$second-web" "$second-queue"; do
        echo "$unit: $(($(vps systemctl show -P MemoryCurrent "$unit") / 1024 / 1024)) MiB"
    done
    https -o /dev/null -w '/login over Caddy: %{time_total} s\n' "https://$domain/login"
    for unit in "$tenants-web" "$tenants-tenants-work" "$tenants-tenants-schedule" "$tenants-tenants-provision"; do
        echo "$unit: $(($(vps systemctl show -P MemoryCurrent "$unit") / 1024 / 1024)) MiB"
    done
    https -o /dev/null -w "/login of a tenant over Caddy: %{time_total} s\n" https://shop.kunde.test/login
    du -h "$SIM_WORK/releases/$(release v1)"
    echo
    echo "PROVEN"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main 2>&1 | tee "$SIM_WORK/proof.log"
    exit "${PIPESTATUS[0]}"
fi
