#!/usr/bin/env bash
# Runs the jobs of .github/workflows/ci.yml on this machine, in Docker, with the versions ci.yml pins: Rust from
# .github/rust-version, Node, Postgres, cargo-shear and the cargo-deny of the pinned cargo-deny-action. A run here
# answers what a run on GitHub would, without one.
#
#   scripts/like-ci.sh                       every job
#   scripts/like-ci.sh frontend setup        only these: cleanliness, dependencies, frontend, rust, rust-minimum,
#                                            rust-tenancy, setup, rust-stable
#   scripts/like-ci.sh rust-features         CI's Rust (each feature), which runs only when named: for each feature
#                                            a build may leave out, the app with just that one linted, as in CI,
#                                            and tested, which CI leaves out (about a quarter of an hour)
#   scripts/like-ci.sh --rust 1.102.0 rust   the Rust job with another Rust, as before raising .github/rust-version
#
# Each job starts from a fresh copy of the working tree, as a clone would be: what git tracks or would track,
# uncommitted changes included, nothing it ignores (no .env, node_modules or target). Commit first, and the run
# checks what a push sends. A crate that a Cargo.toml finds by path outside the working tree, such as a [patch] on
# ../some-crate, is mounted read-only where that path points, together with the repository it belongs to.
#
# Every Rust, the pinned one too, comes from rustup on the image rust:1, as on GitHub: Docker Hub may get the image of
# a release only days after it. The image with a Rust installed is kept, as <folder of the checkout>-ci:<version>, and
# the next run installs nothing until the image rust:1 itself changes. What Rust (stable) finds is only a warning, as on
# GitHub.
#
# Ctrl-C or a TERM stops the run at once: the running job's processes and every container of the run are removed, and
# the run ends with the signal's exit code (130 for Ctrl-C, 143 for TERM).
#
# Downloads, builds and the last log of each job are kept in ~/.cache/<folder of the checkout>-ci, owned by you;
# delete the folder to free the space. The copies of a run are removed at its end. The last lines name each job's
# exit code, time and tests, or `not run` and the reason for a job that ended before its first check. The run exits
# with the code of the first job that failed, broke off or didn't run, 101 for a failed cargo test.
set -euo pipefail
# A failure inside $(...) ends it, as everywhere else, instead of handing on what it printed so far.
shopt -s inherit_errexit

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
ci=$root/.github/workflows/ci.yml
rust_version=$(cat "$root/.github/rust-version")
if [[ ${1-} == --rust ]]; then
    rust_version=${2:?--rust needs a version, such as 1.102.0}
    shift 2
