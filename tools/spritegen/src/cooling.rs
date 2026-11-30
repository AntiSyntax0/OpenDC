//! Fans and air conditioners: boxes hung on walls, cabinets on the floor, and
//! what stands in the yard or on a roof.

use opendc_data::defs::CoolingRole;
use opendc_render::Rgba;
use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Footprint, Surface, rgb, shade};

/// How high what stands on a roof is drawn, in pixels: just above the walls.
pub const ROOF_UP: i32 = 60;

/// How far a thing hung on a wall reaches along it, from what height to what,
/// and how far out.
fn hung_size(role: CoolingRole) -> (f32, i32, i32, f32) {
    match role {
        CoolingRole::ExhaustFan => (0.24, 22, 40, 0.07),
        CoolingRole::IndoorUnit => (0.38, 32, 42, 0.1),
        CoolingRole::Evaporative => (0.3, 16, 40, 0.13),
        _ => (0.34, 12, 28, 0.13),
    }
}

/// A fan or unit on the wall running along an axis.
pub fn hung(role: CoolingRole, axis: Axis) -> Drawing {
    let (half, from, to, depth) = hung_size(role);
    let footprint: Footprint = match axis {
        Axis::X => (0.5 - half, 0.5 + half, -depth, depth),
        Axis::Y => (-depth, depth, 0.5 - half, 0.5 + half),
    };
    let long_side = match axis {
        Axis::X => Side::Left,
        Axis::Y => Side::Right,
    };
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, from, to, |surface| {
        Some(match surface {
            Surface::Top { .. } => rgb(0xdce0e4),
            Surface::Side {
                side, along, up, ..
            } => {
                let across = (along - (0.5 - half)) / (2.0 * half);
                let light = if side == Side::Left { 100 } else { 78 };
                let high = (up - from) as f32 / (to - from) as f32;
                let color = if side != long_side {
                    rgb(0xb4bcc4)
                } else if role == CoolingRole::Evaporative
                    && (0.1..0.9).contains(&across)
                    && (0.12..0.88).contains(&high)
                {
                    // Wet pads, woven.
                    if (up + (across * 24.0) as i32) % 3 == 0 {
                        rgb(0x8c6434)
                    } else {
                        rgb(0xc49c5c)
                    }
                } else if role == CoolingRole::ExhaustFan {
                    // A round fan behind a guard.
                    let (a, b) = ((across - 0.5) * 2.0, (high - 0.5) * 2.0);
                    let radius = a * a + b * b;
                    if radius > 0.85 {
                        rgb(0x8c949c)
                    } else if radius < 0.07 || (up + (across * 20.0) as i32) % 4 == 0 {
                        rgb(0xaab0b8)
                    } else {
                        rgb(0x20242c)
                    }
                } else if high < 0.35 && (0.08..0.92).contains(&across) {
                    // The louvres that the cold air leaves by.
                    if up % 2 == 0 {
                        rgb(0x30363e)
                    } else {
                        rgb(0x8c949c)
                    }
                } else if (0.78..0.9).contains(&across) && (0.6..0.8).contains(&high) {
                    rgb(0x48c8e8)
                } else {
                    rgb(0xeceef0)
                };
                shade(color, light)
            }
        })
    });
    canvas.finish()
}

/// How tall a standing one is, and half its width and half its depth.
fn size(role: CoolingRole) -> (i32, f32, f32) {
    match role {
        CoolingRole::Crac => (38, 0.44, 0.28),
        CoolingRole::Rooftop => (15, 0.44, 0.34),
        CoolingRole::Chiller => (22, 0.46, 0.34),
        CoolingRole::WaterChiller => (18, 0.46, 0.28),
        CoolingRole::Tower => (34, 0.42, 0.42),
        CoolingRole::DryCooler => (13, 0.46, 0.36),
        CoolingRole::Pump => (9, 0.30, 0.22),
        CoolingRole::Crah => (38, 0.44, 0.28),
        CoolingRole::WaterTank => (28, 0.36, 0.36),
        // As tall and deep as a rack, and half as wide.
        CoolingRole::InRow | CoolingRole::InRowWater => (40, 0.18, 0.40),
        CoolingRole::Cdu => (30, 0.34, 0.34),
        CoolingRole::Humidifier => (18, 0.22, 0.22),
        CoolingRole::Dehumidifier => (22, 0.26, 0.20),
        _ => (17, 0.38, 0.30),
    }
}

