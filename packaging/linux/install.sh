#!/bin/sh
# Installs OpenDC for one user. No administrator is needed, and the game can
# update itself afterwards. The game follows this script in the same file.
set -eu

: "${HOME:?HOME is not set}"
data=${XDG_DATA_HOME:-$HOME/.local/share}
dir=$HOME/.local/opt/opendc
bin=$HOME/.local/bin

usage() {
    cat <<USAGE
Installs OpenDC for you alone.

Usage: sh $0 [--dir FOLDER]

  --dir FOLDER   where to put the game (default: $dir)
  --help         show this

It adds a menu entry and an 'opendc' command in $bin.
To remove it again, run uninstall.sh in the game's folder.
USAGE
}

while [ $# -gt 0 ]; do
    case $1 in
        --dir)
            [ $# -ge 2 ] || { echo "--dir needs a folder" >&2; exit 2; }
            dir=$2
            shift 2
            ;;
        --help | -h)
            usage
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done
[ -n "$dir" ] || { echo "--dir needs a folder" >&2; exit 2; }
case $dir in
    /*) ;;
    *) dir=$(pwd)/$dir ;;
esac
case $dir in
    *'"'* | *'\'* | *'$'* | *'`'* | *'%'* | *'|'* | *'&'*)
        echo "The folder's name cannot hold quotes, backslashes, \$, \`, %, | or &." >&2
        exit 2
        ;;
esac

marker=.opendc-installed
if [ -d "$dir" ] && [ -n "$(ls -A "$dir")" ] && [ ! -f "$dir/$marker" ]; then
    echo "$dir holds something else. Choose an empty or new folder with --dir." >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf -- "${work:?}"' EXIT
start=$(awk '/^__PAYLOAD__$/ { print NR + 1; exit }' "$0")
tail -n "+$start" "$0" | tar -xzf - -C "$work"

echo "Installing OpenDC in $dir"
mkdir -p "$dir/mods"
touch "$dir/$marker"
# What an earlier version brought goes. Your own mods and saves stay.
rm -rf -- "${dir:?}/mods/base" "${dir:?}/mods/painted-walls" "${dir:?}/mods/town-fair"
if [ -f "$dir/previous-version/previous.toml" ]; then
    rm -rf -- "${dir:?}/previous-version"
fi
if [ -f "$dir/.opendc-update/.made-by-opendc" ]; then
    rm -rf -- "${dir:?}/.opendc-update"
fi
# Removed first: a running program cannot be written over.
rm -f -- "${dir:?}/opendc"
cp -R "$work/OpenDC/." "$dir/"
cp "$work/uninstall.sh" "$dir/uninstall.sh"
chmod +x "$dir/opendc" "$dir/uninstall.sh"

mkdir -p "$data/applications" "$data/icons/hicolor/256x256/apps" "$bin"
sed "s|^Exec=.*|Exec=\"$dir/opendc\"|" "$work/opendc.desktop" >"$data/applications/opendc.desktop"
cp "$work/opendc.png" "$data/icons/hicolor/256x256/apps/opendc.png"
if [ ! -e "$bin/opendc" ] || [ -L "$bin/opendc" ]; then
    ln -sfn "$dir/opendc" "$bin/opendc"
else
    echo "Left $bin/opendc alone, as it is not a link of ours."
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data/applications" >/dev/null 2>&1 || true
fi

echo "Done. Open OpenDC from your applications menu, or run $bin/opendc."
echo "To remove it, run $dir/uninstall.sh"
exit 0
__PAYLOAD__
