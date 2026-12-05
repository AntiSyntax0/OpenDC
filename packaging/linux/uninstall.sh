#!/bin/sh
# Removes the OpenDC that this script sits beside. Saves, settings and mods of
# your own are left.
set -eu

: "${HOME:?HOME is not set}"
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=$HOME/.local/bin
dir=$(cd -- "$(dirname -- "$0")" && pwd)

if [ ! -f "$dir/.opendc-installed" ]; then
    echo "$dir was not made by the OpenDC installer; nothing was removed." >&2
    exit 1
fi

# Only what points at this copy.
entry=$data/applications/opendc.desktop
if [ -f "$entry" ] && grep -qF "\"$dir/opendc\"" "$entry"; then
    rm -f -- "${data:?}/applications/opendc.desktop"
    rm -f -- "${data:?}/icons/hicolor/256x256/apps/opendc.png"
fi
if [ -L "$bin/opendc" ] && [ "$(readlink "$bin/opendc")" = "$dir/opendc" ]; then
    rm -f -- "${bin:?}/opendc"
fi

if [ -f "$dir/previous-version/previous.toml" ]; then
    rm -rf -- "${dir:?}/previous-version"
fi
if [ -f "$dir/.opendc-update/.made-by-opendc" ]; then
    rm -rf -- "${dir:?}/.opendc-update"
fi
rm -rf -- "${dir:?}/mods/base" "${dir:?}/mods/painted-walls" "${dir:?}/mods/town-fair"
rm -f -- "${dir:?}/opendc" "${dir:?}/README.md" "${dir:?}/LICENSE" "${dir:?}/LICENSE-ASSETS" "${dir:?}/LICENSE-FONTS" "${dir:?}/THIRD-PARTY-NOTICES.md"
rm -f -- "${dir:?}/.opendc-installed" "${dir:?}/uninstall.sh"
for folder in "$dir/mods" "$dir"; do
    rmdir -- "$folder" 2>/dev/null || true
done
echo "OpenDC was removed. Your saves and settings are in $data/opendc."
