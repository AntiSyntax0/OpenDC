//! Drawing primitives. Positions are art pixels relative to the top corner of a
//! floor tile.

use opendc_render::iso::unproject;
use opendc_render::rack::Side;
use opendc_render::{Image, Rgba};

pub const fn rgb(hex: u32) -> Rgba {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

/// Brightens (above 100) or darkens a color, in percent.
pub fn shade(color: Rgba, percent: u32) -> Rgba {
    let scale = |c: u8| (u32::from(c) * percent / 100).min(255) as u8;
    [scale(color[0]), scale(color[1]), scale(color[2]), color[3]]
}

/// A repeatable pseudo-random number for texture speckles.
pub fn noise(x: i32, y: i32, seed: u32) -> u32 {
    let mut n = (x as u32)
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add((y as u32).wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d));
    n ^= n >> 15;
    n = n.wrapping_mul(0x2c1b_3c6d);
    n ^ (n >> 12)
}

/// Half the width of the drawing area.
const REACH_X: i32 = 128;
/// Rows available above and below the anchor.
const ABOVE: i32 = 128;
const BELOW: i32 = 96;

pub struct Canvas {
    image: Image,
}

/// A finished drawing, trimmed to its contents.
pub struct Drawing {
    pub image: Image,
    pub anchor: [i32; 2],
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            image: Image::new(2 * REACH_X as u32, (ABOVE + BELOW) as u32),
        }
    }

    pub fn put(&mut self, x: i32, y: i32, color: Rgba) {
        assert!(
            (-REACH_X..REACH_X).contains(&x) && (-ABOVE..BELOW).contains(&y),
            "drawing outside the canvas at {x},{y}"
        );
        self.image
            .put((x + REACH_X) as u32, (y + ABOVE) as u32, color);
    }

    /// Like `finish`, with a dark line drawn along the edge of the shape, to
    /// set it off from the floor.
    pub fn finish_outlined(mut self) -> Drawing {
        let (w, h) = (
            i64::from(self.image.width()),
            i64::from(self.image.height()),
        );
        let clear = |image: &Image, x: i64, y: i64| {
            x < 0 || y < 0 || x >= w || y >= h || image.get(x as u32, y as u32)[3] == 0
        };
        let mut edge = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let color = self.image.get(x as u32, y as u32);
                if color[3] != 0
                    && (clear(&self.image, x - 1, y)
                        || clear(&self.image, x + 1, y)
                        || clear(&self.image, x, y - 1)
                        || clear(&self.image, x, y + 1))
                {
                    edge.push((x as u32, y as u32, shade(color, 52)));
                }
            }
        }
        for (x, y, color) in edge {
            self.image.put(x, y, color);
        }
        self.finish()
    }

    pub fn finish(self) -> Drawing {
        let (x, y, width, height) = self.image.content_bounds().expect("drawing is not empty");
        Drawing {
            image: self.image.crop(x, y, width, height),
            anchor: [REACH_X - x as i32, ABOVE - y as i32],
        }
    }

    /// Visits every pixel whose center lies in a tile-coordinate rectangle on
    /// the floor.
    pub fn floor(
        &mut self,
        (u0, u1, v0, v1): Footprint,
        mut color: impl FnMut(i32, i32, f32, f32) -> Option<Rgba>,
    ) {
        for y in -ABOVE..BELOW {
            for x in -REACH_X..REACH_X {
                let (u, v) = pixel_uv(x, y);
                if (u0..u1).contains(&u)
                    && (v0..v1).contains(&v)
                    && let Some(c) = color(x, y, u, v)
                {
                    self.put(x, y, c);
                }
            }
        }
    }

    /// Draws a box standing on `footprint`, from `from` to `to` pixels above
    /// the floor. `paint` is asked for each visible pixel.
    pub fn extrude(
        &mut self,
        footprint: Footprint,
        from: i32,
        to: i32,
        mut paint: impl FnMut(Surface) -> Option<Rgba>,
    ) {
        let (u0, u1, v0, v1) = footprint;
        let on = |x: i32, y: i32| {
            let (u, v) = pixel_uv(x, y);
            (u0..u1).contains(&u) && (v0..v1).contains(&v)
        };
        let height = to - from;
        for y in -ABOVE..BELOW {
            for x in -REACH_X..REACH_X {
                let surface = if on(x, y + to) {
                    let (u, v) = pixel_uv(x, y + to);
                    Some(Surface::Top { u, v })
                } else {
                    // The nearest footprint row whose side covers this pixel.
                    (1..=height).find_map(|down| {
                        let row = y + to - down;
                        on(x, row).then(|| {
                            let (u, v) = pixel_uv(x, row);
                            let up = from + height - down;
                            if u1 - u < v1 - v {
                                Surface::Side {
                                    side: Side::Right,
                                    along: v,
                                    up,
                                    x,
                                }
                            } else {
                                Surface::Side {
                                    side: Side::Left,
                                    along: u,
                                    up,
                                    x,
                                }
                            }
                        })
                    })
                };
                if let Some(color) = surface.and_then(&mut paint) {
                    self.put(x, y, color);
                }
            }
        }
    }
}

/// `(u0, u1, v0, v1)` in tile coordinates.
pub type Footprint = (f32, f32, f32, f32);

#[derive(Clone, Copy)]
pub enum Surface {
    Top {
        u: f32,
        v: f32,
    },
    Side {
        side: Side,
        /// The tile coordinate that runs along this side.
        along: f32,
        /// Pixels above the floor.
        up: i32,
        x: i32,
    },
}

/// Tile coordinates of a pixel's center.
pub fn pixel_uv(x: i32, y: i32) -> (f32, f32) {
    unproject((x as f32 + 0.5, y as f32 + 0.5))
}
