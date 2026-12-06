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

/// An empty rack `units` tall whose front points in view direction `facing`: 0
/// is down and right, 1 down and left, 2 up and left, 3 up and right. An open
/// frame shows through its sides.
pub fn cabinet(facing: u8, units: i32, open: bool) -> Drawing {
    let height = rack::PLINTH + units + rack::CAP;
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
    canvas.extrude((low, high, low, high), 0, height, |surface| {
        Some(match surface {
            Surface::Top { u, v } => {
                let inner = low + 0.04..high - 0.04;
                if inner.contains(&u) && inner.contains(&v) {
                    if open { rgb(0x101318) } else { rgb(0x667080) }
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
                let framing = !(rack::PLINTH..rack::PLINTH + units).contains(&up);
                let light = if side == Side::Left { 100 } else { 78 };
                let color = match face_of(side) {
                    // Crossbars between bare posts.
                    Face::Panel if open && !edge && !framing => {
                        if (up - rack::PLINTH) % 14 == 13 {
                            rgb(0x3c4450)
                        } else {
                            rgb(0x101318)
                        }
                    }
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
    /// A tower case lying on its side on a rack shelf, the shelf in the
    /// lowest row.
    TowerFront,
    TowerRear,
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
            Self::TowerFront => "front_tower",
            Self::TowerRear => "rear_tower",
        }
    }

    pub fn heights(self) -> &'static [i32] {
        match self {
            Self::ServerLff
            | Self::ServerSff
            | Self::ServerNvme
            | Self::ServerGpu
            | Self::ServerRear => &[1, 2, 4],
            Self::TowerFront | Self::TowerRear => &[2, 3, 4, 5, 6, 7, 8],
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
            Self::TowerFront | Self::TowerRear => tower(self, column, row, width, height),
        }
    }
}

/// A tower case on its shelf. The case lies on its side and leaves a gap at
/// one end of the shelf; its front shows a dark mesh, drive bays and a button,
/// and its back the supply, the ports and the card covers.
fn tower(kind: Unit, column: usize, row: i32, width: usize, height: i32) -> Rgba {
    let steel = rgb(0x6a717c);
    if row == 0 {
        // The shelf, its ends where it is bolted on a little darker.
        return if column == 0 || column + 1 == width {
            shade(steel, 70)
        } else {
            steel
        };
    }
    // What is behind, beside the case.
    let case_width = width * 7 / 8;
    if column >= case_width {
        return rgb(0x181b20);
    }
    let top = row == height - 1;
    let body = rgb(0x24272d);
    if top || column == 0 || column + 1 == case_width {
        return shade(body, 140);
    }
    let middle = row == (height + 1) / 2;
    match kind {
        Unit::TowerFront => {
            if column < 4 {
                // Plain, for the status light, with the power button.
                if column == 2 && middle {
                    rgb(0x9aa2ae)
                } else {
                    body
                }
            } else if column < 10 {
                // Drive bays, as stripes now that the case lies down.
                if row % 2 == 1 {
                    rgb(0x3a3e46)
                } else {
                    rgb(0x101215)
                }
            } else if (column + row as usize).is_multiple_of(2) {
                rgb(0x15171a)
            } else {
                rgb(0x2c3036)
            }
        }
        _ => {
            if column + 9 >= case_width {
                // The supply, with its fan.
                if column + 5 >= case_width && column + 3 < case_width && middle {
                    rgb(0x101215)
                } else {
                    rgb(0x9aa0a8)
                }
            } else if column < 6 {
                // Ports.
                if row % 2 == 0 && column % 2 == 1 {
                    rgb(0x2860c0)
                } else {
                    rgb(0x5c6470)
                }
            } else if column.is_multiple_of(3) {
                rgb(0x101215)
            } else {
                rgb(0x50565f)
            }
        }
    }
}

pub const UNITS: [Unit; 12] = [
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
    Unit::TowerFront,
    Unit::TowerRear,
];

/// The front of a router or firewall model: its maker's colors and its
/// ports, one row of pixels a rack unit, the lowest first. Each row is read
/// across the face, stretched to its width: `e` ear, `b` body, `a` the
/// maker's accent, `c` copper ports, `s` SFP+ cages, `y` SFP28, `q` QSFP,
/// `g` a green light, `w` a white label and `r` red.
pub struct NetFront {
    pub model: &'static str,
    pub body: u32,
    pub ear: u32,
    pub accent: u32,
    pub rows: &'static [&'static str],
}

impl NetFront {
    pub fn height(&self) -> i32 {
        self.rows.len() as i32
    }

    fn color(&self, column: usize, row: i32, width: usize) -> Rgba {
        let pattern = self.rows[row as usize].as_bytes();
        let at = (column * pattern.len() / width.max(1)).min(pattern.len() - 1);
        rgb(match pattern[at] {
            b'e' => self.ear,
            b'a' => self.accent,
            b'c' => 0x101418,
            b's' => 0x3c4450,
            b'y' => 0x6c6038,
            b'q' => 0x262a34,
            b'g' => 0x50d050,
            b'w' => 0xd8dce0,
            b'r' => 0xe04040,
            _ => self.body,
        })
    }
}

/// Each router and firewall of the base game: Wren in copper and orange,
/// Tern in teal and blue, Aurelian in charcoal and gold. Firewalls are red.
pub const NET_FRONTS: [NetFront; 12] = [
    NetFront {
        model: "wren_r4",
        body: 0xb86c2c,
        ear: 0x5c3418,
        accent: 0xf0a040,
        rows: &["ebgacbcbcbcbasbsbe"],
    },
    NetFront {
        model: "wren_r4_used",
        body: 0x8c6a50,
        ear: 0x4c3c30,
        accent: 0xa08060,
        rows: &["ebbacbcbcbbbasbbbe"],
    },
    NetFront {
        model: "tern_e4g",
        body: 0x2c6c8c,
        ear: 0x1c3c4c,
        accent: 0x78c8f0,
        rows: &["egwacccccccccasbse"],
    },
    NetFront {
        model: "tern_e8",
        body: 0x2c6c8c,
        ear: 0x1c3c4c,
        accent: 0x78c8f0,
        rows: &["egacccbsssssssssae"],
    },
    NetFront {
        model: "wren_r10",
        body: 0xb86c2c,
        ear: 0x5c3418,
        accent: 0xf0a040,
        rows: &["egabsbsbsbsbaayyae"],
    },
    NetFront {
        model: "aurelian_e2x",
        body: 0x34343c,
        ear: 0x1c1c22,
        accent: 0xd0a030,
        rows: &["egaayyaasssssssswe"],
    },
    NetFront {
        model: "aurelian_e4c",
        body: 0x34343c,
        ear: 0x1c1c22,
        accent: 0xd0a030,
        rows: &["egayyyyyyyyaqqqqae"],
    },
    NetFront {
        model: "tern_c16",
        body: 0x1c3c6c,
        ear: 0x10203c,
        accent: 0x78c8f0,
        rows: &["egsssssssssssssyye"],
    },
    NetFront {
        model: "aurelian_c8q",
        body: 0x34343c,
        ear: 0x1c1c22,
        accent: 0x8858c8,
        rows: &["egyyyyyyyyabqqqqbe", "eawaaaaaaaaaaaaage"],
    },
    NetFront {
        model: "tern_fw1",
        body: 0xa83434,
        ear: 0x1c3c4c,
        accent: 0x78c8f0,
        rows: &["egrwbccccccccbsbse"],
    },
    NetFront {
        model: "wren_fw10",
        body: 0xb84024,
        ear: 0x5c3418,
        accent: 0xf0a040,
        rows: &["egrwabssssssssbbae"],
    },
    NetFront {
        model: "aurelian_fw100",
        body: 0x242428,
        ear: 0x141418,
        accent: 0xd0a030,
        rows: &["egyyyyyyyyabqqqqbe", "erraarrrrrrrrrrwge"],
    },
];

/// The front of a router or firewall model.
pub fn net_front(front: &NetFront, side: Side) -> Drawing {
    let columns = rack::face(side);
    let width = rack::inner_width(side);
    let light = if side == Side::Left { 100 } else { 82 };
    let mut canvas = Canvas::new();
    for column in 0..width {
        for row in 0..front.height() {
            let (x, y) = rack::unit_pixel(&columns, column, row);
            canvas.put(x, y, shade(front.color(column, row, width), light));
        }
    }
    canvas.finish()
}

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

/// A thin box on a wall, with rows of breakers behind its door.
pub fn panel(axis: opendc_render::iso::Axis) -> Drawing {
    use opendc_render::iso::Axis;
    let footprint = match axis {
        Axis::X => (0.2, 0.8, -0.07, 0.07),
        Axis::Y => (-0.07, 0.07, 0.2, 0.8),
    };
    let mut canvas = Canvas::new();
    canvas.extrude(footprint, 8, 36, |surface| {
        Some(match surface {
            Surface::Top { .. } => rgb(0xd0d4d8),
            Surface::Side {
                side, along, up, ..
            } => {
                let light = if side == Side::Left { 100 } else { 78 };
                let door = (0.3..0.7).contains(&along) && (12..32).contains(&up);
                let color = if door && up % 4 < 2 && !(0.47..0.53).contains(&along) {
                    rgb(0x20242c)
                } else if door {
                    rgb(0x80868e)
                } else if up >= 33 {
                    rgb(0xd8b028)
                } else {
                    rgb(0xaab0b8)
                };
                shade(color, light)
            }
        })
    });
    canvas.finish()
}

/// Store room shelving running along the view's x or y axis, with a few boxes.
pub fn shelving(axis: opendc_render::iso::Axis) -> Drawing {
    use opendc_render::iso::Axis;
    let along_x = axis == Axis::X;
    let part = |a0: f32, a1: f32| {
        if along_x {
            (a0, a1, 0.3, 0.7)
        } else {
            (0.3, 0.7, a0, a1)
        }
    };
    let mut canvas = Canvas::new();
    let mut slab = |footprint, from, to, color: Rgba| {
        canvas.extrude(footprint, from, to, |surface| {
            Some(match surface {
                Surface::Top { .. } => shade(color, 118),
                Surface::Side { side, .. } => {
                    shade(color, if side == Side::Left { 100 } else { 76 })
                }
            })
        });
    };
    let steel = rgb(0x7c8694);
    // Posts, then from the bottom up each shelf and what stands on it.
    for end in [0.06, 0.9] {
        slab(part(end, end + 0.04), 0, 36, rgb(0x4c5666));
    }
    for (level, boxes) in [
        (4, [0.12, 0.38, 0.64]),
        (18, [0.16, 0.46, 0.66]),
        (32, [0.2, 0.44, 0.7]),
    ] {
        slab(part(0.06, 0.94), level, level + 2, steel);
        for (i, &at) in boxes.iter().enumerate() {
            if level < 32 || i == 1 {
                let color = [rgb(0xb88c58), rgb(0xc8a070), rgb(0x5c7c9c)][(i + level as usize) % 3];
                slab(part(at, at + 0.18), level + 2, level + 8, color);
            }
        }
    }
    canvas.finish()
}
