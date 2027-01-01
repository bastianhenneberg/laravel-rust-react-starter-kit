#!/usr/bin/env bash
# Checks in seconds that CI's `npm ci` takes package-lock.json: in the Node image ci.yml pins, with its npm, reading the
# checkout and writing nothing. A lock an older npm wrote may pass `npm ci` on this machine and still fail there
# ("Missing: … from lock file"). Run it after every change to package.json or the lock.
set -euo pipefail

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
node=$(grep -m1 -oP 'node-version:\s*\K\S+' "$root/.github/workflows/ci.yml") || {
    echo "ci.yml no longer names a node-version" >&2
    exit 1
}
# --mount, not -v: a file that isn't there fails the run instead of coming back as a folder of root's.
docker run --rm --mount "type=bind,src=$root/package.json,dst=/work/package.json,readonly" \
    --mount "type=bind,src=$root/package-lock.json,dst=/work/package-lock.json,readonly" -w /work -e HOME=/tmp \
    "node:$node" sh -c 'echo "npm $(npm --version)" && npm ci --dry-run --ignore-scripts --no-audit --no-fund'
