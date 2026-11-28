//! Construction crews: their trucks, people, machines and clutter.
//!
//! Everything is drawn as if it stood in the middle of a tile, so the game can
//! put it anywhere by offsetting that tile. Directions are numbered as the arms
//! of a cable tray are: toward +x on screen, then +y, -x and -y.

use opendc_render::Rgba;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Footprint, Surface, noise, rgb, shade};

/// Whose crew it is, which decides the colors.
#[derive(Clone, Copy, PartialEq)]
pub enum Trade {
    /// Mounts equipment and runs cables.
    Technician,
    Builders,
    Power,
    Data,
    Delivery,
}

pub const TRADES: [(Trade, &str); 5] = [
    (Trade::Builders, "builders"),
    (Trade::Power, "power"),
    (Trade::Data, "data"),
    (Trade::Delivery, "delivery"),
    (Trade::Technician, "tech"),
];

/// A box of a vehicle, measured in tiles along it (forward is positive) and
/// across it, and in pixels above the ground.
#[derive(Clone, Copy)]
struct Part {
    along: (f32, f32),
    across: (f32, f32),
    up: (i32, i32),
    color: Rgba,
    /// Heights that have windows.
    glass: Option<(i32, i32)>,
    /// Heights that have a painted stripe, and its color.
    stripe: Option<(i32, i32, Rgba)>,
}

fn part(along: (f32, f32), across: (f32, f32), up: (i32, i32), color: u32) -> Part {
    Part {
        along,
        across,
        up,
        color: rgb(color),
        glass: None,
        stripe: None,
    }
}

fn footprint(part: &Part, direction: u8) -> Footprint {
    let ((a, b), (c, d)) = (part.along, part.across);
    match direction {
        0 => (0.5 + a, 0.5 + b, 0.5 + c, 0.5 + d),
        1 => (0.5 + c, 0.5 + d, 0.5 + a, 0.5 + b),
        2 => (0.5 - b, 0.5 - a, 0.5 + c, 0.5 + d),
        _ => (0.5 + c, 0.5 + d, 0.5 - b, 0.5 - a),
    }
}

/// How near the viewer the middle of some parts is.
fn nearness(parts: &[Part], direction: u8) -> f32 {
    let sum: f32 = parts
        .iter()
        .map(|p| {
            let (u0, u1, v0, v1) = footprint(p, direction);
            (u0 + u1 + v0 + v1) / 2.0
        })
        .sum();
    sum / parts.len() as f32
}

fn paint_part(canvas: &mut Canvas, part: &Part, direction: u8) {
    let (from, to) = part.up;
    canvas.extrude(footprint(part, direction), from, to, |surface| {
        Some(match surface {
            Surface::Top { .. } => shade(part.color, 118),
            Surface::Side { side, up, .. } => {
                let light = if side == Side::Left { 96 } else { 74 };
                let color = match (part.glass, part.stripe) {
                    (Some((a, b)), _) if (a..b).contains(&up) => rgb(0xa8d8f0),
                    (_, Some((a, b, stripe))) if (a..b).contains(&up) => stripe,
                    _ => part.color,
                };
                shade(color, light)
            }
        })
    });
}

/// Paints groups of parts, the farthest group first. Within a group they are
/// painted as listed.
fn paint_groups(canvas: &mut Canvas, mut groups: Vec<Vec<Part>>, direction: u8) {
    groups.sort_by(|a, b| nearness(a, direction).total_cmp(&nearness(b, direction)));
    for group in groups {
        for part in &group {
            paint_part(canvas, part, direction);
        }
    }
}

