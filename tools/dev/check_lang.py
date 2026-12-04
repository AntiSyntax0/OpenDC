#!/usr/bin/env python3
"""Checks a language file against English: the same keys, the same number of
`{}` in each text, and no duplicate keys. Usage: check_lang.py CODE [CODE...]
Keys missing from a language show English, so a partial file is allowed with
--partial, which only checks the keys that are there."""
import sys
import tomllib
from pathlib import Path

LANG = Path(__file__).resolve().parents[2] / "mods/base/lang"


def load(code):
    return tomllib.loads((LANG / f"{code}.toml").read_text(encoding="utf-8"))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    partial = "--partial" in sys.argv
    english = load("en")
    bad = 0
    for code in args:
        try:
            table = load(code)
        except Exception as error:  # a duplicate key is a parse error
            print(f"{code}: cannot be read: {error}")
            bad += 1
            continue
        extra = sorted(set(table) - set(english))
        missing = sorted(set(english) - set(table))
        holes = [k for k in table if k in english and table[k].count("{}") != english[k].count("{}")]
        empty = [k for k in table if k in english and not table[k].strip()]
        for label, keys in (("not in English", extra), ("placeholders differ", holes), ("empty", empty)):
            if keys:
                bad += 1
                print(f"{code}: {label}: {keys[:10]}{' ...' if len(keys) > 10 else ''} ({len(keys)})")
        if missing and not partial:
            bad += 1
            print(f"{code}: missing {len(missing)} keys, first: {missing[:5]}")
        print(f"{code}: {len(table)} of {len(english)} keys")
    sys.exit(1 if bad else 0)


main()
