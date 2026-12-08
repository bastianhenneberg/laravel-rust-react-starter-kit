#!/usr/bin/env bash
# Runs the jobs of .github/workflows/ci.yml on this machine, in Docker, with the versions ci.yml pins: Rust from
# .github/rust-version, Node, Postgres, cargo-shear and the cargo-deny of the pinned cargo-deny-action. A run here
# answers what a run on GitHub would, without one.
#
#   scripts/like-ci.sh                      every job
#   scripts/like-ci.sh frontend setup       only these: cleanliness, dependencies, frontend, rust, setup, rust-stable
#
# Where .github/workflows/starter-drift.yml exists, the job drift runs scripts/starter-export/drift.sh against a fresh
# clone of the repository that workflow compares with. The copy has no history, so it names the files that differ but
# not which side changed: drift.sh in the checkout itself tells that.
#
# Each job starts from a fresh copy of the working tree, as a clone would be: what git tracks or would track,
# uncommitted changes included, nothing it ignores (no .env, node_modules or target). Commit first, and the run
# checks what a push sends. The Rust job is scripts/rust-like-ci.sh. Rust (stable), as on GitHub, only warns.
#
# Downloads, builds and the last log of each job are kept in ~/.cache/<folder of the checkout>-ci, owned by you;
# delete the folder to free the space. The last lines name each job's exit code, time and tests.
set -euo pipefail

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
ci=$root/.github/workflows/ci.yml
rust_version=$(cat "$root/.github/rust-version")
# The same names as scripts/rust-like-ci.sh, so the Setup job builds on the Rust job's cache.
name=$(basename "$root" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9._\n-' '-')-ci
cache="${XDG_CACHE_HOME:-$HOME/.cache}/$name"
run="$name-$$"

pinned() {
    grep -m1 -oP "$1" "$ci" || { echo "ci.yml no longer names $2" >&2; exit 1; }
}
node=$(pinned 'node-version:\s*\K\S+' 'a node-version')
postgres=$(pinned 'image:\s*\Kpostgres:\S+' 'a postgres image')
shear=$(pinned 'tool:\s*cargo-shear@\K\S+' 'a cargo-shear version')
deny_action=$(pinned 'cargo-deny-action@\K[0-9a-f]{40}' 'a pinned cargo-deny-action')

all=(cleanliness dependencies frontend rust setup rust-stable)
drift=$root/.github/workflows/starter-drift.yml
if [[ -f $drift ]]; then
    starter=$(grep -m1 -oP 'repository:\s*\K\S+' "$drift") || { echo "starter-drift.yml names no repository" >&2; exit 1; }
    all+=(drift)
fi
if (($#)); then jobs=("$@"); else jobs=("${all[@]}"); fi
for id in "${jobs[@]}"; do
    [[ " ${all[*]} " == *" $id "* ]] || { echo "unknown job $id; the jobs are: ${all[*]}" >&2; exit 2; }
done

mkdir -p "$cache/$rust_version/cargo" "$cache/$rust_version/target" "$cache/npm" "$cache/tools" "$cache/work" "$cache/logs"

cleanup() {
    docker rm -fv "$run-postgres" >/dev/null 2>&1 || true
}
trap cleanup EXIT

# A fresh clone of the working tree in $1, a repository of one commit, as scripts/check-clean.sh needs one.
fresh_copy() {
    rm -rf -- "${1:?}"
    mkdir -p "$1"
    git -C "$root" ls-files -z --cached --others --exclude-standard |
        while IFS= read -r -d '' file; do
            [[ -e $root/$file || -L $root/$file ]] && printf '%s\0' "$file"
        done |
        tar -C "$root" --null -T - -c | tar -C "$1" -x
    git -C "$1" init -q
    git -C "$1" add -A
    git -C "$1" -c user.name=like-ci -c user.email=like-ci@localhost commit -qm "like-ci copy"
}

# As yourself, so nothing in the copy or the cache belongs to root; CI=true as on GitHub's runners.
container() {
    docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp -e CI=true -e CARGO_TERM_COLOR=always "$@"
}

steps='step() { echo "== $*"; "$@"; }'

job_cleanliness() {
    local work=$cache/work/cleanliness
    fresh_copy "$work"
    container -v "$work:/work" -w /work -v "$cache/$rust_version/cargo:/cache/cargo" -v "$cache/tools:/cache/tools" \
        -e CARGO_HOME=/cache/cargo -e PATH="/cache/tools/cargo-shear-$shear/bin:/usr/local/cargo/bin:/usr/bin:/bin" \
        -e SHEAR="$shear" "rust:$rust_version" bash -euo pipefail -c "$steps"'
            [[ -x /cache/tools/cargo-shear-$SHEAR/bin/cargo-shear ]] ||
                cargo install --quiet --locked --root "/cache/tools/cargo-shear-$SHEAR" "cargo-shear@$SHEAR"
            step cargo shear --deny-warnings --locked
            step scripts/check-clean.sh
        '
}

job_dependencies() {
    local work=$cache/work/dependencies deny
    fresh_copy "$work"
    # The cargo-deny that the pinned action's image installs.
    deny=$(curl -fsSL "https://raw.githubusercontent.com/EmbarkStudios/cargo-deny-action/$deny_action/Dockerfile" |
        sed -n 's/^ENV deny_version="\(.*\)"$/\1/p')
    [[ -n $deny ]] || { echo "the cargo-deny version of cargo-deny-action@$deny_action couldn't be read" >&2; return 1; }
    if [[ ! -x $cache/tools/cargo-deny-$deny/cargo-deny ]]; then
        mkdir -p "$cache/tools/cargo-deny-$deny"
        curl -fsSL "https://github.com/EmbarkStudios/cargo-deny/releases/download/$deny/cargo-deny-$deny-x86_64-unknown-linux-musl.tar.gz" |
            tar -xz -C "$cache/tools/cargo-deny-$deny" --strip-components=1
    fi
    container -v "$work:/work" -w /work -v "$cache/$rust_version/cargo:/cache/cargo" \
        -v "$cache/tools/cargo-deny-$deny:/cache/deny:ro" -e CARGO_HOME=/cache/cargo "rust:$rust_version" \
        bash -euo pipefail -c "$steps"'
            step /cache/deny/cargo-deny --version
            step /cache/deny/cargo-deny --log-level warn --manifest-path ./Cargo.toml --all-features check
        '
    container -v "$work:/work" -w /work -v "$cache/npm:/cache/npm" -e npm_config_cache=/cache/npm "node:$node" \
        bash -euo pipefail -c "$steps"'
            step npm audit --audit-level=moderate
        '
}

job_frontend() {
    local work=$cache/work/frontend
    fresh_copy "$work"
    container -v "$work:/work" -w /work -v "$cache/npm:/cache/npm" -e npm_config_cache=/cache/npm "node:$node" \
        bash -euo pipefail -c "$steps"'
            echo "node $(node --version), npm $(npm --version)"
            step npm ci
            step npm run types:check
            step npm run check
            step npm test
            step npm run knip
            step npm run build
        '
}

job_rust() {
    "$root/scripts/rust-like-ci.sh"
}

# Rust and Node in one image, as the Setup job's runner has both.
rust_node_image() {
    local image="$name-setup:$rust_version-node$node"
    printf '%s\n' "FROM node:$node AS node" "FROM rust:$rust_version" \
        'COPY --from=node /usr/local/bin/node /usr/local/bin/node' \
        'COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules' \
        'RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx' |
        docker build -q -t "$image" - >/dev/null
    echo "$image"
}

# The steps of ci.yml's Setup job, against a Postgres on 127.0.0.1 that trusts postgres, as .env.example expects.
job_setup() {
    local work=$cache/work/setup image
    fresh_copy "$work"
    image=$(rust_node_image)
    docker run -d --name "$run-postgres" -e POSTGRES_HOST_AUTH_METHOD=trust "$postgres" >/dev/null
    until docker exec "$run-postgres" pg_isready -U postgres -h 127.0.0.1 >/dev/null 2>&1; do sleep 1; done
    # In the Postgres container's network, where 127.0.0.1 is the database, the app and the asset server.
    container --network "container:$run-postgres" -v "$work:/work" -w /work \
        -v "$cache/$rust_version/cargo:/cache/cargo" -v "$cache/$rust_version/target:/cache/target" -v "$cache/npm:/cache/npm" \
        -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target -e CARGO_BUILD_BUILD_DIR=/cache/target \
        -e CARGO_INCREMENTAL=0 -e CARGO_PROFILE_DEV_DEBUG=0 -e npm_config_cache=/cache/npm "$image" \
        bash -euo pipefail -c '
            echo "== Setup without an address makes no account"
            scripts/setup.sh --no-interaction 2>&1 | tee setup-1.log
            if grep -q "/reset-password#token=" setup-1.log; then exit 1; fi

            echo "== Setup again makes the first super admin"
            SETUP_ADMIN_EMAIL=admin@example.com SETUP_ADMIN_NAME="First Admin" \
                scripts/setup.sh --no-interaction 2>&1 | tee setup-2.log
            grep -q "/reset-password#token=.*&first=1" setup-2.log
            grep -q "open the link above" setup-2.log

            echo "== Setup once more changes nothing"
            cp .env .env.before
            SETUP_ADMIN_EMAIL=someone-else@example.com scripts/setup.sh --no-interaction 2>&1 | tee setup-3.log
            cmp .env .env.before
            grep -q "admin@example.com still awaits their first password" setup-3.log
            if grep -q -e "/reset-password#token=" -e "open the link above" setup-3.log; then exit 1; fi

            echo "== npm run dev answers"
            LARAVEL_BYPASS_ENV_CHECK=1 npm run dev > dev.log 2>&1 &
            for _ in $(seq 120); do
                curl -fs -o /dev/null http://127.0.0.1:8000/up && curl -fs -o /dev/null http://localhost:5173/@vite/client && break
                sleep 1
            done
            cat dev.log
            curl -fsS -o /dev/null -w "/up %{http_code}\n" http://127.0.0.1:8000/up
            curl -fsS -o /dev/null -w "/login %{http_code}\n" http://127.0.0.1:8000/login
            curl -fsS -o /dev/null -w "vite %{http_code}\n" http://localhost:5173/@vite/client
        '
}

job_drift() {
    local work=$cache/work/drift image
    fresh_copy "$work"
    image=$(rust_node_image)
    git clone -q --depth 1 "https://github.com/$starter.git" "$work/.starter"
    container -v "$work:/work" -w /work -v "$cache/$rust_version/cargo:/cache/cargo" -v "$cache/npm:/cache/npm" \
        -e CARGO_HOME=/cache/cargo -e npm_config_cache=/cache/npm "$image" \
        bash -euo pipefail -c "$steps"'
            step scripts/starter-export/drift.sh .starter
        '
}

# The newest stable, which .github/rust-version will be raised to.
job_rust_stable() {
    local stable
    stable=$(curl -fsSL https://static.rust-lang.org/dist/channel-rust-stable.toml |
        sed -n '/^\[pkg\.rust\]$/,/^version/s/^version = "\([0-9]*\.[0-9]*\.[0-9]*\) .*/\1/p')
    [[ -n $stable ]] || { echo "the newest stable couldn't be read" >&2; return 1; }
    if [[ $stable == "$rust_version" ]]; then
        echo "The newest stable is $rust_version, the one the Rust job checks with."
        return 0
    fi
    "$root/scripts/rust-like-ci.sh" "$stable"
}

title() {
    case $1 in
    cleanliness) echo Cleanliness ;;
    dependencies) echo Dependencies ;;
    frontend) echo Frontend ;;
    rust) echo Rust ;;
    setup) echo 'Setup from a fresh clone' ;;
    rust-stable) echo 'Rust (stable)' ;;
    drift) echo 'Starter drift' ;;
    esac
}