fi
# Docker takes lower case letters, digits and . _ - in a name.
name=$(basename "$root" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9._\n-' '-')-ci
cache="${XDG_CACHE_HOME:-$HOME/.cache}/$name"
run="$name-$$"
label="like-ci.run=$run"
work=$cache/work/$run

pinned() {
    grep -m1 -oP "$1" "$ci" || { echo "ci.yml no longer names $2" >&2; exit 1; }
}
node=$(pinned 'node-version:\s*\K\S+' 'a node-version')
postgres=$(pinned 'image:\s*\Kpostgres:\S+' 'a postgres image')
shear=$(pinned 'tool:\s*cargo-shear@\K\S+' 'a cargo-shear version')
deny_action=$(pinned 'cargo-deny-action@\K[0-9a-f]{40}' 'a pinned cargo-deny-action')

all=(cleanliness dependencies frontend rust rust-minimum rust-tenancy setup rust-stable)
named_only=(rust-features)
if (($#)); then jobs=("$@"); else jobs=("${all[@]}"); fi
for id in "${jobs[@]}"; do
    [[ " ${all[*]} ${named_only[*]} " == *" $id "* ]] || {
        echo "unknown job $id; the jobs are: ${all[*]} ${named_only[*]}" >&2
        exit 2
    }
done

# The repositories of the crates that a Cargo.toml finds by path outside the working tree, and theirs in turn.
dependency_roots=()
outside_tree() {
    local known
    for known in "$root" "${dependency_roots[@]}"; do
        [[ $1 == "$known" || $1 == "$known"/* ]] && return 1
    done
    return 0
}
path_dependencies() {
    local manifest relative dependency
    while IFS= read -r manifest; do
        while IFS= read -r relative; do
            dependency=$(realpath -m "$(dirname "$manifest")/$relative")
            outside_tree "$dependency" || continue
            [[ -d $dependency ]] || { echo "$manifest points to $relative, and $dependency doesn't exist" >&2; exit 1; }
            dependency_roots+=("$(git -C "$dependency" rev-parse --show-toplevel 2>/dev/null || echo "$dependency")")
            path_dependencies "${dependency_roots[-1]}"
        done < <(grep -oP '^[^#]*\bpath\s*=\s*"\K[^"]+' "$manifest" || true)
    done < <(find "$1" \( -name target -o -name node_modules -o -name .git \) -prune -o -name Cargo.toml -print)
}
path_dependencies "$root"
dependency_mounts=()
for dependency in "${dependency_roots[@]}"; do
    dependency_mounts+=(-v "$dependency:$(realpath -m "/work/$(realpath -m --relative-to="$root" "$dependency")"):ro")
done

mkdir -p "$cache/$rust_version/cargo" "$cache/$rust_version/target" "$cache/npm" "$cache/tools" "$cache/logs" "$work"

remove_containers() {
    local containers
    mapfile -t containers < <(docker ps -aq --filter "label=$label")
    ((${#containers[@]} == 0)) || docker rm -fv "${containers[@]}" >/dev/null 2>&1 || true
}
job=
stop() {
    local status=$1
    trap '' INT TERM HUP PIPE
    echo "== like-ci stopped: removing the run's processes and containers" >&2 || true
    if [[ -n $job ]]; then
        kill -TERM -- "-$job" 2>/dev/null || true
        remove_containers
        for _ in {1..30}; do
            kill -0 -- "-$job" 2>/dev/null || break
            sleep 1
        done
        kill -KILL -- "-$job" 2>/dev/null || true
    fi
    exit "$status"
}
trap 'remove_containers; rm -rf -- "${work:?}"' EXIT
trap 'stop 129' HUP
trap 'stop 130' INT
trap 'stop 141' PIPE
trap 'stop 143' TERM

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
    docker run --rm --label "$label" "${dependency_mounts[@]}" --user "$(id -u):$(id -g)" \
        -e HOME=/tmp -e CI=true -e CARGO_TERM_COLOR=always "$@"
}

# A Postgres for the job $1, as ci.yml's service, its data in memory as there. The job's containers join its network,
# where it is 127.0.0.1.
start_postgres() {
    local id=$run-postgres-$1 tries=0
    shift
    docker run -d --name "$id" --label "$label" --tmpfs /var/lib/postgresql "$@" "$postgres" >/dev/null
    until docker exec "$id" pg_isready -U postgres -h 127.0.0.1 >/dev/null 2>&1; do
        ((++tries < 120)) || { echo "$id wasn't ready after two minutes" >&2; return 1; }
        sleep 1
    done
}

steps='step() { echo "== $*"; "$@"; }'

job_cleanliness() {
    local image
    fresh_copy "$work/cleanliness"
    image=$(rust_image "$rust_version")
    container -v "$work/cleanliness:/work" -w /work -v "$cache/$rust_version/cargo:/cache/cargo" -v "$cache/tools:/cache/tools" \
        -e CARGO_HOME=/cache/cargo -e PATH="/cache/tools/cargo-shear-$shear/bin:/usr/local/cargo/bin:/usr/bin:/bin" \
        -e SHEAR="$shear" "$image" bash -euo pipefail -c "$steps"'
            [[ -x /cache/tools/cargo-shear-$SHEAR/bin/cargo-shear ]] ||
                cargo install --quiet --locked --root "/cache/tools/cargo-shear-$SHEAR" "cargo-shear@$SHEAR"
            step cargo shear --deny-warnings --locked
            step scripts/check-clean.sh
        '
}

# The cargo-deny that the pinned action's image installs, checked against the checksum of its release.
cargo_deny() {
    local version release tools checksum
    version=$(curl -fsSL "https://raw.githubusercontent.com/EmbarkStudios/cargo-deny-action/$deny_action/Dockerfile" |
        sed -n 's/^ENV deny_version="\(.*\)"$/\1/p')
    [[ -n $version ]] || { echo "the cargo-deny version of cargo-deny-action@$deny_action couldn't be read" >&2; return 1; }
    tools=$cache/tools/cargo-deny-$version
    if [[ ! -x $tools/cargo-deny ]]; then
        release=https://github.com/EmbarkStudios/cargo-deny/releases/download/$version/cargo-deny-$version-x86_64-unknown-linux-musl.tar.gz
        mkdir -p "$tools"
        curl -fsSL -o "$tools/release.tar.gz" "$release"
        checksum=$(curl -fsSL "$release.sha256")
        echo "$checksum  $tools/release.tar.gz" | sha256sum --check --quiet ||
            { echo "cargo-deny $version doesn't match the checksum of its release" >&2; rm -rf -- "${tools:?}"; return 1; }
        tar -xzf "$tools/release.tar.gz" -C "$tools" --strip-components=1
        rm -f -- "${tools:?}/release.tar.gz"
    fi
    echo "$tools"
}

job_dependencies() {
    local deny image
    fresh_copy "$work/dependencies"
    image=$(rust_image "$rust_version")
    deny=$(cargo_deny)
    container -v "$work/dependencies:/work" -w /work -v "$cache/$rust_version/cargo:/cache/cargo" \
        -v "$deny:/cache/deny:ro" -e CARGO_HOME=/cache/cargo "$image" \
        bash -euo pipefail -c "$steps"'
            step /cache/deny/cargo-deny --version
            step /cache/deny/cargo-deny --log-level warn --manifest-path ./Cargo.toml --all-features check
        '
    container -v "$work/dependencies:/work" -w /work -v "$cache/npm:/cache/npm" -e npm_config_cache=/cache/npm "node:$node" \
        bash -euo pipefail -c "$steps"'
            step npm audit --audit-level=moderate
        '
}

job_frontend() {
    fresh_copy "$work/frontend"
    container -v "$work/frontend:/work" -w /work -v "$cache/npm:/cache/npm" -e npm_config_cache=/cache/npm "node:$node" \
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

# Node in an image of Rust, as a runner with setup-node has both.
node_layers=(
    'COPY --from=node /usr/local/bin/node /usr/local/bin/node'
    'COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules'
    'RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx'
)

# Builds the image of the Rust $1 with rustfmt and clippy, for $2 `node` with Node as well, and prints its name. Both
# share the layer with the Rust, which is installed once.
rust_image() {
    local version=$1 image="$name:$1${2:+-$2$node}"
    {
        if [[ ${2-} == node ]]; then echo "FROM node:$node AS node"; fi
        echo 'FROM rust:1'
        echo "RUN rustup toolchain install $version --profile minimal -c rustfmt,clippy && rustup default $version"
        if [[ ${2-} == node ]]; then printf '%s\n' "${node_layers[@]}"; fi
    } | docker build -q -t "$image" - >/dev/null
    echo "$image"
}

# The steps of ci.yml's Rust job with the Rust $1, against the Postgres the job has as its service; $2 instead of the
# Rust job's steps, for another job with the same tools, and $3 `node` for one that sets up Node as well.
rust_job() {
    local version=$1 image
    local checks=${2:-'
            step cargo fmt --all --check
            step cargo clippy --all-targets -- -D warnings
            step env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
            step cargo test
            step env APP_ENV=testing cargo run --quiet -- wayfinder:generate --check
        '}
    fresh_copy "$work/rust-$version"
    image=$(rust_image "$version" ${3:+"$3"})
    start_postgres "rust-$version" -e POSTGRES_PASSWORD=password -e POSTGRES_DB=laravel
    mkdir -p "$cache/$version/cargo" "$cache/$version/target"
    container --network "container:$run-postgres-rust-$version" -v "$work/rust-$version:/work" -w /work \
        -v "$cache/$version/cargo:/cache/cargo" -v "$cache/$version/target:/cache/target" -v "$cache/npm:/cache/npm" \
        -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target -e CARGO_BUILD_BUILD_DIR=/cache/target \
        -e CARGO_INCREMENTAL=0 -e CARGO_PROFILE_DEV_DEBUG=0 -e npm_config_cache=/cache/npm \
        -e DATABASE_URL=postgres://postgres:password@127.0.0.1:5432/laravel "$image" \
        bash -euo pipefail -c "$steps"'
            rustc --version
        '"$checks"
}

job_rust() {
    rust_job "$rust_version"
}

# CI's Rust (minimum) job: the app without the features a build may leave out, linted and tested, none of their
# crates in its tree, and its frontend type-checked and built without their pages.
job_rust_minimum() {
    rust_job "$rust_version" '
            step cargo clippy --all-targets --no-default-features -- -D warnings
            step cargo test --no-default-features
            echo "== none of the crates the features bring"
            tree=$(cargo tree --no-default-features --edges normal --prefix none)
            if grep -E "^(laravel-rust-api-tokens|laravel-rust-mcp-access|laravel-rust-monitor|laravel-rust-oauth|webauthn-rs|redis|aws-sdk-sqs) " <<< "$tree"; then exit 1; fi
            echo "== the frontend of this build"
            step env APP_ENV=testing cargo run --quiet --no-default-features -- wayfinder:generate
            step npm ci
            step npx tsc -p tsconfig.build.json --noEmit
            step npm run build
        ' node
}

# CI's Rust (tenants) job: the build with tenants, linted and tested, and linted with nothing but them; then its
# frontend, with the console's pages that the default build's files leave out.
job_rust_tenancy() {
    rust_job "$rust_version" '
            step cargo clippy --all-targets --features tenancy -- -D warnings
            step cargo test --features tenancy
            step cargo clippy --all-targets --no-default-features --features tenancy -- -D warnings
            echo "== the frontend of this build"
            export APP_ENV=testing CACHE_STORE=database SESSION_DRIVER=database QUEUE_CONNECTION=database \
                FEATURE_STORE=database WORKFLOW_STORE=database WITH_TENANTS=1
            step cargo run --quiet --features tenancy -- wayfinder:generate
            step npm ci
            step sed -i "/\"exclude\": \\[/d" tsconfig.json
            step npx tsc --noEmit
            step npx vp lint
            step npm run knip
            step npm test
            step npm run build
        ' node
}

# CI's Rust (each feature) job: the app with only one of the features of `default`, linted, for each of them; and,
# beyond CI, tested.
job_rust_features() {
    rust_job "$rust_version" '
            failed=()
            for feature in $(cargo metadata --no-deps --format-version 1 | grep -oP "\"default\":\[\K[^\]]*" | tr -d "\"" | tr , " "); do
                echo "== only $feature"
                { step cargo clippy --all-targets --no-default-features --features "$feature" -- -D warnings &&
                    step cargo test --no-default-features --features "$feature"; } || failed+=("$feature")
            done
            if ((${#failed[@]})); then echo "fails with only: ${failed[*]}"; exit 1; fi
        '
}

# The steps of ci.yml's Setup job, against a Postgres on 127.0.0.1 that trusts postgres, as .env.example expects.
job_setup() {
    local image
    fresh_copy "$work/setup"
    image=$(rust_image "$rust_version" node)
    start_postgres setup -e POSTGRES_HOST_AUTH_METHOD=trust
    # In the Postgres container's network, where 127.0.0.1 is the database, the app and the asset server.
    container --network "container:$run-postgres-setup" -v "$work/setup:/work" -w /work \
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

# CI's Rust (stable) job: the newest stable, which .github/rust-version will be raised to. As there, the tests run
# whether or not the lint passed.
job_rust_stable() {
    local stable
    stable=$(curl -fsSL https://static.rust-lang.org/dist/channel-rust-stable.toml |
        sed -n '/^\[pkg\.rust\]$/,/^version/s/^version = "\([0-9]*\.[0-9]*\.[0-9]*\) .*/\1/p')
    [[ -n $stable ]] || { echo "the newest stable couldn't be read" >&2; return 1; }
    if [[ $stable == "$rust_version" ]]; then
        echo "== skipped: the newest stable is $rust_version, the Rust the Rust job checks with"
        return 0
    fi
    rust_job "$stable" '
            lint=passed tests=passed
            step cargo clippy --all-targets -- -D warnings || lint=failed
            step cargo test || tests=failed
            echo "== $(rustc --version): lint $lint, tests $tests"
            [[ $lint == passed && $tests == passed ]]
        '
}

title() {
    case $1 in
    cleanliness) echo Cleanliness ;;
    dependencies) echo Dependencies ;;
    frontend) echo Frontend ;;
    rust) echo Rust ;;
    setup) echo 'Setup from a fresh clone' ;;
    rust-stable) echo 'Rust (stable)' ;;
    rust-minimum) echo 'Rust (minimum)' ;;
    rust-tenancy) echo 'Rust (tenants)' ;;
    rust-features) echo 'Rust (each feature)' ;;
    esac
}