pub fn truck(trade: Trade, direction: u8) -> Drawing {
    let (body, trim) = match trade {
        Trade::Builders => (0xc84830, 0xe8e0d0),
        Trade::Power => (0xe8a020, 0x303030),
        Trade::Data => (0xf0f0e8, 0x2868b8),
        Trade::Delivery => (0x3c7c50, 0xf0d860),
        Trade::Technician => (0x28303c, 0x38d0c0),
    };
    let mut canvas = Canvas::new();
    // Wheels on the far side go under the chassis, the near ones over it.
    let wheels: Vec<Part> = [-0.42, 0.42]
        .into_iter()
        .flat_map(|l: f32| {
            [(-0.31, -0.2), (0.2, 0.31)]
                .map(|across| part((l - 0.13, l + 0.13), across, (0, 7), 0x202020))
        })
        .collect();
    let chassis = part((-0.66, 0.66), (-0.23, 0.23), (4, 8), 0x484440);
    let middle = nearness(&[chassis], direction);
    let (near, far): (Vec<Part>, Vec<Part>) = wheels
        .into_iter()
        .partition(|w| nearness(&[*w], direction) > middle);
    for part in far.iter().chain([&chassis]).chain(&near) {
        paint_part(&mut canvas, part, direction);
    }

    let mut cab = part((0.28, 0.66), (-0.27, 0.27), (7, 24), body);
    cab.glass = Some((16, 21));
    let beacon = part((0.4, 0.52), (-0.07, 0.07), (24, 27), 0xffc010);
    let bed = part((-0.66, 0.24), (-0.27, 0.27), (8, 13), body);
    let mut rear = vec![bed];
    if trade == Trade::Builders {
        // A load of blocks and timber.
        rear.push(part((-0.56, -0.2), (-0.2, 0.2), (13, 19), 0xa8a49c));
        rear.push(part((-0.16, 0.18), (-0.18, 0.18), (13, 16), 0xb88850));
    } else {
        let mut van = part((-0.64, 0.22), (-0.26, 0.26), (13, 27), 0xf0f0e8);
        van.stripe = Some((17, 21, rgb(trim)));
        if matches!(trade, Trade::Power | Trade::Delivery) {
            van.color = rgb(body);
        }
        rear.push(van);
    }
    paint_groups(&mut canvas, vec![rear, vec![cab, beacon]], direction);
    canvas.finish()
}

/// A piece of the excavator's arm: how far forward it is and how high.
type Reach = ((f32, f32), (i32, i32));

/// A mini excavator, with its arm raised or its bucket in the ground.
pub fn excavator(direction: u8, digging: bool) -> Drawing {
    let mut canvas = Canvas::new();
    let tracks = [(-0.27, -0.12), (0.12, 0.27)]
        .map(|across| vec![part((-0.34, 0.3), across, (0, 6), 0x302c28)]);
    paint_groups(&mut canvas, tracks.to_vec(), direction);

    let house = part((-0.3, 0.12), (-0.2, 0.2), (6, 15), 0xf0b818);
    let weight = part((-0.38, -0.28), (-0.18, 0.18), (6, 13), 0x484440);
    let mut cab = part((-0.14, 0.1), (-0.2, 0.0), (15, 28), 0xf0b818);
    cab.glass = Some((18, 26));
    let reach: &[Reach] = if digging {
        &[
            ((0.1, 0.28), (13, 18)),
            ((0.26, 0.44), (13, 18)),
            ((0.4, 0.52), (9, 15)),
            ((0.48, 0.56), (3, 10)),
        ]
    } else {
        &[
            ((0.1, 0.26), (14, 19)),
            ((0.24, 0.38), (19, 24)),
            ((0.36, 0.5), (22, 27)),
            ((0.46, 0.54), (13, 23)),
        ]
    };
    let mut arm: Vec<Part> = reach
        .iter()
        .map(|&(along, up)| part(along, (0.04, 0.11), up, 0xd89c10))
        .collect();
    let bucket_up = if digging { (0, 5) } else { (8, 14) };
    arm.push(part((0.44, 0.66), (0.0, 0.15), bucket_up, 0x686460));
    paint_groups(&mut canvas, vec![vec![weight, house, cab], arm], direction);
    canvas.finish()
}

/// Draws rows of letters as pixels, centered, with the last row at the feet.
fn pixels(canvas: &mut Canvas, rows: &[&str], color: impl Fn(char) -> Option<Rgba>) {
    let height = rows.len() as i32;
    for (y, row) in rows.iter().enumerate() {
        let width = row.chars().count() as i32;
        for (x, letter) in row.chars().enumerate() {
            if let Some(color) = color(letter) {
                canvas.put(x as i32 - width / 2, 17 - height + y as i32, color);
            }
        }
    }
}