# Passed and failed tests in a job's log: cargo test's and Vitest's summary lines.
tests() {
    sed 's/\x1b\[[0-9;]*m//g' "$1" | awk '
        /^test result:/ { for (i = 1; i <= NF; i++) { if ($(i + 1) ~ /^passed/) p += $i; if ($(i + 1) ~ /^failed/) f += $i } }
        /^ *Tests +[0-9]/ { for (i = 1; i <= NF; i++) { if ($(i + 1) ~ /^passed/) p += $i; if ($(i + 1) ~ /^failed/) f += $i } }
        END { if (p + f) printf "%d tests passed, %d failed", p, f }
    '
}

echo "== like-ci: Rust $rust_version, Node $node, $postgres, cargo-shear $shear, cargo-deny-action@${deny_action:0:7}"
docker pull -q "node:$node" >/dev/null
docker pull -q "$postgres" >/dev/null

failed=0
summary=()
for id in "${jobs[@]}"; do
    echo
    echo "==== $(title "$id")"
    start=$SECONDS
    set +e
    (set -e; "job_${id//-/_}") 2>&1 | tee "$cache/logs/$id.log"
    status=${PIPESTATUS[0]}
    set -e
    note=
    if ((status != 0)); then
        if [[ $id == rust-stable ]]; then note='(a warning, as on GitHub)'; else failed=1; fi
    fi
    summary+=("$(printf '%-26s exit %-3s %5ss  %s %s' "$(title "$id")" "$status" "$((SECONDS - start))" "$(tests "$cache/logs/$id.log")" "$note")")
done

echo
echo "== like-ci summary (logs in $cache/logs)"
printf '%s\n' "${summary[@]}"
exit "$failed"
