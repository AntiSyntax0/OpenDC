//! The pixel art of a server's insides.

use opendc_data::defs::{DetailKind, Motherboard, PortType};
use opendc_render::Rgba;
use opendc_ui::{Pass, Rect, theme};

pub const fn rgb(hex: u32) -> Rgba {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

const METAL: Rgba = rgb(0x6c7078);
const METAL_DARK: Rgba = rgb(0x44484e);
const SILVER: Rgba = rgb(0xa4a8b0);
const SILVER_LIGHT: Rgba = rgb(0xd0d4dc);
const BLACK: Rgba = rgb(0x18181c);
const PLASTIC: Rgba = rgb(0x2c2c34);
const CREAM: Rgba = rgb(0xd8d0b8);
const GOLD: Rgba = rgb(0xd0a848);
const SUBSTRATE: Rgba = rgb(0x3c7048);

/// `percent` of the way from one color to another.
fn mix(from: Rgba, to: Rgba, percent: u16) -> Rgba {
    let channel = |i: usize| {
        let (a, b) = (u16::from(from[i]), u16::from(to[i]));
        ((a * (100 - percent) + b * percent) / 100) as u8
    };
    [channel(0), channel(1), channel(2), 255]
}

/// The colors that go with a board's.
#[derive(Clone, Copy)]
pub struct Shades {
    pub board: Rgba,
    /// Inside an empty slot.
    pub empty: Rgba,
    /// The outline of an empty slot.
    pub line: Rgba,
    pub text: Rgba,
}

impl Shades {
    pub fn of([r, g, b]: [u8; 3]) -> Self {
        let board = [r, g, b, 255];
        let white = rgb(0xffffff);
        Self {
            board,
            empty: mix(board, BLACK, 45),
            line: mix(board, white, 38),
            text: mix(board, white, 72),
        }
    }
}

/// An outline just inside a rectangle.
pub fn frame(pass: &mut Pass<'_>, rect: Rect, color: Rgba, width: i32) {
    let Rect { x, y, w, h } = rect;
    pass.fill(Rect::new(x, y, w, width), color);
    pass.fill(Rect::new(x, y + h - width, w, width), color);
    pass.fill(Rect::new(x, y, width, h), color);
    pass.fill(Rect::new(x + w - width, y, width, h), color);
}

pub fn board(pass: &mut Pass<'_>, rect: Rect, shades: &Shades) {
    pass.fill(rect, shades.board);
    frame(pass, rect, mix(shades.board, BLACK, 35), 1);
    // Mounting holes.
    for x in [rect.x + 2, rect.right() - 5] {
        for y in [rect.y + 2, rect.bottom() - 5] {
            pass.fill(Rect::new(x, y, 3, 3), SILVER);
            pass.fill(Rect::new(x + 1, y + 1, 1, 1), BLACK);
        }
    }
}

/// A wall of fans between the board and the drives.
pub fn fans(pass: &mut Pass<'_>, area: Rect) {
    let count = (area.h / 30).max(1);
    let each = area.h / count;
    for i in 0..count {
        let fan = Rect::new(area.x, area.y + each * i, area.w, each - 2);
        pass.fill(fan, METAL_DARK);
        // Blades seen edge on, through the guard.
        let mut y = fan.y + 3;
        while y + 2 < fan.bottom() - 1 {
            pass.fill(Rect::new(fan.x + 2, y, fan.w - 4, 2), METAL);
            y += 5;
        }
        let hub = Rect::new(fan.x + 4, fan.y + fan.h / 2 - 3, fan.w - 8, 6);
        pass.fill(hub, BLACK);
    }
}

/// The finned square around a processor. `hole` is left for the processor.
pub fn heatsink_rim(pass: &mut Pass<'_>, square: Rect, hole: Rect, face: Rgba, fins: bool) {
    pass.fill(square, face);
    if fins {
        let (dark, light) = (mix(face, BLACK, 40), mix(face, rgb(0xffffff), 35));
        let mut x = square.x + 2;
        while x + 2 < square.right() - 1 {
            pass.fill(Rect::new(x, square.y + 1, 1, square.h - 2), light);
            pass.fill(Rect::new(x + 1, square.y + 1, 1, square.h - 2), dark);
            x += 3;
        }
        // The plate around the processor.
        frame(pass, hole.inset(-2), mix(face, BLACK, 25), 2);
    }
    // Screws at the corners.
    for x in [square.x + 2, square.right() - 6] {
        for y in [square.y + 2, square.bottom() - 6] {
            pass.fill(Rect::new(x, y, 4, 4), SILVER);
            pass.fill(Rect::new(x + 1, y + 1, 2, 2), METAL_DARK);
        }
    }
}

/// A processor's metal lid on its green carrier.
pub fn lid(pass: &mut Pass<'_>, rect: Rect, face: Rgba) {
    pass.fill(rect, SUBSTRATE);
    let top = rect.inset(2);
    pass.fill(top, face);
    pass.fill(Rect::new(top.x, top.y, top.w, 1), SILVER_LIGHT);
    pass.fill(Rect::new(top.x, top.bottom() - 1, top.w, 1), SILVER);
    // The mark that shows which way round it goes.
    pass.fill(Rect::new(rect.x, rect.bottom() - 2, 2, 2), GOLD);
}

/// An empty socket's field of contacts.
pub fn pins(pass: &mut Pass<'_>, rect: Rect, face: Rgba) {
    pass.fill(rect, face);
    let dot = mix(face, GOLD, 55);
    let mut y = rect.y + 2;
    while y < rect.bottom() - 2 {
        let mut x = rect.x + 2;
        while x < rect.right() - 2 {
            pass.fill(Rect::new(x, y, 1, 1), dot);
            x += 3;
        }
        y += 3;
    }
}

/// The key notch of an expansion slot.
pub fn contacts(pass: &mut Pass<'_>, slot: Rect) {
    if slot.w >= 44 {
        pass.fill(
            Rect::new(slot.x + 9, slot.bottom() - 2, 2, 2),
            theme::OUTLINE,
        );
    }
}

/// Small connectors in rows filling an area, longways.
fn connectors(pass: &mut Pass<'_>, area: Rect, count: u8, face: Rgba, tongue: Rgba) {
    let count = i32::from(count);
    if count == 0 {
        return;
    }
    let upright = area.h > area.w;
    let (long, short) = if upright {
        (area.h, area.w)
    } else {
        (area.w, area.h)
    };
    // Two rows once one would make them too thin to see.
    let rows = if long / count < 6 && short >= 8 { 2 } else { 1 };
    let in_row = (count + rows - 1) / rows;
    let (step, across) = ((long / in_row).max(2), short / rows);
    for i in 0..count {
        let (along, row) = (i / rows, i % rows);
        let rect = if upright {
            Rect::new(
                area.x + across * row,
                area.y + step * along,
                across - 1,
                step - 1,
            )
        } else {
            Rect::new(
                area.x + step * along,
                area.y + across * row,
                step - 1,
                across - 1,
            )
        };
        pass.fill(rect, face);
        if rect.w > 2 && rect.h > 2 {
            pass.fill(rect.inset(1), tongue);
        }
    }
}

/// The ports along the rear edge: the board's network ports, then the rest.
fn rear_ports(pass: &mut Pass<'_>, area: Rect, board: &Motherboard) {
    let network = board
        .onboard_nics
        .iter()
        .flat_map(|group| (0..group.count.min(8)).map(move |_| Some(group.port)));
    let ports: Vec<Option<PortType>> = network.chain([None, None]).take(10).collect();
    let step = (area.h / ports.len() as i32).min(14);
    for (i, port) in (0..).zip(ports) {
        let rect = Rect::new(area.x, area.y + step * i, area.w, step - 2);
        match port {
            Some(PortType::Rj45) => {
                pass.fill(rect, SILVER);
                pass.fill(rect.inset(2), BLACK);
                // Its two lights.
                pass.fill(Rect::new(rect.right() - 2, rect.y, 2, 2), rgb(0x68d07c));
                pass.fill(Rect::new(rect.right() - 2, rect.bottom() - 2, 2, 2), GOLD);
            }
            Some(_) => {
                // An optical or copper module's long cage.
                pass.fill(rect, SILVER_LIGHT);
                pass.fill(
                    Rect::new(rect.x, rect.y + 2, rect.w - 3, rect.h - 4),
                    METAL_DARK,
                );
            }
            None => {
                let small = Rect::new(rect.x, rect.y + 1, rect.w - 4, rect.h - 2);
                pass.fill(small, SILVER);
                pass.fill(small.inset(1), rgb(0x3858a8));
            }
        }
    }
}

pub fn detail(pass: &mut Pass<'_>, kind: DetailKind, area: Rect, board: &Motherboard) {
    match kind {
        DetailKind::Io => rear_ports(pass, area, board),
        DetailKind::Heatsink => {
            pass.fill(area, METAL_DARK);
            let mut x = area.x + 2;
            while x + 2 < area.right() {
                pass.fill(Rect::new(x, area.y + 1, 2, area.h - 2), SILVER);
                x += 4;
            }
        }
        DetailKind::Vrm => {
            pass.fill(area, PLASTIC);
            let mut y = area.y + 1;
            while y + 2 < area.bottom() {
                pass.fill(Rect::new(area.x + 1, y, area.w - 2, 2), METAL);
                y += 3;
            }
        }
        DetailKind::Chip => {
            // Legs showing around a black package.
            let mut at = 1;
            while at < area.w - 1 {
                pass.fill(Rect::new(area.x + at, area.y, 1, area.h), SILVER);
                at += 2;
            }
            let body = Rect::new(area.x, area.y + 1, area.w, area.h - 2);
            pass.fill(body.inset(1), BLACK);
            pass.fill(Rect::new(area.x + 2, area.y + 3, 2, 2), METAL);
        }
        DetailKind::Sata => connectors(pass, area, board.sata_ports, PLASTIC, rgb(0xb85830)),
        DetailKind::U2 => connectors(pass, area, board.u2_ports, SILVER, PLASTIC),
        DetailKind::Power => {
            pass.fill(area, CREAM);
            let mut y = area.y + 1;
            while y + 2 < area.bottom() {
                let mut x = area.x + 1;
                while x + 2 < area.right() {
                    pass.fill(Rect::new(x, y, 2, 2), PLASTIC);
                    x += 3;
                }
                y += 3;
            }
        }
        DetailKind::Battery => {
            // A coin cell, with its corners cut to look round.
            pass.fill(Rect::new(area.x + 2, area.y, area.w - 4, area.h), SILVER);
            pass.fill(Rect::new(area.x, area.y + 2, area.w, area.h - 4), SILVER);
            pass.fill(area.inset(2), SILVER_LIGHT);
        }
        DetailKind::Header => {
            let mut x = area.x;
            while x + 2 <= area.right() {
                pass.fill(Rect::new(x, area.y, 2, area.h), PLASTIC);
                pass.fill(Rect::new(x, area.y + 1, 1, 1), GOLD);
                x += 3;
            }
        }
    }
}
