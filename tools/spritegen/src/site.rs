//! Cable trays, utility entry boxes and markings on the ground.

use opendc_render::Rgba;
use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Footprint, Surface, noise, rgb, shade};

/// How high overhead trays hang, in pixels: above a rack, below a ceiling.
const TRAY_UP: i32 = 46;
const TRAY_THICK: i32 = 3;
/// Half the width of a tray, in tiles.
const TRAY_HALF: f32 = 0.09;
pub const ENTRY_HEIGHT: i32 = 26;

#[derive(Clone, Copy, PartialEq)]
pub enum Cable {
    Power,
    Data,
    Pipe,
}

/// Power and data run side by side, so that both can be seen in one tile.
fn lane(cable: Cable) -> f32 {
    match cable {
        Cable::Power => 0.36,
        Cable::Data => 0.64,
        Cable::Pipe => 0.5,
    }
}

/// The stretch of tray from the middle of the tile toward one side. `None` is
/// the middle itself.
fn stretch(cable: Cable, arm: Option<u8>) -> Footprint {
    let c = lane(cable);
    let (low, high) = (c - TRAY_HALF, c + TRAY_HALF);
    match arm {
        None => (low, high, low, high),
        Some(0) => (high, 1.0, low, high),
        Some(1) => (low, high, high, 1.0),
        Some(2) => (0.0, low, low, high),
        _ => (low, high, 0.0, low),
    }
}

pub fn tray(cable: Cable, overhead: bool, arm: Option<u8>) -> Drawing {
    let (rail, bed) = match cable {
        Cable::Power => (rgb(0xe08820), rgb(0xfcc050)),
        Cable::Data => (rgb(0x2868b8), rgb(0x68b0f0)),
        Cable::Pipe => (rgb(0x3c8c78), rgb(0x84d0b8)),
    };
    let footprint = stretch(cable, arm);
    let (from, to) = if overhead {
        (TRAY_UP, TRAY_UP + TRAY_THICK)
    } else {
        (0, 1)
    };
    let c = lane(cable);
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, from, to, |surface| match surface {
        Surface::Top { u, v } => {
            // Across the tray, and along it.
            let (across, along) = match arm {
                Some(1 | 3) => (u - c, v),
                _ => (v - c, u),
            };
            let edge = across.abs() > TRAY_HALF - 0.035;
            let rung = ((along * 10.0) as i32) % 2 == 0;
            let color = if edge {
                rail
            } else if rung {
                bed
            } else if overhead && cable == Cable::Power {
                // The gaps of a ladder tray.
                return None;
            } else {
                shade(bed, 70)
            };
            Some(if overhead { color } else { faded(color, edge) })
        }
        Surface::Side { side, .. } => overhead.then(|| {
            let light = if side == Side::Left { 72 } else { 56 };
            shade(rail, light)
        }),
    });
    canvas.finish()
}

/// How far above the other trays ducts hang.
const DUCT_ABOVE: i32 = 7;
const DUCT_THICK: i32 = 5;
const DUCT_HALF: f32 = 0.13;

/// A stretch of sheet metal duct with a stripe along it, blue for cold air
/// and red for hot. `grille` hangs a vent under the middle of it.
pub fn duct(hot: bool, grille: bool, arm: Option<u8>) -> Drawing {
    let stripe = if hot { rgb(0xd05840) } else { rgb(0x4090d8) };
    let metal = rgb(0xc4ccd0);
    // Cold and hot run side by side.
    let c: f32 = if hot { 0.7 } else { 0.3 };
    let (low, high) = (c - DUCT_HALF, c + DUCT_HALF);
    let footprint = match arm {
        None => (low, high, low, high),
        Some(0) => (high, 1.0, low, high),
        Some(1) => (low, high, high, 1.0),
        Some(2) => (0.0, low, low, high),
        _ => (low, high, 0.0, low),
    };
    // A vent reaches lower than the duct.
    let from = TRAY_UP + DUCT_ABOVE - if grille { 4 } else { 0 };
    let to = TRAY_UP + DUCT_ABOVE + DUCT_THICK;
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, from, to, |surface| match surface {
        Surface::Top { u, v } => {
            let across = match arm {
                Some(1 | 3) => u - c,
                _ => v - c,
            };
            Some(if grille {
                let slat = (((u + v) * 16.0) as i32) % 2 == 0;
                if slat { stripe } else { rgb(0x40484c) }
            } else if across.abs() < 0.035 {
                stripe
            } else {
                metal
            })
        }
        Surface::Side { side, up, .. } => {
            let light = if side == Side::Left { 82 } else { 64 };
            let color = if grille && up < from + 4 {
                stripe
            } else {
                metal
            };
            Some(shade(color, light))
        }
    });
    canvas.finish()
}

