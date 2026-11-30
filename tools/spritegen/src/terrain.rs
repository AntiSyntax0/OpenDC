//! Ground tiles and the selection marker.

use opendc_render::Rgba;

use crate::paint::{Canvas, Drawing, noise, rgb};

const TILE: (f32, f32, f32, f32) = (0.0, 1.0, 0.0, 1.0);

fn tile(color: impl Fn(i32, i32, f32, f32) -> Rgba) -> Drawing {
    let mut canvas = Canvas::new();
    canvas.floor(TILE, |x, y, u, v| Some(color(x, y, u, v)));
    canvas.finish()
}

fn speckled(seed: u32, base: Rgba, spots: [(u32, Rgba); 2]) -> impl Fn(i32, i32) -> Rgba {
    move |x, y| {
        let roll = noise(x, y, seed) % 100;
        if roll < spots[0].0 {
            spots[0].1
        } else if roll < spots[0].0 + spots[1].0 {
            spots[1].1
        } else {
            base
        }
    }
}

pub fn grass(variant: u32) -> Drawing {
    let color = speckled(
        variant,
        rgb(0x4c8c34),
        [(14, rgb(0x5c9c3c)), (10, rgb(0x40782c))],
    );
    tile(|x, y, _, _| color(x, y))
}

pub fn concrete() -> Drawing {
    let color = speckled(11, rgb(0xa4a49c), [(8, rgb(0xb0b0a8)), (6, rgb(0x94948c))]);
    tile(|x, y, u, v| {
        if u < 1.0 / 32.0 || v < 1.0 / 32.0 {
            rgb(0x848480)
        } else {
            color(x, y)
        }
    })
}

pub fn asphalt() -> Drawing {
    let color = speckled(23, rgb(0x54585c), [(10, rgb(0x606468)), (8, rgb(0x484c50))]);
    tile(|x, y, _, _| color(x, y))
}

/// The paving of a pull-over lane, in blocks to set it apart from the road.
pub fn pull_over() -> Drawing {
    let color = speckled(29, rgb(0x6c6c68), [(9, rgb(0x78786f)), (7, rgb(0x60605c))]);
    tile(|x, y, u, v| {
        if (u * 4.0).fract() < 1.0 / 8.0 || (v * 4.0).fract() < 1.0 / 8.0 {
            rgb(0x585854)
        } else {
            color(x, y)
        }
    })
}

/// Raised floor panels indoors.
pub fn floor() -> Drawing {
    let color = speckled(31, rgb(0xc8ccd0), [(3, rgb(0xd4d8dc)), (3, rgb(0xbcc0c4))]);
    tile(|x, y, u, v| {
        if u < 1.0 / 32.0 || v < 1.0 / 32.0 {
            rgb(0x8c9298)
        } else if u > 1.0 - 1.0 / 20.0 || v > 1.0 - 1.0 / 20.0 {
            rgb(0xb0b4b8)
        } else {
            color(x, y)
        }
    })
}

/// A raised floor panel full of holes.
pub fn perforated() -> Drawing {
    tile(|_, _, u, v| {
        let edge = !(0.1..0.9).contains(&u) || !(0.1..0.9).contains(&v);
        let hole = ((u * 12.0) as i32 % 2 == 0) && ((v * 12.0) as i32 % 2 == 0);
        if u < 1.0 / 32.0 || v < 1.0 / 32.0 {
            rgb(0x8c9298)
        } else if edge {
            rgb(0xc0c4c8)
        } else if hole {
            rgb(0x404850)
        } else {
            rgb(0xa8b0b8)
        }
    })
}

/// A tile filled with one tone, to be colored: the heat map and the like.
pub fn fill() -> Drawing {
    let mut canvas = Canvas::new();
    canvas.floor(TILE, |_, _, u, v| {
        let line = u < 1.0 / 24.0 || v < 1.0 / 24.0;
        Some(rgb(if line { 0xd0d0d0 } else { 0xfcfcfc }))
    });
    canvas.finish()
}

pub fn highlight() -> Drawing {
    let mut canvas = Canvas::new();
    let inner = 0.07..0.93;
    canvas.floor(TILE, |_, _, u, v| {
        (!inner.contains(&u) || !inner.contains(&v)).then_some(rgb(0xfcfc64))
    });
    canvas.finish()
}

/// An arrow lying on the tile in front of a rack that is being placed,
/// pointing the way its front looks: toward +x on screen, then +y, -x and -y.
pub fn front_arrow(direction: usize) -> Drawing {
    // Whether a point is on the arrow. `along` runs away from the rack.
    let on = |along: f32, across: f32, grow: f32| {
        let shaft = (0.1 - grow..0.5).contains(&along) && across <= 0.07 + grow;
        let head = (0.5 - grow..0.9 + grow).contains(&along)
            && across <= (0.9 - along) * 0.65 + grow * 1.5;
        shaft || head
    };
    let mut canvas = Canvas::new();
    canvas.floor(TILE, |_, _, u, v| {
        let (along, across) = match direction {
            0 => (u, v),
            1 => (v, u),
            2 => (1.0 - u, v),
            _ => (1.0 - v, u),
        };
        let across = (across - 0.5).abs();
        if on(along, across, 0.0) {
            Some(rgb(0xfcfcf4))
        } else {
            on(along, across, 0.04).then_some(rgb(0x1c1812))
        }
    });
    canvas.finish()
}