# Passed and failed tests in a job's log: cargo test's and Vitest's summary lines. A tenant's process and the test that
# started it write into each other's lines, so a summary of cargo test may start mid-line, share its line with another
# or break after `test result:`. Its counts stay together, so they count wherever they stand.
tests() {
    sed 's/\x1b\[[0-9;]*m//g' "$1" | awk '
        /^ *Tests +[0-9]/ { for (i = 1; i <= NF; i++) { if ($(i + 1) ~ /^passed/) p += $i; if ($(i + 1) ~ /^failed/) f += $i } }
        {
            line = $0
            while (match(line, /[0-9]+ passed; [0-9]+ failed/)) {
                split(substr(line, RSTART, RLENGTH), count, " ")
                p += count[1]
                f += count[3]
                line = substr(line, RSTART + RLENGTH)
            }
        }
        END { if (p + f) printf "%d tests passed, %d failed", p, f }
    '
}

# Whether a job got as far as its first check, which `== ` announces in its log.
ran() {
    grep -q '^== ' "$1" && ! grep -q '^== skipped:' "$1"
}

# Whether Rust (stable) finished its checks and one of them failed, the only failure that is just a warning: a job
# broken off halfway, its container killed for example, names no outcome.
only_warned() {
    [[ $1 == rust-stable ]] && grep -q '^== rustc .*: lint .*failed' "$2"
}

