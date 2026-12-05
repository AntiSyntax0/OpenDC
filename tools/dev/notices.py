#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.md: every library the game is built from, with
its license and the license texts its authors ship.

    cargo metadata --format-version 1 --locked | python3 tools/dev/notices.py

Run it again when Cargo.lock changes. Only crates the game's own packages
depend on, for any target, are listed; the workspace's own crates are not.
"""
import json
import os
import sys

meta = json.load(sys.stdin)
packages = {p["id"]: p for p in meta["packages"]}
members = set(meta["workspace_members"])
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Everything reachable from the game crate through normal and build edges.
game = next(i for i in members if packages[i]["name"] == "opendc")
seen, todo = set(), [game]
while todo:
    current = todo.pop()
    if current in seen:
        continue
    seen.add(current)
    for dep in nodes[current]["deps"]:
        kinds = {k["kind"] for k in dep["dep_kinds"]}
        if kinds - {"dev"}:
            todo.append(dep["pkg"])

used = sorted(
    (packages[i] for i in seen if i not in members),
    key=lambda p: (p["name"].lower(), p["version"]),
)

out = [
    "# Third-party notices",
    "",
    "OpenDC is built with the Rust libraries below. Each is used under the",
    "license named; the texts their authors ship follow each entry. The game's",
    "own code is under `LICENSE`, its art and audio under `LICENSE-ASSETS` and",
    "its fonts under `LICENSE-FONTS`. Map outlines come from Natural Earth,",
    "which is in the public domain.",
    "",
    "This file is written by `tools/dev/notices.py`.",
    "",
]
for p in used:
    out.append(f"## {p['name']} {p['version']}")
    out.append("")
    out.append(f"License: {p.get('license') or 'see below'}")
    if p.get("repository"):
        out.append(f"Source: {p['repository']}")
    out.append("")
    folder = os.path.dirname(p["manifest_path"])
    texts = sorted(
        f
        for f in os.listdir(folder)
        if f.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))
        and os.path.isfile(os.path.join(folder, f))
    )
    for name in texts:
        with open(os.path.join(folder, name), encoding="utf-8", errors="replace") as f:
            body = f.read().strip()
        out.append(f"<details><summary>{name}</summary>")
        out.append("")
        out.append("```text")
        out.append(body.replace("```", "'''"))
        out.append("```")
        out.append("")
        out.append("</details>")
        out.append("")

sys.stdout.write("\n".join(out) + "\n")