/// Under-floor trays show faintly through the panels.
fn faded(color: Rgba, edge: bool) -> Rgba {
    [color[0], color[1], color[2], if edge { 190 } else { 110 }]
}

/// One layer of the cables lying in a tray, in white for the game to color.
/// The game stacks more layers as a tray fills.
pub fn bundle(cable: Cable, overhead: bool, arm: Option<u8>) -> Drawing {
    let c = lane(cable);
    let half = TRAY_HALF * 0.55;
    let (low, high) = (c - half, c + half);
    let footprint = match arm {
        None => (low, high, low, high),
        Some(0) => (high, 1.0, low, high),
        Some(1) => (low, high, high, 1.0),
        Some(2) => (0.0, low, low, high),
        _ => (low, high, 0.0, low),
    };
    let up = if overhead { TRAY_UP + TRAY_THICK } else { 1 };
    let mut canvas = Canvas::new();
    canvas.floor(footprint, |_, _, _, _| Some(opendc_render::WHITE));
    let mut drawing = canvas.finish();
    drawing.anchor[1] += up;
    drawing
}

/// A cabinet that straddles a wall, where a connection comes in.
pub fn entry(cable: Cable, axis: Axis) -> Drawing {
    let footprint = match axis {
        Axis::X => (0.28, 0.72, -0.14, 0.14),
        Axis::Y => (-0.14, 0.14, 0.28, 0.72),
    };
    let (body, trim) = match cable {
        Cable::Power => (rgb(0xd8a028), rgb(0x302c24)),
        Cable::Data => (rgb(0x3c84cc), rgb(0xf0f4f8)),
        // Water: a green cabinet over the stop valve.
        Cable::Pipe => (rgb(0x3c8c64), rgb(0xe8f4ec)),
    };
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, 0, ENTRY_HEIGHT, |surface| {
        Some(match surface {
            Surface::Top { .. } => shade(body, 125),
            Surface::Side {
                side, along, up, ..
            } => {
                let light = if side == Side::Left { 100 } else { 78 };
                let door = (0.36..0.64).contains(&along);
                let color = match cable {
                    // A meter behind a window.
                    Cable::Power if door && (13..20).contains(&up) => rgb(0xe8f0f0),
                    Cable::Power if door && (5..9).contains(&up) => trim,
                    // Rows of ports.
                    Cable::Data if door && (6..20).contains(&up) && up % 4 < 2 => trim,
                    // A blue pipe up the front.
                    Cable::Pipe if (0.46..0.54).contains(&along) && up < 18 => rgb(0x3880d8),
                    Cable::Pipe if door && (14..18).contains(&up) => trim,
                    _ if up < 3 => rgb(0x686460),
                    _ => body,
                };
                shade(color, light)
            }
        })
    });
    canvas.finish()
}

/// Freshly dug ground, where a connection is still being installed.
pub fn trench() -> Drawing {
    let mut canvas = Canvas::new();
    canvas.floor((0.32, 0.68, 0.32, 0.68), |x, y, _, _| {
        Some(match noise(x, y, 47) % 5 {
            0 => rgb(0x5c4020),
            1 => rgb(0x9c7440),
            _ => rgb(0x7c582c),
        })
    });
    canvas.finish()
}

/// The solid line between a road and its pull-over lane.
pub fn lane_line(axis: Axis) -> Drawing {
    let footprint = match axis {
        Axis::X => (0.0, 1.0, -0.04, 0.04),
        Axis::Y => (-0.04, 0.04, 0.0, 1.0),
    };
    let mut canvas = Canvas::new();
    canvas.floor(footprint, |_, _, _, _| Some(rgb(0xdcdcd4)));
    canvas.finish()
}

/// The dashed line around the company's land.
pub fn boundary(axis: Axis) -> Drawing {
    let footprint = match axis {
        Axis::X => (0.0, 1.0, -0.035, 0.035),
        Axis::Y => (-0.035, 0.035, 0.0, 1.0),
    };
    let mut canvas = Canvas::new();
    canvas.floor(footprint, |_, _, u, v| {
        let along = if axis == Axis::X { u } else { v };
        (((along * 8.0) as i32) % 2 == 0).then_some(rgb(0xfcfcdc))
    });
    canvas.finish()
}