# How a job ended, for its line in the summary: its exit code, unless it checked nothing.
outcome() {
    local status=$1 log=$2
    if grep -q '^== skipped:' "$log"; then
        echo 'skipped'
    elif ran "$log"; then
        echo "exit $status"
    else
        echo 'not run'
    fi
}

# What a job's line in the summary adds to that: why it checked nothing, only a warning, or tests counted only in part.
note() {
    local id=$1 status=$2 log=$3
    if grep -q '^== skipped:' "$log"; then
        sed -n 's/^== skipped: //p' "$log"
    elif ! ran "$log"; then
        sed 's/\x1b\[[0-9;]*m//g' "$log" | awk 'NF { line = $0 } END { print line ? line : "its log is empty" }'
    elif only_warned "$id" "$log"; then
        echo "only a warning, as on GitHub: $(sed -n 's/^== \(rustc .*: lint .*, tests .*\)/\1/p' "$log")"
    elif ((status != 0)) && [[ $id == rust && -n $(tests "$log") ]]; then
        echo 'so far: cargo test stops at the first test file with a failure'
    fi
}

images=()
for id in "${jobs[@]}"; do
    case $id in dependencies | frontend | setup | rust-minimum) images+=("node:$node") ;; esac
    case $id in rust | setup | rust-stable | rust-minimum | rust-tenancy | rust-features) images+=("$postgres") ;; esac
