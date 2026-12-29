#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
unset CLELIE_LIBRARY_ROOT
test "$(uname -sm)" = "Darwin arm64" || { echo "Build on an Apple silicon Mac" >&2; exit 1; }
export CARGO_TARGET_DIR="$PWD/target/distribution"
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/clelie --remap-path-prefix=${TMPDIR:-/tmp}=/tmp"
export CARGO_PROFILE_RELEASE_STRIP=symbols
cargo build --locked --release -p clelie-cli
python3 distribution/package-mac.py
