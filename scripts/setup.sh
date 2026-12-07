#!/usr/bin/env bash
# Sets up a fresh clone for development: .env, frontend dependencies, the app's key, the database, the assets and the
# first super admin, who gets a link to choose their password. Running it again changes nothing that is in place.
#
#   scripts/setup.sh                       # asks for the first super admin's address and name
#   scripts/setup.sh --no-interaction      # asks nothing; SETUP_ADMIN_EMAIL names the first super admin (without
#                                          # it there is none yet), SETUP_ADMIN_NAME their name, by default the
#                                          # part of the address before the @
#
# Needs Rust (rustup), a C toolchain (cc), Node.js 22.18+, 24.11+ or 26+ with npm, and the database DATABASE_URL in
# .env points at (PostgreSQL on 127.0.0.1 by default). It only calls the app's own commands, through cargo, so it
# works before any CLI is installed.
set -euo pipefail

interactive=1
case ${1:-} in
'') ;;
-n | --no-interaction) interactive= ;;
*)
    echo "usage: scripts/setup.sh [--no-interaction]" >&2
    exit 2
    ;;
esac

cd "$(dirname "$0")/.."

for tool in cargo node npm; do
    command -v "$tool" >/dev/null || {
        echo "$tool is missing: see \"Requirements\" in README.md" >&2
        exit 1
    }
done
# Rust links through the system's C toolchain; without one the build stops minutes in, at the first link.
command -v cc >/dev/null || {
    echo "cc, the C toolchain Rust links with, is missing: build-essential on Debian and Ubuntu, the Xcode Command" >&2
    echo "Line Tools on macOS (xcode-select --install). See \"Requirements\" in README.md." >&2
    exit 1
}

app() { cargo run --quiet -- "$@"; }

echo "== .env"
if [[ -f .env ]]; then
    echo "   kept the one that is there"
else
    cp .env.example .env
    echo "   copied from .env.example"
fi

echo "== frontend dependencies"
npm ci --no-audit --no-fund

echo "== compiling the app (the first time takes a few minutes)"
cargo build --quiet

echo "== application key"
if grep -qE '^APP_KEY=.+' .env; then
    echo "   kept the one in .env"
else
    app key:generate
fi

echo "== database"
# --force creates the database when it is missing and asks nothing: running this script is the consent.
app migrate --force

echo "== assets"
npm run build

echo "== first super admin"
# users:create says why, before asking anything, when the installation has its super admin already; this script goes
# on then. A run that stopped before the account makes it the next time.
link=
if [[ -n ${SETUP_ADMIN_EMAIL:-} ]]; then
    app users:create --no-interaction "$SETUP_ADMIN_EMAIL" --name "${SETUP_ADMIN_NAME:-${SETUP_ADMIN_EMAIL%%@*}}" && link=1
elif [[ -n $interactive ]]; then
    app users:create && link=1
else
    echo "   SETUP_ADMIN_EMAIL was not given; while there is none, add one with \`cargo run -- users:create\`"
fi

if [[ -n $link ]]; then
    echo "== done. Start the app with \`npm run dev\` (or \`laravel dev\`) and open the link above."
else
    echo "== done. Start the app with \`npm run dev\` (or \`laravel dev\`)."
fi