fn face(role: CoolingRole, front: bool, across: f32, up: i32, top: i32) -> Rgba {
    let inside = |from: f32, to: f32| (from..to).contains(&across);
    match role {
        CoolingRole::Crac => {
            if front && inside(0.6, 0.85) && (top - 9..top - 4).contains(&up) {
                rgb(0x48c8e8)
            } else if front && inside(0.08, 0.92) && (4..top - 14).contains(&up) && up % 3 != 0 {
                rgb(0x283038)
            } else {
                rgb(0xd4d8dc)
            }
        }
        CoolingRole::Rooftop => {
            if front && inside(0.55, 0.92) && (3..top - 3).contains(&up) && up % 2 == 0 {
                rgb(0x283038)
            } else if front && inside(0.12, 0.4) && (4..top - 4).contains(&up) {
                rgb(0x98a0a8)
            } else {
                rgb(0xbcb8a8)
            }
        }
        CoolingRole::Crah => {
            if front && inside(0.6, 0.85) && (top - 9..top - 4).contains(&up) {
                rgb(0x68e8a0)
            } else if front && inside(0.08, 0.92) && (4..top - 14).contains(&up) && up % 3 != 0 {
                rgb(0x1c3858)
            } else {
                rgb(0xc8d8e8)
            }
        }
        CoolingRole::Chiller => {
            if (3..top - 8).contains(&up) && inside(0.06, 0.94) && (across * 32.0) as i32 % 2 == 0 {
                rgb(0x3c4854)
            } else if (top - 6..top - 3).contains(&up) {
                rgb(0x3880d8)
            } else {
                rgb(0xccd4d8)
            }
        }
        CoolingRole::WaterChiller => {
            // Two long barrels, one above the other.
            if inside(0.06, 0.94) && (3..8).contains(&up) {
                rgb(0x2c6cb0)
            } else if inside(0.06, 0.94) && (10..15).contains(&up) {
                rgb(0x4c90d4)
            } else if front && inside(0.7, 0.9) && up >= 15 {
                rgb(0x68e8a0)
            } else {
                rgb(0x586470)
            }
        }
        CoolingRole::Tower => {
            if (4..13).contains(&up) && up % 3 != 0 && inside(0.08, 0.92) {
                rgb(0x283848)
            } else if up < 3 {
                rgb(0x3880d8)
            } else if (across * 10.0) as i32 % 3 == 0 {
                rgb(0x9cacb4)
            } else {
                rgb(0xbcccd4)
            }
        }
        CoolingRole::DryCooler => {
            if (3..top - 2).contains(&up) && inside(0.04, 0.96) && up % 2 == 0 {
                rgb(0x70808c)
            } else {
                rgb(0xb8c0c4)
            }
        }
        CoolingRole::Pump => {
            if up < 3 {
                rgb(0x4c4c50)
            } else if inside(0.1, 0.55) {
                rgb(0x2c8c5c)
            } else {
                rgb(0x3880d8)
            }
        }
        CoolingRole::InRow | CoolingRole::InRowWater => {
            let light = if role == CoolingRole::InRow {
                rgb(0x48c8e8)
            } else {
                rgb(0x68e8a0)
            };
            if front && inside(0.2, 0.8) && (top - 7..top - 4).contains(&up) {
                light
            } else if inside(0.1, 0.9) && (3..top - 10).contains(&up) && up % 3 != 0 {
                rgb(0x303c48)
            } else {
                rgb(0x808c98)
            }
        }
        CoolingRole::Cdu => {
            // A dark cabinet with a pipe out and a pipe back.
            if front && inside(0.16, 0.32) && up < top - 6 {
                rgb(0x3880d8)
            } else if front && inside(0.38, 0.54) && up < top - 6 {
                rgb(0xd86848)
            } else if front && inside(0.66, 0.88) && (top - 10..top - 5).contains(&up) {
                rgb(0x68e8a0)
            } else {
                rgb(0x404850)
            }
        }
        CoolingRole::Humidifier => {
            let band = (top - 4..top - 2).contains(&up);
            let gauge = front && inside(0.4, 0.6) && (4..top - 7).contains(&up);
            if band || gauge {
                rgb(0x78d0f0)
            } else {
                rgb(0xe8ecf0)
            }
        }
        CoolingRole::Dehumidifier => {
            if front && inside(0.12, 0.88) && (8..top - 4).contains(&up) && up % 3 != 0 {
                rgb(0x585048)
            } else if front && inside(0.3, 0.7) && (3..6).contains(&up) {
                rgb(0xe0a850)
            } else {
                rgb(0xd8d0c0)
            }
        }
        CoolingRole::WaterTank => {
            if up % 9 == 0 {
                rgb(0x385c74)
            } else if front && inside(0.46, 0.54) && up < top - 4 {
                rgb(0x78d0f0)
            } else {
                rgb(0x5888a8)
            }
        }
        _ => {
            if inside(0.1, 0.9) && (3..top - 3).contains(&up) && (across * 24.0) as i32 % 2 == 0 {
                rgb(0x4c545c)
            } else {
                rgb(0xc4c8cc)
            }
        }
    }
}