done
echo "== like-ci: Rust $rust_version, Node $node, $postgres, cargo-shear $shear, cargo-deny-action@${deny_action:0:7}"
((${#dependency_roots[@]} == 0)) || echo "== crates by path, mounted read-only: ${dependency_roots[*]}"
while IFS= read -r image; do
    docker pull -q "$image" >/dev/null
done < <(printf '%s\n' "${images[@]}" | sort -u | grep .)

failed=0
summary=()
for id in "${jobs[@]}"; do
    echo
    echo "==== $(title "$id")"
    start=$SECONDS
    # In a process group of its own, which a stop ends as a whole.
    set -m
    { (set -e; "job_${id//-/_}") 2>&1 | tee "$cache/logs/$id.log"; } &
    job=$!
    set +m
    status=0
    wait "$job" || status=$?
    job=
    remove_containers
    log=$cache/logs/$id.log
    if ((status != 0 && failed == 0)) && ! only_warned "$id" "$log"; then failed=$status; fi
    summary+=("$(printf '%-26s %-8s %5ss  %s' "$(title "$id")" "$(outcome "$status" "$log")" "$((SECONDS - start))" "$(tests "$log")")")
    note=$(note "$id" "$status" "$log")
    [[ -z $note ]] || summary[-1]+=" ($note)"
done

echo
echo "== like-ci summary (logs in $cache/logs)"
printf '%s\n' "${summary[@]}"
exit "$failed"
