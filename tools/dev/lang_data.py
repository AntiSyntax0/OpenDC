#!/usr/bin/env python3
"""The text in the mods' data that the game shows, and the language keys that
translate it: `data.<mod>.<kind>.<name>.name` and `.description`.

    lang_data.py list CODE    what CODE lacks: data texts, then English keys
    lang_data.py merge CODE FILE [HEADER]

`list` prints numbered lines, `N<TAB>KEY<TAB>English`: what CODE lacks, and
texts whose `{}` no longer match English. `merge` reads lines of `N<TAB>text`
(or `KEY<TAB>text`) and adds them to mods/base/lang/CODE.toml, under a comment
HEADER, numbered as `list` printed them before the merge; a stale text is
replaced. Write a new line inside a text as \\n.
Nothing is sent anywhere: the translating is done by whoever writes FILE."""
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MODS = ROOT / "mods"
LANG = MODS / "base/lang"
OPERATIONS = ("replace", "patch", "remove")


def data_texts():
    """Every entry with a name that a mod in mods/ adds, as (key prefix,
    name, description), in the order of their files."""
    out = []
    for mod in sorted(p for p in MODS.iterdir() if (p / "mod.toml").is_file()):
        mod_id = tomllib.loads((mod / "mod.toml").read_text(encoding="utf-8"))["id"]
        for file in sorted((mod / "data").rglob("*.toml")) if (mod / "data").is_dir() else []:
            table = tomllib.loads(file.read_text(encoding="utf-8"))
            for kind, items in table.items():
                if kind in OPERATIONS or not isinstance(items, list):
                    continue
                for item in items:
                    if isinstance(item, dict) and "id" in item and "name" in item:
                        out.append((f"data.{mod_id}.{kind}.{item['id']}", item["name"],
                                    item.get("description", "")))
    return out


def data_keys():
    """Every data key that can be given, with its English text."""
    keys = {}
    for prefix, name, description in data_texts():
        keys[f"{prefix}.name"] = name
        keys[f"{prefix}.description"] = description
    return keys


def load(code):
    return tomllib.loads((LANG / f"{code}.toml").read_text(encoding="utf-8"))


def wanted(code):
    """The keys CODE lacks, in order: data texts, then English keys, with
    those whose `{}` no longer match English (the English changed)."""
    table = load(code)
    english = load("en")
    out = [(k, v) for k, v in data_keys().items() if v.strip() and k not in table]
    out += [(k, v) for k, v in english.items() if not k.startswith("data.")
            and (k not in table or table[k].count("{}") != v.count("{}"))]
    return out


def main():
    command, code = sys.argv[1], sys.argv[2]
    lines = wanted(code)
    if command == "list":
        for number, (key, text) in enumerate(lines):
            print(f"{number}\t{key}\t{text}".replace("\n", "\\n"))
        return
    if command != "merge":
        sys.exit(__doc__)
    header = sys.argv[4] if len(sys.argv) > 4 else "Machine translated"
    known = dict(lines)
    added = []
    for row in Path(sys.argv[3]).read_text(encoding="utf-8").splitlines():
        if not row.strip() or row.startswith("#"):
            continue
        ref, _, text = row.partition("\t")
        key = lines[int(ref)][0] if ref.isdigit() else ref
        if key not in known:
            sys.exit(f"{code}: {ref} is not wanted (already there, or unknown)")
        if text.count("{}") != known[key].count("{}"):
            sys.exit(f"{code}: {key}: the number of {{}} differs from English")
        added.append((key, text.strip().replace("\\n", "\n")))
    path = LANG / f"{code}.toml"
    # A stale text is taken out where it is, so that no key is there twice.
    replaced = {json.dumps(k, ensure_ascii=False) for k, _ in added}
    kept = [line for line in path.read_text(encoding="utf-8").splitlines(keepends=True)
            if line.split(" = ", 1)[0] not in replaced]
    path.write_text("".join(kept), encoding="utf-8")
    body = "".join(f"{json.dumps(k, ensure_ascii=False)} = {json.dumps(t, ensure_ascii=False)}\n"
                   for k, t in added)
    with path.open("a", encoding="utf-8") as out:
        out.write(f"\n# {header}\n{body}")
    load(code)  # still readable, with no key twice
    print(f"{code}: added {len(added)}")


if __name__ == "__main__":
    main()
