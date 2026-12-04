//! The list of things to draw.

use crate::{Rgba, SpriteId};

pub const WHITE: Rgba = [255; 4];

/// The smallest a pixel of art can be drawn, in screen pixels.
const MIN_ZOOM: f32 = 0.25;

/// Multiplies two colors channel by channel.
pub fn modulate(a: Rgba, b: Rgba) -> Rgba {
    std::array::from_fn(|i| ((u16::from(a[i]) * u16::from(b[i]) + 127) / 255) as u8)
}

/// One sprite to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub sprite: SpriteId,
    /// Top-left corner in art pixels.
    pub x: i32,
    pub y: i32,
    /// For fills: the size to stretch the sprite's first pixel to.
    pub stretch: Option<(i32, i32)>,
    pub tint: Rgba,
    /// Screen pixels per art pixel.
    pub zoom: f32,
}

/// Sprites to draw, back to front. Different parts of a frame, such as the
/// world and the interface, can use different zoom levels.
pub struct Frame {
    pub clear: Rgba,
    /// Screen pixels per art pixel. Applies to what is drawn from now on.
    pub zoom: f32,
    quads: Vec<Quad>,
    backdrop: bool,
    blur_at: Option<usize>,
}

impl Frame {
    pub fn new(clear: Rgba, zoom: u32) -> Self {
        Self {
            clear,
            zoom: zoom as f32,
            quads: Vec::new(),
            backdrop: false,
            blur_at: None,
        }
    }

    /// Asks for the backdrop picture, if the renderer has one, to be drawn
    /// first, filling the screen.
    pub fn set_backdrop(&mut self, on: bool) {
        self.backdrop = on;
    }

    pub fn backdrop(&self) -> bool {
        self.backdrop
    }

    /// Blurs and darkens everything drawn so far, as a pane of frosted glass
    /// that what is drawn after it lies on.
    pub fn blur_here(&mut self) {
        self.blur_at = Some(self.quads.len());
    }

    /// How many of the quads lie under the blur, if there is one.
    pub fn blur_at(&self) -> Option<usize> {
        self.blur_at
    }

    /// Draws a sprite with its top-left corner at `(x, y)`. Each of its pixels
    /// is multiplied by `tint`.
    pub fn draw(&mut self, sprite: SpriteId, x: i32, y: i32, tint: Rgba) {
        self.push(sprite, x, y, None, tint);
    }

    /// Fills a rectangle with `color`. `white` is a sprite whose first pixel is
    /// opaque white.
    pub fn fill(&mut self, white: SpriteId, x: i32, y: i32, size: (i32, i32), color: Rgba) {
        if size.0 > 0 && size.1 > 0 {
            self.push(white, x, y, Some(size), color);
        }
    }

    fn push(&mut self, sprite: SpriteId, x: i32, y: i32, stretch: Option<(i32, i32)>, tint: Rgba) {
        self.quads.push(Quad {
            sprite,
            x,
            y,
            stretch,
            tint,
            zoom: self.zoom.max(MIN_ZOOM),
        });
    }

    pub fn quads(&self) -> &[Quad] {
        &self.quads
    }
}
