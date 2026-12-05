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
    "license named; the license texts their authors ship are at the end. The game's",
    "own code is under `LICENSE`, its art and audio under `LICENSE-ASSETS` and",
    "its fonts under `LICENSE-FONTS`. Map outlines come from Natural Earth,",
    "which is in the public domain.",
    "",
    "This file is written by `tools/dev/notices.py`.",
    "",
]
# The same license text is shipped by many crates: each is written once, at
# the end, and the crates point to it.
texts = {}
for p in used:
    out.append(f"## {p['name']} {p['version']}")
    out.append("")
    out.append(f"License: {p.get('license') or 'see the texts named below'}")
    if p.get("repository"):
        out.append(f"Source: {p['repository']}")
    folder = os.path.dirname(p["manifest_path"])
    names = sorted(
        f
        for f in os.listdir(folder)
        if f.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))
        and os.path.isfile(os.path.join(folder, f))
    )
    refs = []
    for name in names:
        with open(os.path.join(folder, name), encoding="utf-8", errors="replace") as f:
            body = f.read().strip()
        number = texts.setdefault(body, len(texts) + 1)
        refs.append(f"[text {number}](#text-{number}) ({name})")
    if refs:
        out.append("Texts: " + ", ".join(refs))
    out.append("")

out.append("# License texts")
out.append("")
for body, number in texts.items():
    out.append(f'<a id="text-{number}"></a>')
    out.append(f"## Text {number}")
    out.append("")
    out.append("```text")
    out.append(body.replace("```", "\'\'\'"))
    out.append("```")
    out.append("")

sys.stdout.write("\n".join(out) + "\n")