fn shadow(canvas: &mut Canvas, radius: i32) {
    for y in -radius / 3..=radius / 3 {
        for x in -radius..=radius {
            if x * x + 9 * y * y <= radius * radius {
                canvas.put(x, 16 + y, [0, 0, 0, 70]);
            }
        }
    }
}

/// Two frames of walking, then two of working with a tool.
pub const WORKER_POSES: [&str; 4] = ["walk_0", "walk_1", "work_0", "work_1"];

pub fn worker(trade: Trade, pose: usize) -> Drawing {
    // H hard hat, S skin, V vest, R reflective band, L legs, B boots,
    // W tool handle, M tool head.
    const POSES: [[&str; 13]; 4] = [
        [
            "....HHH....",
            "...HHHHH...",
            "....SSS....",
            "....SSS....",
            "...VVVVV...",
            "..SVRRRVS..",
            "..SVVVVVS..",
            "....VVV....",
            "....LLL....",
            "....L.L....",
            "...L...L...",
            "...L...L...",
            "...B...B...",
        ],
        [
            "....HHH....",
            "...HHHHH...",
            "....SSS....",
            "....SSS....",
            "...VVVVV...",
            "...VRRRV...",
            "...SVVVS...",
            "....VVV....",
            "....LLL....",
            "....L.L....",
            "....L.L....",
            "....L.L....",
            "....B.B....",
        ],
        [
            "....HHH.MMM",
            "...HHHHH.W.",
            "....SSS..W.",
            "....SSS.W..",
            "...VVVVSS..",
            "..SVRRRV...",
            "..SVVVVV...",
            "....VVV....",
            "....LLL....",
            "....L.L....",
            "...L...L...",
            "...L...L...",
            "...B...B...",
        ],
        [
            "...........",
            "...........",
            "....HHH....",
            "...HHHHH...",
            "....SSS....",
            "...VVSSS...",
            "..VVRRVSS..",
            "..VVVVV..W.",
            "....LLL...W",
            "....L.L...W",
            "...L...L.MM",
            "...L...L.MM",
            "...B...B...",
        ],
    ];
    let (hat, vest) = match trade {
        Trade::Builders => (rgb(0xfcd020), rgb(0xf06818)),
        Trade::Power => (rgb(0xf8f8f8), rgb(0xd8e828)),
        Trade::Data => (rgb(0xf8f8f8), rgb(0x2878d8)),
        // A cap and a polo shirt.
        Trade::Delivery => (rgb(0x2c5c3c), rgb(0x4c9c64)),
        // No hard hat indoors: dark hair and a teal polo shirt.
        Trade::Technician => (rgb(0x382818), rgb(0x28a89c)),
    };
    let mut canvas = Canvas::new();
    shadow(&mut canvas, 5);
    pixels(&mut canvas, &POSES[pose], |letter| match letter {
        'H' => Some(hat),
        'S' => Some(rgb(0xd89870)),
        'V' => Some(vest),
        'R' => Some(rgb(0xe8f0f0)),
        'L' => Some(rgb(0x30405c)),
        'B' => Some(rgb(0x282018)),
        'W' => Some(rgb(0x8c6030)),
        'M' => Some(rgb(0x505058)),
        _ => None,
    });
    canvas.finish()
}

pub fn cone() -> Drawing {
    let mut canvas = Canvas::new();
    shadow(&mut canvas, 5);
    pixels(
        &mut canvas,
        &[
            "...O...", "...O...", "..WWW..", "..WWW..", "..OOO..", ".OOOOO.", "DDDDDDD",
        ],
        |letter| match letter {
            'O' => Some(rgb(0xf86010)),
            'W' => Some(rgb(0xf8f8f0)),
            'D' => Some(rgb(0x383430)),
            _ => None,
        },
    );
    canvas.finish()
}

/// A marker where a trench is going to be dug.
pub fn stake() -> Drawing {
    let mut canvas = Canvas::new();
    shadow(&mut canvas, 3);
    pixels(
        &mut canvas,
        &[
            "...FFF", "...FFF", "...F..", "...W..", "...W..", "...W..", "...W..",
        ],
        |letter| match letter {
            'F' => Some(rgb(0xf838a0)),
            'W' => Some(rgb(0xc8a060)),
            _ => None,
        },
    );
    canvas.finish()
}

