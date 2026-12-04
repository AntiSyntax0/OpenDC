# Fonts

The game's own pixel font (ASCII only) is drawn in `tools/spritegen/src/font.rs`.
Every other character, which the languages other than English need (accented
Latin, Cyrillic, kana, hangul and Chinese characters), comes from two open
pixel fonts under the SIL Open Font License 1.1 (the license text is in
`crates/opendc/assets/OFL.txt`):

- **Ark Pixel Font** (10 px, proportional) by TakWolf, for Latin and Cyrillic
  letters: <https://github.com/TakWolf/ark-pixel-font>
- **Fusion Pixel Font** (12 px, proportional) by TakWolf, for Chinese, Japanese and
  Korean characters. It combines Ark Pixel Font with Galmuri (by quiple), Cubic 11
  and others, all under the same license:
  <https://github.com/TakWolf/fusion-pixel-font>

Only the characters that the language files use are kept, in
`crates/opendc/assets/fallback_font.bin`. After a language file changes, download
both releases (the BDF files), unpack them and run
`tools/dev/make_fallback_font.py DIR` again; the script says how.

A mod can still draw its own glyphs: a `glyph_XXXX` sprite for a character wins
over both fonts.
