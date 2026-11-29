//! The pieces of the power chain: cabinets indoors, and the transformer,
//! generator and fuel tank in the yard.

use opendc_data::defs::UnitRole;
use opendc_render::Rgba;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Surface, rgb, shade};

pub const ROLES: [(UnitRole, &str); 6] = [
    (UnitRole::Transformer, "transformer"),
    (UnitRole::TransferSwitch, "transfer_switch"),
    (UnitRole::Ups, "ups"),
    (UnitRole::BatteryCabinet, "battery_cabinet"),
    (UnitRole::Generator, "generator"),
    (UnitRole::FuelTank, "fuel_tank"),
];

/// How tall one stands, and half its width and half its depth in tiles.
fn size(role: UnitRole) -> (i32, f32, f32) {
    match role {
        UnitRole::Transformer => (18, 0.34, 0.28),
        UnitRole::TransferSwitch => (28, 0.28, 0.16),
        UnitRole::Ups => (34, 0.36, 0.26),
        UnitRole::BatteryCabinet => (32, 0.36, 0.26),
        UnitRole::Generator => (20, 0.46, 0.26),
        UnitRole::FuelTank => (15, 0.44, 0.24),
    }
}

/// What a face shows, `across` running from 0 to 1 along it and `up` in
/// pixels above the floor.
fn face(role: UnitRole, front: bool, across: f32, up: i32, top: i32) -> Rgba {
    let inside = |from: f32, to: f32| (from..to).contains(&across);
    match role {
        UnitRole::Transformer => {
            let fins = !front && inside(0.15, 0.85) && (4..top - 3).contains(&up);
            if fins && (across * 20.0) as i32 % 2 == 0 {
                rgb(0x2c4430)
            } else if front && inside(0.38, 0.62) && (9..14).contains(&up) {
                rgb(0xe8c030)
            } else if front && inside(0.49, 0.52) {
                rgb(0x2c4430)
            } else {
                rgb(0x4c7050)
            }
        }
        UnitRole::TransferSwitch => {
            if front && inside(0.2, 0.8) && up >= top - 5 && up < top - 2 {
                rgb(0xe8c030)
            } else if front && inside(0.38, 0.62) && (11..17).contains(&up) {
                rgb(0xb42c20)
            } else {
                rgb(0x9ca4ac)
            }
        }
        UnitRole::Ups => {
            if front && inside(0.3, 0.7) && (top - 10..top - 5).contains(&up) {
                rgb(0x48d870)
            } else if front && inside(0.1, 0.9) && up < 14 && up % 3 == 1 {
                rgb(0x101318)
            } else {
                rgb(0x3c444e)
            }
        }
        UnitRole::BatteryCabinet => {
            if front && inside(0.1, 0.9) && up % 8 == 3 {
                rgb(0x101318)
            } else if front && inside(0.7, 0.85) && up % 8 == 6 {
                rgb(0x48d870)
            } else {
                rgb(0x525a66)
            }
        }
        UnitRole::Generator => {
            let grille = !front && inside(0.08, 0.55) && (6..top - 4).contains(&up) && up % 3 != 0;
            let radiator = front && inside(0.2, 0.8) && (5..top - 5).contains(&up) && up % 2 == 0;
            if up < 3 {
                rgb(0x24282e)
            } else if grille || radiator {
                rgb(0x34302a)
            } else {
                rgb(0xd89c2c)
            }
        }
        UnitRole::FuelTank => {
            let saddle = up < 4 && !(inside(0.12, 0.26) || inside(0.74, 0.88));
            if up < 4 {
                if saddle { rgb(0x181c20) } else { rgb(0x606870) }
            } else if (8..11).contains(&up) {
                rgb(0xb42c20)
            } else {
                rgb(0xd4d8dc)
            }
        }
    }
}

/// One unit whose front points in view direction `facing`, as for a rack.
pub fn unit(role: UnitRole, facing: u8) -> Drawing {
    let (top, wide, deep) = size(role);
    // The width runs across the front.
    let (half_u, half_v) = if facing.is_multiple_of(2) {
        (deep, wide)
    } else {
        (wide, deep)
    };
    let footprint = (0.5 - half_u, 0.5 + half_u, 0.5 - half_v, 0.5 + half_v);
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, 0, top, |surface| {
        Some(match surface {
            Surface::Top { u, v } => {
                let lid = face(role, false, 0.95, top - 1, top);
                // A generator's exhaust, near one end.
                let along = if half_u > half_v { u } else { v };
                if role == UnitRole::Generator && (0.2..0.3).contains(&along) {
                    rgb(0x24282e)
                } else {
                    shade(lid, 115)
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
                // The ends of a long unit are neither front nor back, and
                // show as its back does.
                let color = face(role, facing == direction, across, up, top);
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
