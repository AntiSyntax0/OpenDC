#!/usr/bin/env bash
# Builds the browser demo into a folder of static files, dist/web by default.
#
# It needs the wasm32-unknown-unknown target and the wasm-bindgen command of
# the version in Cargo.lock.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist/web}
commit=${GITHUB_SHA:-$(git rev-parse HEAD)}
build=${commit:0:7}

OPENDC_BUILD=$build cargo build --locked --profile web --target wasm32-unknown-unknown -p opendc

rm -rf "$out"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name opendc \
    --remove-name-section --remove-producers-section \
    target/wasm32-unknown-unknown/web/opendc.wasm
for page in index.html start.js; do
    sed -e "s/__BUILD__/$build/g" -e "s/__COMMIT__/$commit/g" "web/$page" >"$out/$page"
done
cp LICENSE LICENSE-ASSETS "$out/"
