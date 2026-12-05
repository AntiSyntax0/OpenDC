//! The pixels the toolkit draws with: a font, icons and a white pixel.

use std::collections::BTreeMap;

use opendc_render::SpriteId;

/// Icons are square.
pub const ICON_SIZE: i32 = 12;

#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub sprite: SpriteId,
    pub width: i32,
    /// Rows down from the top of the line to the first row of the picture.
    /// A letter with an accent above it, or a tall character, reaches above
    /// the line and has a negative one.
    pub dy: i32,
}

/// A proportional pixel font. Each glyph includes no spacing; one pixel is
/// added between letters.
pub struct Font {
    glyphs: BTreeMap<char, Glyph>,
    fallback: Glyph,
}

const ELLIPSIS: &str = "...";

/// Starts a link in text: the hidden ID of what it leads to follows.
pub const LINK_START: char = '\u{1}';
/// Ends the hidden ID of a link; the words shown follow.
pub const LINK_WORDS: char = '\u{3}';
/// Ends a link.
pub const LINK_END: char = '\u{2}';

/// A link in text, shown as `words` in the link color, that leads to `id`.
pub fn link(id: &str, words: &str) -> String {
    format!("{LINK_START}{id}{LINK_WORDS}{words}{LINK_END}")
}

/// One character of marked-up text, as it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    /// A character shown, and whether it is part of a link.
    Char(char, bool),
    /// A link begins, leading to this ID.
    Link(&'a str),
    /// The link ends.
    End,
}

/// The characters of marked-up text as they are shown. Markers that do not
/// make a whole link are dropped.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut in_link = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        match c {
            LINK_START => {
                if let Some(end) = after.find(LINK_WORDS) {
                    out.push(Piece::Link(&after[..end]));
                    in_link = true;
                    rest = &after[end + LINK_WORDS.len_utf8()..];
                    continue;
                }
            }
            LINK_END if in_link => {
                out.push(Piece::End);
                in_link = false;
            }
            LINK_END | LINK_WORDS => {}
            c => out.push(Piece::Char(c, in_link)),
        }
        rest = after;
    }
    out
}

/// Text without its links' markers: just the words shown.
pub fn plain(text: &str) -> String {
    pieces(text)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Char(c, _) => Some(c),
            _ => None,
        })
        .collect()
}

/// The ID of a link that is still open at the end of the text, if one is.
fn open_link(text: &str) -> Option<&str> {
    let mut open = None;
    for piece in pieces(text) {
        match piece {
            Piece::Link(id) => open = Some(id),
            Piece::End => open = None,
            Piece::Char(..) => {}
        }
    }
    open
}

impl Font {
    /// Height of a glyph, including room for descenders.
    pub const HEIGHT: i32 = 9;
    /// Distance between the tops of two lines of text.
    pub const LINE: i32 = 11;

    /// `fallback` is shown for characters the font does not have.
    pub fn new(glyphs: BTreeMap<char, Glyph>, fallback: Glyph) -> Self {
        Self { glyphs, fallback }
    }

    pub fn glyph(&self, c: char) -> Glyph {
        self.glyphs.get(&c).copied().unwrap_or(self.fallback)
    }

    pub fn width(&self, text: &str) -> i32 {
        let sum: i32 = if text.contains([LINK_START, LINK_END, LINK_WORDS]) {
            plain(text).chars().map(|c| self.glyph(c).width + 1).sum()
        } else {
            text.chars().map(|c| self.glyph(c).width + 1).sum()
        };
        (sum - 1).max(0)
    }

    /// `text`, cut short with dots if it is wider than `width`. Text cut
    /// short loses its links.
    pub fn fit(&self, text: &str, width: i32) -> String {
        if self.width(text) <= width {
            return text.to_owned();
        }
        let mut out: String = plain(text);
        while !out.is_empty() {
            out.pop();
            let candidate = format!("{}{ELLIPSIS}", out.trim_end());
            if self.width(&candidate) <= width {
                return candidate;
            }
        }
        String::new()
    }

    /// Breaks text into lines no wider than `width`, between words where it
    /// can. Line breaks in the text are kept. A link broken over two lines is
    /// a link on both.
    pub fn wrap(&self, text: &str, width: i32) -> Vec<String> {
        let mut lines = self.wrap_plain(text, width);
        let mut carried: Option<String> = None;
        for line in &mut lines {
            if let Some(id) = carried.take() {
                *line = format!("{LINK_START}{id}{LINK_WORDS}{line}");
            }
            if let Some(id) = open_link(line) {
                carried = Some(id.to_owned());
                line.push(LINK_END);
            }
        }
        lines
    }

    fn wrap_plain(&self, text: &str, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let joined = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if self.width(&joined) <= width {
                    line = joined;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                // A word wider than a whole line has to be split.
                for c in word.chars() {
                    line.push(c);
                    if self.width(&line) > width && line.chars().count() > 1 {
                        line.pop();
                        lines.push(std::mem::replace(&mut line, c.to_string()));
                    }
                }
            }
            lines.push(line);
        }
        lines
    }
}

pub struct Skin {
    /// A sprite whose first pixel is opaque white, for filling rectangles.
    pub white: SpriteId,
    pub font: Font,
}
