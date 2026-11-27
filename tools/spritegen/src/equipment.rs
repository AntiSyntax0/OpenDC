//! Rack cabinets and the equipment shown inside them.

use opendc_render::rack::{self, Side};
use opendc_render::{Rgba, WHITE};

use crate::paint::{Canvas, Drawing, Surface, rgb, shade};

/// What a face of the cabinet shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Front,
    Rear,
    Panel,
}

/// An empty cabinet whose front points in view direction `facing`: 0 is down
/// and right, 1 down and left, 2 up and left, 3 up and right.
pub fn cabinet(facing: u8) -> Drawing {
    let face_of = |side: Side| {
        let direction = match side {
            Side::Right => 0,
            Side::Left => 1,
        };
        if facing == direction {
            Face::Front
        } else if facing == (direction + 2) % 4 {
            Face::Rear
        } else {
            Face::Panel
        }
    };
    let columns = [rack::face(Side::Left), rack::face(Side::Right)];
    let (low, high) = (rack::INSET, 1.0 - rack::INSET);
    let mut canvas = Canvas::new();
    canvas.extrude((low, high, low, high), 0, rack::HEIGHT, |surface| {
        Some(match surface {
            Surface::Top { u, v } => {
                let inner = low + 0.04..high - 0.04;
                if inner.contains(&u) && inner.contains(&v) {
                    rgb(0x667080)
                } else {
                    rgb(0x2c323c)
                }
            }
            Surface::Side { side, up, x, .. } => {
                let columns = &columns[usize::from(side == Side::Right)];
                let index = columns
                    .iter()
                    .position(|&(cx, _)| cx == x)
                    .expect("side pixels are in face columns");
                let edge = index == 0 || index + 1 == columns.len();
                let rail = index < rack::RAIL || index + rack::RAIL >= columns.len();
                let framing = !(rack::PLINTH..rack::PLINTH + rack::UNITS).contains(&up);
                let light = if side == Side::Left { 100 } else { 78 };
                let color = match face_of(side) {
                    Face::Panel if edge || framing => rgb(0x242a34),
                    Face::Panel => rgb(0x4c5462),
                    _ if edge => rgb(0x20242c),
                    _ if framing => rgb(0x3c4450),
                    Face::Front if rail => rgb(0x6c7688),
                    Face::Rear if rail => rgb(0x505868),
                    // Empty space, with a faint mark every few units.
                    _ if (up - rack::PLINTH) % 6 == 0 => rgb(0x1c2028),
                    _ => rgb(0x101318),
                };
                shade(color, light)
            }
        })
    });
    canvas.finish()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    ServerLff,
    ServerSff,
    ServerNvme,
    ServerGpu,
    Switch,
    Patch,
    Blank,
    ServerRear,
    SwitchRear,
    PatchRear,
}

impl Unit {
    /// Sprite name without height and side.
    pub fn name(self) -> &'static str {
        match self {
            Self::ServerLff => "front_lff",
            Self::ServerSff => "front_sff",
            Self::ServerNvme => "front_nvme",
            Self::ServerGpu => "front_gpu",
            Self::Switch => "front_switch",
            Self::Patch => "front_patch",
            Self::Blank => "front_blank",
            Self::ServerRear => "rear_server",
            Self::SwitchRear => "rear_switch",
            Self::PatchRear => "rear_patch",
        }
    }

    pub fn heights(self) -> &'static [i32] {
        match self {
            Self::ServerLff
            | Self::ServerSff
            | Self::ServerNvme
            | Self::ServerGpu
            | Self::ServerRear => &[1, 2, 4],
            _ => &[1],
        }
    }

    /// Color at `column` (from the left) and `row` (from the bottom). The first
    /// four columns of servers stay plain for status lights.
    fn color(self, column: usize, row: i32, width: usize, height: i32) -> Rgba {
        let top = height > 1 && row == height - 1;
        let bottom = height > 1 && row == 0;
        let ear = column == 0 || column + 1 == width;
        let controls = column < 4;
        match self {
            Self::ServerLff | Self::ServerSff | Self::ServerNvme | Self::ServerGpu => {
                let body = rgb(0x8c96a6);
                if bottom {
                    shade(body, 55)
                } else if top {
                    shade(body, 125)
                } else if controls || ear {
                    rgb(0x464e5c)
                } else {
                    let at = column - 4;
                    match self {
                        // Wide drive carriers.
                        Self::ServerLff if at % 4 == 3 => rgb(0x2c323c),
                        Self::ServerLff => body,
                        // Narrow ones.
                        Self::ServerSff if at % 2 == 1 => rgb(0x303844),
                        Self::ServerSff => body,
                        Self::ServerNvme if at % 2 == 1 => rgb(0x303844),
                        Self::ServerNvme if row == height / 2 => rgb(0xf07828),
                        Self::ServerNvme => body,
                        // A mesh with a colored stripe.
                        _ if at == 1 => rgb(0x78d830),
                        _ if (at + row as usize).is_multiple_of(2) => rgb(0x20242c),
                        _ => rgb(0x687080),
                    }
                }
            }
            Self::Switch => {
                if column >= 3 && column % 2 == 1 && !ear {
                    rgb(0x101418)
                } else {
                    rgb(0x2c6c8c)
                }
            }
            Self::Patch => {
                if !column.is_multiple_of(3) && !ear {
                    rgb(0x181c20)
                } else {
                    rgb(0xb0b4bc)
                }
            }
            Self::Blank => {
                if ear {
                    rgb(0x606874)
                } else {
                    rgb(0x2c3038)
                }
            }
            Self::ServerRear => {
                let body = rgb(0x6c7480);
                // Two power supplies on the right.
                let supply = column + 8 >= width;
                if bottom {
                    shade(body, 55)
                } else if supply && (width - column).is_multiple_of(4) {
                    rgb(0x181c22)
                } else if supply {
                    rgb(0xa8aeb8)
                } else if column < 4 {
                    rgb(0x3c444e)
                } else if column.is_multiple_of(2) && row % 2 == 0 {
                    rgb(0x20242a)
                } else {
                    body
                }
            }
            Self::SwitchRear => {
                if column % 4 < 2 && column > 3 {
                    rgb(0x181c22)
                } else {
                    rgb(0x5c6470)
                }
            }
            // Patch cables fanning out.
            Self::PatchRear => match column % 5 {
                0 => rgb(0x3880f0),
                2 => rgb(0xf0d030),
                4 => rgb(0xe04838),
                _ => rgb(0x20242c),
            },
        }
    }
}

pub const UNITS: [Unit; 10] = [
    Unit::ServerLff,
    Unit::ServerSff,
    Unit::ServerNvme,
    Unit::ServerGpu,
    Unit::Switch,
    Unit::Patch,
    Unit::Blank,
    Unit::ServerRear,
    Unit::SwitchRear,
    Unit::PatchRear,
];

/// Equipment in the lowest rack unit; the game raises it as needed.
pub fn unit(kind: Unit, height: i32, side: Side) -> Drawing {
    let columns = rack::face(side);
    let width = rack::inner_width(side);
    let light = if side == Side::Left { 100 } else { 82 };
    let mut canvas = Canvas::new();
    for column in 0..width {
        for row in 0..height {
            let (x, y) = rack::unit_pixel(&columns, column, row);
            canvas.put(x, y, shade(kind.color(column, row, width, height), light));
        }
    }
    canvas.finish()
}

/// A single white pixel, tinted by the game to make status lights.
pub fn led() -> Drawing {
    let mut canvas = Canvas::new();
    canvas.put(0, 0, WHITE);
    canvas.finish()
}
