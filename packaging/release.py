#!/usr/bin/env python3
"""Writes the manifest that the game's updater reads from a release.

Usage: release.py <folder>

The folder holds, for each system, its package and `manifest-<system>.json`,
which is what the packaged game printed for `--update-manifest`. The systems
must agree about the build, or saves would not move between them.
"""

import hashlib
import json
import pathlib
import sys

# What the updater fetches, by the name it asks for. The installers go in the
# release beside these. An AppImage updates itself with a whole new one, and
# says the same about itself as the program in the Linux package.
PACKAGES = {
    "linux-x86_64": "OpenDC-linux-x86_64.tar.gz",
    "linux-x86_64-appimage": "OpenDC-linux-x86_64.AppImage",
    "macos-arm64": "OpenDC-macos-arm64.tar.gz",
    "windows-x86_64": "OpenDC-windows-x86_64.zip",
}
SHARED = ("format", "version", "build", "commit", "save_version", "content", "oldest_save")


def main() -> None:
    folder = pathlib.Path(sys.argv[1])
    manifest = None
    assets = {}
    for system, name in PACKAGES.items():
        machine = system.removesuffix("-appimage")
        said = json.loads((folder / f"manifest-{machine}.json").read_text("utf-8"))
        shared = {key: said[key] for key in SHARED}
        if manifest is None:
            manifest = shared
        elif shared != manifest:
            sys.exit(f"{system} disagrees about the build: {shared} != {manifest}")
        package = (folder / name).read_bytes()
        assets[system] = {
            "file": name,
            "sha256": hashlib.sha256(package).hexdigest(),
            "size": len(package),
        }
    if not manifest["build"] or not manifest["commit"]:
        sys.exit(f"the build has no number or commit: {manifest}")
    manifest["assets"] = assets
    text = json.dumps(manifest, indent=2) + "\n"
    (folder / "opendc-update.json").write_text(text, "utf-8")
    print(text, end="")


if __name__ == "__main__":
    main()
