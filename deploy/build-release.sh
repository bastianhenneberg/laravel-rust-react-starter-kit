#!/usr/bin/env bash
# Builds a release of the checked-out commit: the binary on Debian 12 with the Rust of .github/rust-version, which
# rustup installs, as Docker Hub may get the image of a release only days after it; the assets with Node 24, packed
# with everything the binary reads at run time into dist/<name>-<commit>.tar.zst plus its .sha256:
#
#   deploy/build-release.sh myapp
#
# The name is the app's on the server, add-app.sh's APP_NAME: the package Cargo.toml names is built and called that
# in the release. RELEASE_FEATURES builds it with these Cargo features besides the default ones, such as
# `RELEASE_FEATURES=tenancy` for an app with tenants (deploy/README.md, "2c. An app with tenants").
#
# A crate Cargo.toml finds by path outside the checkout is built as it lies beside it, mounted read-only; from a
# second worktree, beside the main one. Such a release is no longer built from a commit alone.
#
# Debian 12 has glibc 2.36, older than the server's (Ubuntu 26.04: 2.43), so the binary starts there; the check at the
# end refuses a binary that asks for more than OLDEST_GLIBC, because such a binary dies at startup before writing
# a single log line.
#
# Downloads and builds are kept per checkout in ~/.cache/<name>-release/<checkout>, so two worktrees never
# build into one target folder at once, and a second build in the same checkout waits for the first. Delete the
# folder to free the space; RELEASE_CACHE puts it elsewhere.
set -euo pipefail

OLDEST_GLIBC=2.36
binary=${1:?name the app as on the server, the APP_NAME of add-app.sh: deploy/build-release.sh myapp}
[[ $binary =~ ^[a-z][a-z0-9-]*$ ]] || { echo "$binary is no program name: lower case letters, digits and dashes" >&2; exit 1; }

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
cd "$root"

if [[ -n $(git status --porcelain --untracked-files=no) ]]; then
    echo "The working tree has changes; a release is built from a commit." >&2
    exit 1
fi

commit=$(git rev-parse --short=12 HEAD)
crate=$(sed -n '/^\[package\]/,/^\[/s/^name *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
[[ -n $crate ]] || { echo "Cargo.toml names no [package] to build." >&2; exit 1; }
rust=$(cat .github/rust-version)
cache=${RELEASE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/$binary-release/$(basename "$root")-$(printf %s "$root" | sha256sum | cut -c 1-8)}
mkdir -p "$cache"
exec 8> "$cache/.lock"
flock -w 3600 8 || { echo "Another build holds $cache for over an hour." >&2; exit 1; }
stage=$(mktemp -d)
trap 'rm -rf "${stage:?}"' EXIT
mkdir -p "$cache/cargo" "$cache/target" "$cache/npm" dist

# -m: git archive stamps every file with the commit's time, and cargo takes a program built after that for up to date:
# a commit older than the last build in this cache would ship the program of that build under its own name.
git archive HEAD | tar -xm -C "$stage"

checkout=$(cd "$(git rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
dependencies=()
while IFS= read -r relative; do
    dependency=$(realpath -m "$checkout/$relative")
    [[ $dependency == "$checkout" || $dependency == "$checkout"/* ]] && continue
    [[ -d $dependency ]] || { echo "Cargo.toml finds $relative by path, and $dependency doesn't exist." >&2; exit 1; }
    dependencies+=(-v "$dependency:$(realpath -m "/work/$relative"):ro")
done < <(grep -oP '^[^#]*\bpath\s*=\s*"\K[^"]+' Cargo.toml || true)
features=()
[[ -z ${RELEASE_FEATURES:-} ]] || features=(--features "$RELEASE_FEATURES")

echo "== binary (Rust $rust on Debian 12)"
image=$binary-release:rust-$rust
printf '%s\n' 'FROM rust:1-bookworm' "RUN rustup toolchain install $rust --profile minimal && rustup default $rust" |
    docker build -q -t "$image" - >/dev/null
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$stage:/work" -w /work "${dependencies[@]}" \
    -v "$cache/cargo:/cache/cargo" -v "$cache/target:/cache/target" \
    -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target -e CARGO_BUILD_BUILD_DIR=/cache/target \
    -e HOME=/tmp -e CARGO_TERM_COLOR=always -e APP_REVISION="$commit" \
    "$image" cargo build --release --locked --bin "$crate" "${features[@]}"
cp "$cache/target/release/$crate" "$stage/$binary"
# `about` names the commit the program was built from; one without it would name none, or another. Asked, not looked
# for in the file: the optimizer writes a string this short into the code, where no search finds it. Cache and session
# on the database, as on the server: the build with tenants starts with nothing else, and `about` opens no connection.
about=$(docker run --rm --user "$(id -u):$(id -g)" -v "$stage/$binary:/release/$binary:ro" -w /tmp "$image" \
    env -i HOME=/tmp APP_ENV=testing CACHE_STORE=database SESSION_DRIVER=database "/release/$binary" about 2>&1) || true
[[ $about == *"Revision: $commit"* ]] || {
    printf 'The program does not name its commit %s: cargo did not get APP_REVISION.\n%s\n' "$commit" "$about" >&2
    exit 1
}

echo "== assets (node:24-bookworm)"
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$stage:/work" -w /work -v "$cache/npm:/cache/npm" \
    -e HOME=/tmp -e npm_config_cache=/cache/npm \
    node:24-bookworm sh -c 'timeout 30m npm ci --no-audit --no-fund && npm run build'

echo "== glibc"
newest=$(objdump -T "$stage/$binary" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
echo "highest glibc symbol version: $newest (allowed: $OLDEST_GLIBC)"
if [[ $(printf '%s\n%s\n' "$newest" "$OLDEST_GLIBC" | sort -V | tail -1) != "$OLDEST_GLIBC" ]]; then
    echo "The binary needs glibc $newest; build it in an image with glibc $OLDEST_GLIBC." >&2
    exit 1
fi

name="$binary-$commit"
echo "$commit" > "$stage/REVISION"
tar -C "$stage" --transform "s,^,$name/," -c "$binary" REVISION public resources/views lang |
    zstd -q -19 -T0 -o "dist/$name.tar.zst" -f
(cd dist && sha256sum "$name.tar.zst" > "$name.tar.zst.sha256")
echo "== dist/$name.tar.zst ($(du -h "dist/$name.tar.zst" | cut -f1))"
