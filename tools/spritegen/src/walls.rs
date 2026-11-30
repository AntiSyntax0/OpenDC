//! Walls standing on the lines between tiles.

use opendc_render::Rgba;
use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Surface, rgb, shade};

pub const FULL_HEIGHT: i32 = 58;
pub const LOW_HEIGHT: i32 = 6;
/// Half the thickness, in tiles.
const HALF: f32 = 0.06;
const DOOR_HEIGHT: i32 = 44;

/// The face of a wall, the band along its top and its coping.
#[derive(Clone, Copy)]
pub struct Paint {
    pub face: Rgba,
    pub band: Rgba,
    pub coping: Rgba,
}

/// The block walls of the base game. The red coping echoes OpenTTD's roofs.
const BLOCK: Paint = Paint {
    face: rgb(0xe4dcc4),
    band: rgb(0xc4b89c),
    coping: rgb(0xb4503c),
};

/// A wall along the edge that starts at the tile's top corner.
pub fn wall(axis: Axis, height: i32, door: bool) -> Drawing {
    painted(axis, height, door, BLOCK)
}

/// A wall in colors of its own, as the example mod uses.
pub fn painted(axis: Axis, height: i32, door: bool, paint: Paint) -> Drawing {
    built(axis, height, door, false, paint)
}

/// A block wall with a transfer grille in it.
pub fn grille(axis: Axis, height: i32) -> Drawing {
    built(axis, height, false, true, BLOCK)
}

fn built(axis: Axis, height: i32, door: bool, grille: bool, paint: Paint) -> Drawing {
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
                    paint.coping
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
                    } else if grille
                        && side == long_side
                        && height == FULL_HEIGHT
                        && (0.2..0.8).contains(&along)
                        && (22..42).contains(&up)
                    {
                        let frame = !(0.24..0.76).contains(&along) || !(24..40).contains(&up);
                        if frame {
                            rgb(0x7c8488)
                        } else if up % 3 == 0 {
                            rgb(0xc8d0d4)
                        } else {
                            rgb(0x3c4448)
                        }
                    } else if up < 3 {
                        rgb(0x8c8474)
                    } else if up >= height - 3 && height == FULL_HEIGHT {
                        paint.band
                    } else {
                        paint.face
                    };
                shade(base, light)
            }
        })
    });
    canvas.finish()
}

/// A cage wall of wire mesh on steel posts, which can be seen through.
pub fn mesh(axis: Axis, height: i32, door: bool) -> Drawing {
    // Thinner than a wall, so that only one face of the wire shows.
    let thin = (-0.02, 0.02);
    let span = (-0.02, 1.02);
    let footprint = match axis {
        Axis::X => (span.0, span.1, thin.0, thin.1),
        Axis::Y => (thin.0, thin.1, span.0, span.1),
    };
    let long_side = match axis {
        Axis::X => Side::Left,
        Axis::Y => Side::Right,
    };
    let opening = 0.18..0.82;
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, 0, height, |surface| match surface {
        Surface::Top { u, v } => {
            let along = if axis == Axis::X { u } else { v };
            Some(
                if door && height == LOW_HEIGHT && opening.contains(&along) {
                    rgb(0x3c78b4)
                } else {
                    rgb(0xc8ccd4)
                },
            )
        }
        Surface::Side { side, along, up, x } => {
            if side != long_side {
                return Some(rgb(0x787c88));
            }
            let post = !(0.04..0.96).contains(&along);
            let rail = up < 3 || up >= height - 2 || (height == FULL_HEIGHT && up == height / 2);
            let jamb = door
                && opening.contains(&along)
                && (!(0.22..0.78).contains(&along) || up == DOOR_HEIGHT);
            let handle = door && (0.66..0.72).contains(&along) && (19..22).contains(&up);
            if handle {
                Some(rgb(0xf0d060))
            } else if jamb && up <= DOOR_HEIGHT {
                Some(rgb(0x3c78b4))
            } else if post || rail || height == LOW_HEIGHT {
                Some(rgb(0x9498a4))
            } else {
                // Crossed wires, with gaps between them.
                ((x + up).rem_euclid(6) == 0 || (x - up).rem_euclid(6) == 0).then(|| rgb(0xb0b4bc))
            }
        }
    });
    canvas.finish()
}

/// What closes in an aisle: clear strips that can be walked through, or rigid
/// panels, both in thin frames.
pub fn containment(axis: Axis, height: i32, strips: bool) -> Drawing {
    let thin = (-0.02, 0.02);
    let span = (-0.02, 1.02);
    let footprint = match axis {
        Axis::X => (span.0, span.1, thin.0, thin.1),
        Axis::Y => (thin.0, thin.1, span.0, span.1),
    };
    let long_side = match axis {
        Axis::X => Side::Left,
        Axis::Y => Side::Right,
    };
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, 0, height, |surface| match surface {
        Surface::Top { .. } => Some(rgb(0xd0e4ec)),
        Surface::Side { side, along, up, x } => {
            if side != long_side {
                return Some(rgb(0x7894a0));
            }
            let frame = !(0.04..0.96).contains(&along)
                || up < 2
                || up >= height - 3
                || height == LOW_HEIGHT;
            if frame {
                Some(rgb(0x88a8b8))
            } else if strips {
                // Clear strips with gaps to see through.
                (x.rem_euclid(4) < 2).then_some([0xa8, 0xd8, 0xe8, 110])
            } else {
                let rail = up == height / 2;
                Some(if rail {
                    rgb(0x88a8b8)
                } else {
                    [0xc0, 0xe0, 0xec, 120]
                })
            }
        }
    });
    canvas.finish()
}
