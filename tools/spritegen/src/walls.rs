//! Walls standing on the lines between tiles.

use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Surface, rgb, shade};

pub const FULL_HEIGHT: i32 = 58;
pub const LOW_HEIGHT: i32 = 6;
/// Half the thickness, in tiles.
const HALF: f32 = 0.06;
const DOOR_HEIGHT: i32 = 44;

/// A wall along the edge that starts at the tile's top corner.
pub fn wall(axis: Axis, height: i32, door: bool) -> Drawing {
    let span = (-HALF, 1.0 + HALF);
    let thin = (-HALF, HALF);
    let (footprint, long_side) = match axis {
        Axis::X => ((span.0, span.1, thin.0, thin.1), Side::Left),
        Axis::Y => ((thin.0, thin.1, span.0, span.1), Side::Right),
    };
    let opening = 0.18..0.82;
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, 0, height, |surface| {
        Some(match surface {
            Surface::Top { u, v } => {
                let along = if axis == Axis::X { u } else { v };
                if door && height == LOW_HEIGHT && opening.contains(&along) {
                    rgb(0x3c78b4)
                } else {
                    // The red coping echoes OpenTTD's roofs.
                    rgb(0xb4503c)
                }
            }
            Surface::Side {
                side, along, up, ..
            } => {
                let light = if side == Side::Left { 100 } else { 82 };
                let base =
                    if door && side == long_side && opening.contains(&along) && up < DOOR_HEIGHT {
                        let frame = !(0.23..0.77).contains(&along) || up >= DOOR_HEIGHT - 3;
                        if height == LOW_HEIGHT || !frame {
                            let handle = (0.66..0.72).contains(&along) && (19..22).contains(&up);
                            let pane = (0.34..0.66).contains(&along) && (28..37).contains(&up);
                            if handle {
                                rgb(0xf0d060)
                            } else if pane {
                                rgb(0xa8d8f0)
                            } else {
                                rgb(0x3c78b4)
                            }
                        } else {
                            rgb(0x5c5850)
                        }
                    } else if up < 3 {
                        rgb(0x8c8474)
                    } else if up >= height - 3 && height == FULL_HEIGHT {
                        rgb(0xc4b89c)
                    } else {
                        rgb(0xe4dcc4)
                    };
                shade(base, light)
            }
        })
    });
    canvas.finish()
}
