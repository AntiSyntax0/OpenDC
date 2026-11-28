//! Where everything in the picture of a server goes, in interface pixels. The
//! rear of the case is on the left, with the power supplies, and its drive
//! bays are at the front, on the right, behind a wall of fans.

use opendc_data::Registry;
use opendc_data::defs::{BoardLayout, DetailKind, SlotKind, board_size};
use opendc_sim::server::{Design, Slot, slot_count};
use opendc_ui::Rect;

use super::auto;

pub const HEIGHT: i32 = 200;
/// The title's share of the height, with the margin below the rest.
const TOP: i32 = 15;
const BOTTOM: i32 = 2;
const SUPPLY_WIDTH: i32 = 46;
/// The most room a board gets from rear to front.
const BOARD_ROOM: i32 = 198;
const FAN_WIDTH: i32 = 12;
/// Pixels to the millimetre. Boards share it, so they compare in size. One too
/// big for the room is drawn smaller.
const SCALE: f32 = 0.6;

#[derive(Clone, Debug)]
pub struct Plan {
    pub board: Rect,
    pub color: [u8; 3],
    pub details: Vec<(DetailKind, Rect)>,
    pub fans: Rect,
    /// What each slot covers. A processor sits in the middle of its cooler.
    pub slots: Vec<(Slot, Rect)>,
}

/// The processor's part of the square it shares with its cooler.
pub fn chip(cooler: Rect) -> Rect {
    cooler.inset((cooler.w / 5).max(5).min(cooler.w / 3))
}

pub fn plan(registry: &Registry, design: &Design, area: Rect) -> Option<Plan> {
    let board = &registry.motherboard.get(&design.board)?.spec.item;
    let arranged;
    let layout: &BoardLayout = match &board.layout {
        Some(layout) => layout,
        None => {
            arranged = auto::arrange(board);
            &arranged
        }
    };
    let inside = Rect::new(area.x + 4, area.y + TOP, area.w - 8, area.h - TOP - BOTTOM);
    let [depth, width] = layout.size.map(|side| f32::from(side.max(1)));
    let scale = SCALE
        .min(BOARD_ROOM as f32 / depth)
        .min(inside.h as f32 / width);
    let px = |mm: f32| (mm * scale).round() as i32;
    let left = inside.x + SUPPLY_WIDTH + 4;
    let drawn = Rect::new(left, inside.y, px(depth), px(width));
    // A rectangle on the board, from millimetres. Its far edges are rounded
    // like its near ones, so neighbors never run into each other.
    let place = |x: f32, y: f32, w: f32, h: f32| {
        let (x0, y0) = (px(x), px(y));
        Rect::new(
            drawn.x + x0,
            drawn.y + y0,
            (px(x + w) - x0).max(1),
            (px(y + h) - y0).max(1),
        )
    };
    let tenths = |t: i32| t as f32 / 10.0;

    let mut slots = Vec::new();
    let side = f32::from(layout.socket_mm);
    for (i, &[x, y]) in (0_u8..).zip(&layout.cpus) {
        let mut square = place(f32::from(x), f32::from(y), side, side);
        square.h = square.w;
        slots.push((Slot::new(SlotKind::Cooler, i), square));
        slots.push((Slot::new(SlotKind::Cpu, i), chip(square)));
    }
    // Memory slots are all as thick and as far apart as each other, so they
    // are laid out in whole pixels.
    let pitch = ((tenths(board_size::DIMM_PITCH) * scale + 0.05) as i32).max(2);
    let mut index = 0_u8;
    for bank in &layout.dimms {
        let [x, y] = bank.at.map(f32::from);
        let first = place(x, y, tenths(board_size::DIMM.0), 1.0);
        for i in 0..i32::from(bank.count) {
            let rect = Rect::new(first.x, first.y + pitch * i, first.w, pitch);
            slots.push((Slot::new(SlotKind::Memory, index), rect));
            index = index.saturating_add(1);
        }
    }
    let tall = tenths(board_size::PCIE_HEIGHT);
    for (i, (&[x, y], wired)) in (0_u8..).zip(layout.pcie.iter().zip(&board.pcie_slots)) {
        let long = tenths(board_size::pcie_length(wired.lanes));
        let rect = place(f32::from(x), f32::from(y), long, tall);
        slots.push((Slot::new(SlotKind::Card, i), rect));
    }
    let (long, tall) = (tenths(board_size::M2.0), tenths(board_size::M2.1));
    for (i, &[x, y]) in (0_u8..).zip(&layout.m2) {
        let rect = place(f32::from(x), f32::from(y), long, tall);
        slots.push((Slot::new(SlotKind::M2Slot, i), rect));
    }
    let details = layout
        .details
        .iter()
        .map(|detail| {
            let [x, y, w, h] = detail.area.map(f32::from);
            (detail.kind, place(x, y, w, h))
        })
        .collect();

    // Supplies are stacked in a rear corner, beside the board.
    let supplies = slot_count(registry, design, SlotKind::Psu);
    let share = (inside.h / i32::from(supplies.max(1))).min(32);
    for i in 0..supplies {
        let y = inside.y + share * i32::from(i);
        let rect = Rect::new(inside.x, y, SUPPLY_WIDTH, share - 2);
        slots.push((Slot::new(SlotKind::Psu, i), rect));
    }

    // The fans and bays stay put whatever the board's size.
    let fans = Rect::new(left + BOARD_ROOM + 4, inside.y, FAN_WIDTH, inside.h);
    let room = Rect::new(
        fans.right() + 4,
        inside.y,
        inside.right() - fans.right() - 4,
        inside.h,
    );
    let bays: Vec<Slot> = [SlotKind::LffBay, SlotKind::SffBay, SlotKind::U2Bay]
        .into_iter()
        .flat_map(|kind| (0..slot_count(registry, design, kind)).map(move |i| Slot::new(kind, i)))
        .collect();
    let count = bays.len() as i32;
    let columns: i32 = match count {
        ..=8 => 1,
        9..=20 => 2,
        _ => 3,
    };
    let rows = ((count + columns - 1) / columns).max(1);
    let (wide, high) = (room.w / columns, (room.h / rows).min(18));
    for (i, slot) in (0..).zip(bays) {
        // Down each column in turn.
        let (column, row) = (i / rows, i % rows);
        let rect = Rect::new(
            room.x + wide * column,
            room.y + high * row,
            wide - 2,
            high - 1,
        );
        slots.push((slot, rect));
    }

    Some(Plan {
        board: drawn,
        color: layout.rgb().unwrap_or([0x2c, 0x54, 0x38]),
        details,
        fans,
        slots,
    })
}
