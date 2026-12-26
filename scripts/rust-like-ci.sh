#!/usr/bin/env bash
# Runs the steps of CI's Rust job with the Rust it uses, .github/rust-version: the job rust of scripts/like-ci.sh, in
# Docker, with that Rust installed by rustup, against a Postgres of its own. The local toolchain may be another one,
# and a newer clippy finds what an older one doesn't. `scripts/rust-like-ci.sh 1.102.0` tries another version, as
# before raising .github/rust-version.
set -euo pipefail

exec "$(dirname "$0")/like-ci.sh" ${1:+--rust "$1"} rust
