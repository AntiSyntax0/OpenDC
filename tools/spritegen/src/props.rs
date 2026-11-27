//! Outdoor decoration.

use opendc_render::Rgba;

use crate::paint::{Canvas, Drawing, Surface, noise, rgb, shade};

/// A soft shadow under something standing in the middle of a tile.
fn shadow(canvas: &mut Canvas, radius: i32) {
    for y in -radius / 2..=radius / 2 {
        for x in -radius..=radius {
            if x * x + 4 * y * y <= radius * radius {
                canvas.put(x, 16 + y, [0, 0, 0, 70]);
            }
        }
    }
}

fn trunk(canvas: &mut Canvas, height: i32) {
    canvas.extrude((0.46, 0.54, 0.46, 0.54), 0, height, |surface| {
        Some(match surface {
            Surface::Top { .. } => rgb(0x7c5430),
            Surface::Side { .. } => rgb(0x5c3c20),
        })
    });
}

/// A pixel of foliage, lit from the upper left.
fn leaf(x: i32, y: i32, dx: i32, dy: i32, radius: i32, colors: [Rgba; 3]) -> Rgba {
    let lit = -dx - dy + (noise(x, y, 5) % 5) as i32 - 2;
    if lit > radius / 2 {
        colors[2]
    } else if lit < -radius / 2 {
        colors[0]
    } else {
        colors[1]
    }
}

pub fn broadleaf() -> Drawing {
    let mut canvas = Canvas::new();
    shadow(&mut canvas, 13);
    trunk(&mut canvas, 12);
    let colors = [rgb(0x24501c), rgb(0x346c24), rgb(0x4c9030)];
    for (cx, cy, r) in [(-6, -2, 8), (6, -1, 8), (0, -9, 10), (0, 1, 8)] {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r + (noise(dx, dy, r as u32) % 7) as i32 {
                    let (x, y) = (cx + dx, cy + dy);
                    canvas.put(x, y, leaf(x, y, dx, dy, r, colors));
                }
            }
        }
    }
    canvas.finish()
}

pub fn conifer() -> Drawing {
    let mut canvas = Canvas::new();
    shadow(&mut canvas, 10);
    trunk(&mut canvas, 8);
    let colors = [rgb(0x143c20), rgb(0x1c5430), rgb(0x2c7040)];
    // Three overlapping tiers, lowest first.
    for (bottom, rows, wide) in [(12, 16, 11), (2, 14, 9), (-8, 13, 7)] {
        for row in 0..rows {
            let half = wide * (rows - row) / rows;
            for dx in -half..=half {
                let y = bottom - row;
                canvas.put(dx, y, leaf(dx, y, dx, 0, half, colors));
            }
        }
    }
    canvas.finish()
}

pub const LAMP_HEIGHT: i32 = 40;

pub fn lamp_post() -> Drawing {
    let mut canvas = Canvas::new();
    shadow(&mut canvas, 5);
    canvas.extrude((0.475, 0.525, 0.475, 0.525), 0, LAMP_HEIGHT, |_| {
        Some(rgb(0x3c444c))
    });
    canvas.extrude(
        (0.43, 0.57, 0.43, 0.57),
        LAMP_HEIGHT,
        LAMP_HEIGHT + 5,
        |surface| {
            Some(match surface {
                Surface::Top { .. } => rgb(0x5c6670),
                Surface::Side { .. } => rgb(0xe8e4c0),
            })
        },
    );
    canvas.finish()
}

/// The lit lamp head, drawn over the post after dark.
pub fn lamp_light() -> Drawing {
    let mut canvas = Canvas::new();
    canvas.extrude(
        (0.43, 0.57, 0.43, 0.57),
        LAMP_HEIGHT,
        LAMP_HEIGHT + 5,
        |surface| match surface {
            Surface::Top { .. } => None,
            Surface::Side { .. } => Some(rgb(0xfff4b0)),
        },
    );
    canvas.finish()
}

/// The pool of light a lamp throws on the ground. Stepped rather than smooth,
/// to stay in character.
pub fn lamp_glow() -> Drawing {
    // An ellipse twice as wide as it is tall.
    let (rx, ry) = (56, 28);
    let mut canvas = Canvas::new();
    for y in -ry..=ry {
        for x in -rx..=rx {
            // Distance from the center in thousandths of the radius, squared.
            let d = 1000 * (x * x + 4 * y * y) / (rx * rx);
            let alpha = match d {
                0..120 => 96,
                120..360 => 66,
                360..640 => 42,
                640..=1000 => 20,
                _ => continue,
            };
            canvas.put(x, 16 + y, shade([255, 224, 128, alpha], 100));
        }
    }
    canvas.finish()
}
