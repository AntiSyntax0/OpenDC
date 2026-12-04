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
        let sum: i32 = text.chars().map(|c| self.glyph(c).width + 1).sum();
        (sum - 1).max(0)
    }

    /// `text`, cut short with dots if it is wider than `width`.
    pub fn fit(&self, text: &str, width: i32) -> String {
        if self.width(text) <= width {
            return text.to_owned();
        }
        let mut out: String = text.to_owned();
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
    /// can. Line breaks in the text are kept.
    pub fn wrap(&self, text: &str, width: i32) -> Vec<String> {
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
