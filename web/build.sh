#!/usr/bin/env bash
# Builds the page about the game into a folder of static files, dist/web by
# default. It writes over what is there and removes nothing.
#
# The browser demo that goes in demo/ is not built here. It stays at an older
# release, whose own web/build.sh makes it: see DEMO_TAG in
# .github/workflows/ci.yml.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist/web}
commit=${GITHUB_SHA:-$(git rev-parse HEAD)}
build=${commit:0:7}

mkdir -p "$out/shots"
# Fills in which build the page belongs to.
sed -e "s/__BUILD__/$build/g" -e "s/__COMMIT__/$commit/g" web/site/index.html >"$out/index.html"
cp web/site/site.css web/site/favicon.svg "$out/"
cp web/site/shots/*.png "$out/shots/"
cp LICENSE LICENSE-ASSETS "$out/"
