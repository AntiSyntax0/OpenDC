#!/usr/bin/env python3
"""Builds crates/opendc/assets/fallback_font.bin, the letters the game's own
pixel font does not draw: accented Latin, Cyrillic, kana, hangul and the
Chinese characters that the language files use.

The glyphs come from Ark Pixel Font (SIL Open Font License 1.1,
https://github.com/TakWolf/ark-pixel-font), the proportional BDF files: 10 px
for Latin and Cyrillic, and 12 px (Fusion Pixel Font, which includes hangul) for Chinese, Japanese and Korean characters,
since the 10 px one has only about a thousand Chinese characters. Download and
unpack the Ark Pixel 10 px zip into DIR/ark10 and the Fusion Pixel 12 px one into DIR/fu12, then run:

    tools/dev/make_fallback_font.py DIR

Which variant a character takes: those in cn.toml come from the simplified
Chinese one, then those in jp.toml from the Japanese one, those in ko.toml from
the Korean one, and everything else from the Latin one (falling back to the
others). Only characters the game's text can use are kept, to keep the file
small, so run this again after a language file changes.

File layout: for each character, sorted by code point: u32 code point, i8 rows
down from the top of the line to the glyph's first row (negative is above), u8
width (the advance, without the space between letters), u8 columns in the
bitmap, u8 rows in the bitmap, then rows * 2 bytes, each row as a big-endian
bitmap with the leftmost pixel in the top bit of the 16.
"""
import struct
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LANG = ROOT / "mods/base/lang"
OUT = ROOT / "crates/opendc/assets/fallback_font.bin"
VARIANTS = {"latin": "latin", "cn": "zh_hans", "jp": "ja", "ko": "ko"}


def is_cjk(code):
    return (
        0x1100 <= code <= 0x11FF
        or 0x2E80 <= code <= 0x9FFF
        or 0xAC00 <= code <= 0xD7AF
        or 0xFF00 <= code <= 0xFFEF
    )


def read_bdf(path):
    glyphs = {}
    current = None
    bitmap = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("STARTCHAR"):
            current = {"rows": []}
            bitmap = False
        elif current is None:
            continue
        elif line.startswith("ENCODING"):
            current["code"] = int(line.split()[1])
        elif line.startswith("DWIDTH"):
            current["advance"] = int(line.split()[1])
        elif line.startswith("BBX"):
            current["bbx"] = [int(v) for v in line.split()[1:5]]
        elif line.startswith("BITMAP"):
            bitmap = True
        elif line.startswith("ENDCHAR"):
            if current.get("code", -1) >= 0:
                glyphs[current["code"]] = current
            current = None
            bitmap = False
        elif bitmap:
            current["rows"].append(line.strip())
    return glyphs


def encode(code, glyph):
    bw, bh, xoff, yoff = glyph["bbx"]
    pad = max(xoff, 0)
    cols = bw + pad
    if cols > 16 or bh > 16 or bh == 0:
        return None
    top = 7 - yoff - bh
    advance = max(glyph["advance"] - 1, cols, 1)
    out = struct.pack(">IbBBB", code, top, advance, cols, bh)
    for row in glyph["rows"][:bh]:
        digits = len(row) * 4
        value = int(row, 16) << (16 - digits) if digits <= 16 else 0
        value >>= pad
        out += struct.pack(">H", value & 0xFFFF)
    return out


def used(code):
    path = LANG / f"{code}.toml"
    if not path.exists():
        return set()
    table = tomllib.loads(path.read_text(encoding="utf-8"))
    return {c for text in table.values() for c in text}


def main():
    folder = Path(sys.argv[1])
    fonts = {
        name: read_bdf(folder / "ark10" / f"ark-pixel-10px-proportional-{file}.bdf")
        for name, file in VARIANTS.items()
    }
    big = {
        name: read_bdf(folder / "fu12" / f"fusion-pixel-12px-proportional-{file}.bdf")
        for name, file in VARIANTS.items()
    }
    wanted = set()
    for lang in ("en", "fr", "it", "de", "es", "mx", "pt", "pl", "ru", "cn", "jp", "ko"):
        wanted |= used(lang)
    # Whole alphabets, so that a mod or a name typed by the player shows.
    for lo, hi in ((0xA1, 0x17F), (0x400, 0x45F), (0x3041, 0x3096), (0x30A1, 0x30FA)):  # noqa
        wanted |= {chr(c) for c in range(lo, hi + 1)}
    wanted = {c for c in wanted if ord(c) > 0x7E}
    order = {
        "cn": ["cn", "jp", "ko", "latin"],
        "jp": ["jp", "cn", "ko", "latin"],
        "ko": ["ko", "cn", "jp", "latin"],
    }
    home = {}
    for lang in ("cn", "jp", "ko"):
        for c in used(lang):
            home.setdefault(c, lang)
    chosen = []
    missing = []
    for c in sorted(wanted):
        code = ord(c)
        pref = order.get(home.get(c), ["latin", "cn", "jp", "ko"])
        for name in pref:
            glyph = (big if is_cjk(code) else fonts)[name].get(code)
            if glyph:
                data = encode(code, glyph)
                if data:
                    chosen.append(data)
                    break
        else:
            missing.append(c)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(b"".join(chosen))
    print(f"{len(chosen)} characters, {OUT.stat().st_size} bytes")
    if missing:
        print("no glyph for:", "".join(missing)[:200], f"({len(missing)})")


main()
