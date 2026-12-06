#!/usr/bin/env python3
"""Checks the language files against English: the same keys, the same number
of `{}` in each text, no duplicate keys, `data.*` keys that name entries the
mods in mods/ add (see lang_data.py), and `[[term]]` links to glossary entries
that exist. Usage: check_lang.py [--partial] [CODE...]; with no codes, every
language file. Keys missing from a language show English, so a partial file
is allowed with --partial, which only checks the keys that are there. Keys of
data texts are never required: what a language lacks shows as the data has
it."""
import re
import sys
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from lang_data import LANG, data_keys  # noqa: E402

LINK = re.compile(r"\[\[([^\]|]*)(?:\|[^\]]*)?\]\]")


def load(code):
    return tomllib.loads((LANG / f"{code}.toml").read_text(encoding="utf-8"))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    partial = "--partial" in sys.argv
    codes = args or sorted(p.stem for p in LANG.glob("*.toml"))
    english = load("en")
    data = data_keys()
    terms = {k[len("glossary."):-len(".title")] for k in english
             if k.startswith("glossary.") and k.endswith(".title")}
    bad = 0

    def report(code, label, keys):
        nonlocal bad
        if keys:
            bad += 1
            print(f"{code}: {label}: {keys[:10]}{' ...' if len(keys) > 10 else ''} ({len(keys)})")

    for code in codes:
        try:
            table = load(code)
        except Exception as error:  # a duplicate key is a parse error
            print(f"{code}: cannot be read: {error}")
            bad += 1
            continue
        source = {**english, **data}
        report(code, "not in English or the data", sorted(set(table) - set(source)))
        report(code, "placeholders differ", [k for k in table if k in source
                                             and table[k].count("{}") != source[k].count("{}")])
        report(code, "empty", [k for k in table if k in source and source[k].strip()
                               and not table[k].strip()])
        report(code, "links to no glossary entry", [k for k, text in table.items()
                                                    if any(t.strip() not in terms
                                                           for t in LINK.findall(text))])
        missing = sorted(set(english) - set(table))
        if missing and not partial:
            bad += 1
            print(f"{code}: missing {len(missing)} keys, first: {missing[:5]}")
    sys.exit(1 if bad else 0)


main()
