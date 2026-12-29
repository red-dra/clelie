#!/bin/sh
set -eu
cd "$(dirname "$0")"
git fetch origin main
exec node distribution/studio/server.mjs