/// A heap of what came out of a trench.
pub fn spoil() -> Drawing {
    let mut canvas = Canvas::new();
    for y in -7..=4 {
        for x in -11..=11 {
            // Rounded on top, flat at the bottom.
            let tall = if y < 0 { 7 } else { 4 };
            if x * x * tall * tall + y * y * 121 <= 121 * tall * tall {
                let color = match noise(x, y, 91) % 6 {
                    0 => rgb(0x5c4020),
                    1 => rgb(0xa88050),
                    _ if x + y * 2 > 3 => rgb(0x6c4c28),
                    _ => rgb(0x8c6838),
                };
                canvas.put(x, 16 + y, color);
            }
        }
    }
    canvas.finish()
}

/// A stack of blocks waiting to be laid.
pub fn pallet() -> Drawing {
    let mut canvas = Canvas::new();
    canvas.extrude((0.34, 0.66, 0.34, 0.66), 0, 2, |_| Some(rgb(0x8c6030)));
    canvas.extrude((0.37, 0.63, 0.37, 0.63), 2, 12, |surface| {
        Some(match surface {
            Surface::Top { .. } => rgb(0xc8c4bc),
            Surface::Side { side, up, x, .. } => {
                let light = if side == Side::Left { 96 } else { 76 };
                let joint = up % 4 == 1 || (x + up / 4 * 3).rem_euclid(7) == 0;
                shade(rgb(if joint { 0x6c6860 } else { 0xb0aca4 }), light)
            }
        })
    });
    canvas.finish()
}

/// Boxed servers set down beside a delivery truck.
pub fn parcels() -> Drawing {
    let mut canvas = Canvas::new();
    let boxes = [
        ((0.28, 0.56, 0.3, 0.62), 0, 9),
        ((0.58, 0.76, 0.42, 0.66), 0, 7),
        ((0.31, 0.53, 0.34, 0.58), 9, 15),
    ];
    for (footprint, from, to) in boxes {
        canvas.extrude(footprint, from, to, |surface| {
            Some(match surface {
                // A strip of tape across the lid.
                Surface::Top { u, v } if (u - v + 1.0).rem_euclid(0.2) < 0.04 => rgb(0xe8d098),
                Surface::Top { .. } => rgb(0xd0a060),
                Surface::Side { side, up, .. } => {
                    let light = if side == Side::Left { 96 } else { 76 };
                    let seam = up == from || up == to - 1;
                    shade(rgb(if seam { 0x805828 } else { 0xb88848 }), light)
                }
            })
        });
    }
    canvas.finish()
}

/// A puff of dust, growing and thinning through three frames.
pub fn dust(frame: u32) -> Drawing {
    let mut canvas = Canvas::new();
    let radius = 4 + 2 * frame as i32;
    let alpha = 190 - 55 * frame as u8;
    for y in -radius..=radius {
        for x in -radius..=radius {
            if x * x + 2 * y * y <= radius * radius && !noise(x, y, 23 + frame).is_multiple_of(3) {
                canvas.put(x, 12 - 3 * frame as i32 + y, [0xd8, 0xc8, 0xa0, alpha]);
            }
        }
    }
    canvas.finish()
}

/// An open trench, in pieces like a cable tray: the middle of a tile and a
/// stretch toward each side.
pub fn dug(arm: Option<u8>) -> Drawing {
    const HALF: f32 = 0.17;
    let (low, high) = (0.5 - HALF, 0.5 + HALF);
    let footprint = match arm {
        None => (low, high, low, high),
        Some(0) => (high, 1.0, low, high),
        Some(1) => (low, high, high, 1.0),
        Some(2) => (0.0, low, low, high),
        _ => (low, high, 0.0, low),
    };
    let mut canvas = Canvas::new();
    canvas.floor(footprint, |x, y, u, v| {
        let across = match arm {
            Some(1 | 3) => u - 0.5,
            Some(_) => v - 0.5,
            None => 0.0,
        };
        Some(if across.abs() > HALF - 0.05 {
            rgb(0x9c7440)
        } else if noise(x, y, 47).is_multiple_of(6) {
            rgb(0x5c4020)
        } else {
            rgb(0x402c18)
        })
    });
    canvas.finish()
}