/// A standing one whose front points in view direction `facing`, as for a
/// rack, on the ground or raised to a roof.
pub fn standing(role: CoolingRole, facing: u8, roof: bool) -> Drawing {
    let (height, wide, deep) = size(role);
    let (half_u, half_v) = if facing.is_multiple_of(2) {
        (deep, wide)
    } else {
        (wide, deep)
    };
    let footprint = (0.5 - half_u, 0.5 + half_u, 0.5 - half_v, 0.5 + half_v);
    let base = if roof { ROOF_UP } else { 0 };
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, base, base + height, |surface| {
        Some(match surface {
            Surface::Top { u, v } => {
                // The fan on top of what gives off heat.
                let (a, b) = ((u - 0.5) / half_u, (v - 0.5) / half_v);
                let radius = a * a + b * b;
                let flat = matches!(
                    role,
                    CoolingRole::Crac
                        | CoolingRole::InRow
                        | CoolingRole::InRowWater
                        | CoolingRole::Cdu
                        | CoolingRole::Humidifier
                        | CoolingRole::Dehumidifier
                        | CoolingRole::Crah
                        | CoolingRole::WaterChiller
                        | CoolingRole::Pump
                        | CoolingRole::WaterTank
                );
                if flat || radius > 0.55 {
                    rgb(0xe0e4e8)
                } else if radius < 0.05 || (a * b).abs() < 0.03 {
                    rgb(0xaab0b8)
                } else {
                    rgb(0x283038)
                }
            }
            Surface::Side {
                side, along, up, ..
            } => {
                let direction = match side {
                    Side::Right => 0,
                    Side::Left => 1,
                };
                let (from, half) = match side {
                    Side::Right => (0.5 - half_v, half_v),
                    Side::Left => (0.5 - half_u, half_u),
                };
                let across = (along - from) / (2.0 * half);
                let up = up - base;
                let color = face(role, facing == direction, across, up, height);
                let light = if side == Side::Left { 100 } else { 78 };
                if up == 0 {
                    shade(color, 60)
                } else {
                    shade(color, light)
                }
            }
        })
    });
    canvas.finish()
}
