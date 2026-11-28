#!/usr/bin/env bash
# Builds the website into a folder of static files, dist/web by default: the
# page about the game, with the browser demo in demo/. It writes over what is
# there and removes nothing.
#
# It needs the wasm32-unknown-unknown target and the wasm-bindgen command of
# the version in Cargo.lock.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist/web}
commit=${GITHUB_SHA:-$(git rev-parse HEAD)}
build=${commit:0:7}

OPENDC_BUILD=$build cargo build --locked --profile web --target wasm32-unknown-unknown -p opendc

# Copies a text file, filling in which build it belongs to.
stamp() {
    sed -e "s/__BUILD__/$build/g" -e "s/__COMMIT__/$commit/g" "$1" >"$2"
}

mkdir -p "$out/demo" "$out/shots"
wasm-bindgen --target web --no-typescript --out-dir "$out/demo" --out-name opendc \
    --remove-name-section --remove-producers-section \
    target/wasm32-unknown-unknown/web/opendc.wasm
stamp web/site/index.html "$out/index.html"
cp web/site/site.css web/site/favicon.svg "$out/"
cp web/site/shots/*.png "$out/shots/"
stamp web/demo/index.html "$out/demo/index.html"
stamp web/demo/start.js "$out/demo/start.js"
cp LICENSE LICENSE-ASSETS "$out/"
