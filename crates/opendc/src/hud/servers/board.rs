//! The inside of a server seen from above, with every slot where it sits. The
//! front of the case, with its drive bays, is at the bottom.

use opendc_data::Registry;
use opendc_data::defs::{Media, SlotKind};
use opendc_render::Rgba;
use opendc_sim::server::{Design, Report, Slot, cpu_of_dimm, slot_count};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::words::{self, fill, name_of, say};
use crate::strings::Strings;

pub const HEIGHT: i32 = 190;

const fn rgb(hex: u32) -> Rgba {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

const METAL: Rgba = rgb(0x6c7078);
const METAL_DARK: Rgba = rgb(0x44484e);
const PCB: Rgba = rgb(0x2c5438);
const EMPTY: Rgba = rgb(0x1c3424);
const EMPTY_EDGE: Rgba = rgb(0x6c9c78);
const EMPTY_TEXT: Rgba = rgb(0xb4d4bc);
const FAULT: Rgba = rgb(0xc83828);
const CHOSEN: Rgba = rgb(0xf8d848);

/// The color of a fitted part, and of text on it.
fn colors(registry: &Registry, design: &Design, slot: Slot) -> (Rgba, Rgba) {
    let dark = theme::TEXT;
    let light = theme::TEXT_LIGHT;
    match slot.kind {
        SlotKind::Cpu => (rgb(0xc4c8d0), dark),
        SlotKind::Cooler => (rgb(0xcc8c58), dark),
        SlotKind::Memory => (rgb(0x68bc74), dark),
        SlotKind::Card => (rgb(0x4c6ca4), light),
        SlotKind::LffBay | SlotKind::SffBay | SlotKind::U2Bay | SlotKind::M2Slot => {
            let drive = design.part(slot).and_then(|id| registry.drive.get(id));
            if drive.is_some_and(|d| d.spec.item.media == Media::Hdd) {
                (rgb(0xa8b0c0), dark)
            } else {
                (rgb(0x58c4b0), dark)
            }
        }
        SlotKind::Psu => (rgb(0xd4c494), dark),
    }
}

struct Board<'a> {
    registry: &'a Registry,
    strings: &'a Strings,
    design: &'a Design,
    report: &'a Report,
    chosen: Slot,
    clicked: Option<Slot>,
}

