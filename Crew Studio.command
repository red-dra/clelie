#!/bin/sh
set -eu
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
cargo build --locked -p clelie-cli
exec ./target/debug/clelie world explore --open
