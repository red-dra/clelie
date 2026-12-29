#!/bin/sh
set -eu
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
git fetch origin main
cargo build --locked -p clelie-cli
cc -Wall -Werror -framework JavaScriptCore distribution/studio/check.c -o target/debug/clelie-studio-check
exec node distribution/studio/server.mjs --local