impl Board<'_> {
    /// Draws one slot. Its label goes on it if there is room.
    fn slot(&mut self, pass: &mut Pass<'_>, slot: Slot, rect: Rect, label: &str) {
        let part = self.design.part(slot);
        let fault = self.report.faults.iter().find(|f| f.slot == slot);
        let mut tip = words::slot_name(self.strings, self.registry, self.design, slot);
        let held = part.map_or_else(
            || self.strings.get("ui.board.empty"),
            |id| name_of(self.registry, id).to_owned(),
        );
        tip = format!("{tip}: {held}");
        if let Some(fault) = fault {
            tip = format!("{tip}. {}", say(self.strings, &fault.reason));
        }
        let key = (slot.kind as u32) << 8 | u32::from(slot.index);
        let (hovered, clicked) = pass.region(WidgetId("board.slot", key), rect, &tip);
        if clicked {
            self.clicked = Some(slot);
        }
        let (face, text) = match (fault, part) {
            (Some(_), _) => (FAULT, theme::TEXT_LIGHT),
            (None, Some(_)) => colors(self.registry, self.design, slot),
            (None, None) => (EMPTY, EMPTY_TEXT),
        };
        let edge = if self.chosen == slot {
            CHOSEN
        } else if hovered {
            theme::TEXT_LIGHT
        } else if part.is_some() {
            theme::OUTLINE
        } else {
            EMPTY_EDGE
        };
        pass.fill(rect, edge);
        let border = if self.chosen == slot && rect.w > 4 {
            2
        } else {
            1
        };
        pass.fill(rect.inset(border), face);
        if rect.h >= 8 && pass.font().width(label) <= rect.w - 2 {
            let x = rect.x + (rect.w - pass.font().width(label)) / 2;
            pass.text(x, rect.y + (rect.h - 7) / 2, label, text);
        }
    }

    /// The label of a slot wide enough for a part's name.
    fn named(&self, pass: &Pass<'_>, slot: Slot, empty: &str, width: i32) -> String {
        let text = self
            .design
            .part(slot)
            .map_or(empty, |id| name_of(self.registry, id));
        pass.font().fit(text, width - 4)
    }

    fn processors(&mut self, pass: &mut Pass<'_>, area: Rect) {
        let Some(board) = self.registry.motherboard.get(&self.design.board) else {
            return;
        };
        let board = &board.spec.item;
        let sockets = i32::from(board.cpu_sockets.max(1));
        let share = area.w / sockets;
        // As wide as leaves the memory slots room to be clicked.
        let beside = i32::from(board.dimm_slots) / sockets * 6;
        let socket_width = (share - beside - 14).clamp(60, 150);
        for socket in 0..board.cpu_sockets {
            let dimms: Vec<u8> = (0..board.dimm_slots)
                .filter(|&i| cpu_of_dimm(board, i) == socket)
                .collect();
            let count = dimms.len() as i32;
            let pitch = ((share - socket_width - 14) / count.max(1)).clamp(3, 10);
            let before = (count + 1) / 2;
            let width = socket_width + count * pitch + 8;
            let left = area.x + share * i32::from(socket) + (share - width) / 2;
            let middle = left + before * pitch + 4;
            for (place, &index) in dimms.iter().enumerate() {
                let place = place as i32;
                let x = if place < before {
                    left + place * pitch
                } else {
                    middle + socket_width + 4 + (place - before) * pitch
                };
                let rect = Rect::new(x, area.y, pitch - 1, area.h);
                self.slot(pass, Slot::new(SlotKind::Memory, index), rect, "");
            }
            let number = (u32::from(socket) + 1).to_string();
            let cpu = Slot::new(SlotKind::Cpu, socket);
            let empty = self.strings.with("ui.board.cpu", &number);
            let label = self.named(pass, cpu, &empty, socket_width);
            let rect = Rect::new(middle, area.y, socket_width, area.h * 3 / 5);
            self.slot(pass, cpu, rect, &label);
            let cooler = Slot::new(SlotKind::Cooler, socket);
            let empty = self.strings.get("ui.board.cooler");
            let label = self.named(pass, cooler, &empty, socket_width);
            let below = Rect::new(middle, rect.bottom() + 2, socket_width, area.h - rect.h - 2);
            self.slot(pass, cooler, below, &label);
        }
    }

    fn cards(&mut self, pass: &mut Pass<'_>, area: Rect) {
        let Some(board) = self.registry.motherboard.get(&self.design.board) else {
            return;
        };
        let slots = &board.spec.item.pcie_slots;
        let pitch = (area.h / (slots.len() as i32).max(1)).clamp(3, 10);
        for (index, wired) in (0_u8..).zip(slots) {
            // Longer for more lanes, like the sockets themselves.
            let width = (area.w * (16 + i32::from(wired.lanes.min(16))) / 32).max(40);
            let rect = Rect::new(area.x, area.y + pitch * i32::from(index), width, pitch - 1);
            let slot = Slot::new(SlotKind::Card, index);
            let (lanes, generation) = (wired.lanes.to_string(), wired.generation.to_string());
            let empty = fill(self.strings, "ui.board.card", &[&lanes, &generation]);
            let label = self.named(pass, slot, &empty, width);
            self.slot(pass, slot, rect, &label);
        }
    }

    fn sockets_and_supplies(&mut self, pass: &mut Pass<'_>, area: Rect) {
        let m2 = slot_count(self.registry, self.design, SlotKind::M2Slot);
        let pitch = (24 / i32::from(m2.max(1))).clamp(3, 12);
        for index in 0..m2 {
            let slot = Slot::new(SlotKind::M2Slot, index);
            let rect = Rect::new(area.x, area.y + pitch * i32::from(index), area.w, pitch - 1);
            let empty = self.strings.get("ui.board.m2");
            let label = self.named(pass, slot, &empty, area.w);
            self.slot(pass, slot, rect, &label);
        }
        let supplies = slot_count(self.registry, self.design, SlotKind::Psu);
        let rows = i32::from(supplies.div_ceil(2).max(1));
        let top = area.y + 28;
        let height = ((area.bottom() - top) / rows).min(24);
        let width = area.w / 2;
        for index in 0..supplies {
            let slot = Slot::new(SlotKind::Psu, index);
            let rect = Rect::new(
                area.x + width * i32::from(index % 2),
                top + height * i32::from(index / 2),
                width - 2,
                height - 2,
            );
            let watts = self
                .design
                .part(slot)
                .and_then(|id| self.registry.psu.get(id))
                .map(|p| p.spec.item.watts.to_string());
            let label = match watts {
                Some(watts) => self.strings.with("ui.board.watts", &watts),
                None => {
                    let number = (u32::from(index) + 1).to_string();
                    self.strings.with("ui.board.psu", &number)
                }
            };
            self.slot(pass, slot, rect, &label);
        }
    }

    fn bays(&mut self, pass: &mut Pass<'_>, area: Rect) {
        let slots: Vec<(Slot, &str)> = [
            (SlotKind::LffBay, "ui.board.lff"),
            (SlotKind::SffBay, "ui.board.sff"),
            (SlotKind::U2Bay, "ui.board.u2"),
        ]
        .into_iter()
        .flat_map(|(kind, key)| {
            let count = slot_count(self.registry, self.design, kind);
            (0..count).map(move |i| (Slot::new(kind, i), key))
        })
        .collect();
        let per_row = (slots.len() as i32 + 1).max(38) / 2;
        let width = (area.w / per_row).max(3);
        for (place, (slot, key)) in (0..).zip(slots) {
            let rect = Rect::new(
                area.x + width * (place % per_row),
                area.y + 12 * (place / per_row),
                width - 1,
                11,
            );
            let label = self.strings.get(key);
            self.slot(pass, slot, rect, &label);
        }
    }
}

