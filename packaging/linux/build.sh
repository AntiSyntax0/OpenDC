#!/bin/sh
# Makes the Linux installers from the folder that the portable package holds.
#
# Usage: build.sh <OpenDC folder> <new folder for the results> <build number>
#
# APPIMAGETOOL and APPIMAGE_RUNTIME name the tool and the runtime for the
# AppImage; see .github/workflows/ci.yml for the versions used. Working files
# are left in the results folder, under `work`.
set -eu
umask 022

[ $# -eq 3 ] || { echo "usage: $0 <OpenDC folder> <results> <build>" >&2; exit 2; }
game=$(cd -- "$1" && pwd)
mkdir -- "$2"
out=$(cd -- "$2" && pwd)
build=$3
here=$(cd -- "$(dirname -- "$0")" && pwd)
art=$here/../art
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/../../Cargo.toml" | head -n 1).$build
: "${APPIMAGETOOL:?set APPIMAGETOOL}" "${APPIMAGE_RUNTIME:?set APPIMAGE_RUNTIME}"
work=$out/work
mkdir "$work"

# The per-user installer: a script with the game after it.
run=$work/run
mkdir "$run"
cp -R "$game" "$run/OpenDC"
cp "$here/uninstall.sh" "$here/opendc.desktop" "$run/"
cp "$art/icon-256.png" "$run/opendc.png"
installer=$out/OpenDC-linux-x86_64.run
cp "$here/install.sh" "$installer"
tar -C "$run" --owner=0 --group=0 -cz OpenDC uninstall.sh opendc.desktop opendc.png >>"$installer"
chmod +x "$installer"

# The AppImage: the same game in one file.
app=$work/OpenDC.AppDir
mkdir -p "$app/usr/bin" "$app/usr/share/applications" \
    "$app/usr/share/icons/hicolor/256x256/apps" "$app/usr/share/doc/opendc"
cp "$game/opendc" "$app/usr/bin/"
cp -R "$game/mods" "$app/usr/bin/"
cp "$game/README.md" "$game/LICENSE" "$game/LICENSE-ASSETS" "$game/LICENSE-FONTS" "$game/THIRD-PARTY-NOTICES.md" "$app/usr/share/doc/opendc/"
cp "$here/opendc.desktop" "$app/"
cp "$here/opendc.desktop" "$app/usr/share/applications/"
cp "$art/icon-256.png" "$app/opendc.png"
cp "$art/icon-256.png" "$app/usr/share/icons/hicolor/256x256/apps/opendc.png"
ln -s opendc.png "$app/.DirIcon"
ln -s usr/bin/opendc "$app/AppRun"
ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run --no-appstream \
    --runtime-file "$APPIMAGE_RUNTIME" "$app" "$out/OpenDC-linux-x86_64.AppImage"

# The system packages. The file `system-package` tells the game to leave
# updating to the package manager.
stage=$work/stage
mkdir -p "$stage/usr/bin" "$stage/usr/lib/opendc" "$stage/usr/share/applications" \
    "$stage/usr/share/doc/opendc"
cp "$game/opendc" "$stage/usr/lib/opendc/"
cp -R "$game/mods" "$stage/usr/lib/opendc/"
echo "Installed by a package manager, which also updates it." >"$stage/usr/lib/opendc/system-package"
ln -s ../lib/opendc/opendc "$stage/usr/bin/opendc"
cp "$here/opendc.desktop" "$stage/usr/share/applications/"
for size in 64 256 512; do
    icons=$stage/usr/share/icons/hicolor/${size}x${size}/apps
    mkdir -p "$icons"
    cp "$art/icon-$size.png" "$icons/opendc.png"
done
cp "$game/README.md" "$game/LICENSE-ASSETS" "$game/LICENSE-FONTS" "$game/THIRD-PARTY-NOTICES.md" "$stage/usr/share/doc/opendc/"
cp "$game/LICENSE" "$stage/usr/share/doc/opendc/copyright"
chmod -R u=rwX,go=rX "$stage"

rpmbuild -bb --target x86_64 \
    --define "_topdir $work/rpm" \
    --define "game_version $version" \
    --define "stage $stage" \
    "$here/opendc.spec"
cp "$work"/rpm/RPMS/x86_64/opendc-*.rpm "$out/OpenDC-linux-x86_64.rpm"

mkdir "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<CONTROL
Package: opendc
Version: $version
Architecture: amd64
Maintainer: OpenDC contributors <noreply@github.com>
Section: games
Priority: optional
Homepage: https://github.com/AntiSyntax0/OpenDC
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libstdc++6, libvulkan1, libegl1, libwayland-client0, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libasound2t64 | libasound2
Recommends: mesa-vulkan-drivers
Description: Open source data center building game
 Design servers part by part, build a campus, rack and cable your hardware,
 sell hosting and take on client contracts.
CONTROL
dpkg-deb --root-owner-group --build "$stage" "$out/OpenDC-linux-x86_64.deb"