/// Draws the server in `area` and returns the slot that was clicked.
pub fn draw(
    pass: &mut Pass<'_>,
    registry: &Registry,
    strings: &Strings,
    area: Rect,
    design: &Design,
    report: &Report,
    chosen: Slot,
) -> Option<Slot> {
    pass.fill(area, theme::OUTLINE);
    pass.fill(area.inset(1), METAL);
    let title = format!(
        "{}, {}",
        name_of(registry, &design.chassis),
        name_of(registry, &design.board)
    );
    let title = pass.font().fit(&title, area.w - 12);
    pass.text_shadowed(area.x + 6, area.y + 4, &title, theme::TEXT_LIGHT);
    // A row of fans between the drives and the board.
    let fan = (area.w - 12) / 8;
    for i in 0..8 {
        let rect = Rect::new(area.x + 6 + fan * i, area.y + 147, fan - 4, 9);
        pass.fill(rect, METAL_DARK);
        for blade in 0..(rect.w - 4) / 5 {
            pass.fill(Rect::new(rect.x + 3 + 5 * blade, rect.y + 2, 2, 5), METAL);
        }
    }
    pass.fill(Rect::new(area.x + 4, area.y + 14, area.w - 8, 130), PCB);

    let mut board = Board {
        registry,
        strings,
        design,
        report,
        chosen,
        clicked: None,
    };
    let inside = area.w - 16;
    board.processors(pass, Rect::new(area.x + 8, area.y + 17, inside, 48));
    board.cards(pass, Rect::new(area.x + 8, area.y + 69, 240, 73));
    let right = Rect::new(area.x + 256, area.y + 69, area.w - 264, 73);
    board.sockets_and_supplies(pass, right);
    board.bays(pass, Rect::new(area.x + 8, area.y + 161, inside, 24));
    board.clicked
}
