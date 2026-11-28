//! The inside of a server seen from above, with every slot where it sits.

mod art;
mod auto;
mod plan;

use opendc_data::Registry;
use opendc_data::defs::{Media, SlotKind};
use opendc_sim::server::{Design, Report, Slot, slot_count};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::words::{self, name_of, say};
use crate::strings::Strings;

pub use plan::{HEIGHT, Plan, chip, plan};

use art::{Shades, rgb};

const METAL: opendc_render::Rgba = rgb(0x6c7078);
const FAULT: opendc_render::Rgba = rgb(0xc83828);
const CHOSEN: opendc_render::Rgba = rgb(0xf8d848);

/// How a slot stands, which decides how it is drawn.
#[derive(Clone, Copy)]
struct State {
    fitted: bool,
    fault: bool,
    chosen: bool,
    hovered: bool,
}

impl State {
    fn edge(self) -> Option<opendc_render::Rgba> {
        if self.chosen {
            Some(CHOSEN)
        } else if self.hovered {
            Some(theme::TEXT_LIGHT)
        } else {
            None
        }
    }
}

struct Picture<'a> {
    registry: &'a Registry,
    strings: &'a Strings,
    design: &'a Design,
    report: &'a Report,
    chosen: Slot,
    shades: Shades,
    clicked: Option<Slot>,
}

impl Picture<'_> {
    /// Takes clicks and shows a tooltip for a slot covering `areas`, and
    /// reports how it stands.
    fn state(&mut self, pass: &mut Pass<'_>, slot: Slot, areas: &[Rect]) -> State {
        let part = self.design.part(slot);
        let fault = self.report.faults.iter().find(|f| f.slot == slot);
        let name = words::slot_name(self.strings, self.registry, self.design, slot);
        let held = part.map_or_else(
            || self.strings.get("ui.board.empty"),
            |id| name_of(self.registry, id).to_owned(),
        );
        let mut tip = format!("{name}: {held}");
        if let Some(fault) = fault {
            tip = format!("{tip}. {}", say(self.strings, &fault.reason));
        }
        let key = (slot.kind as u32) << 8 | u32::from(slot.index);
        let mut hovered = false;
        for &area in areas {
            let (over, clicked) = pass.region(WidgetId("board.slot", key), area, &tip);
            hovered |= over;
            if clicked {
                self.clicked = Some(slot);
            }
        }
        State {
            fitted: part.is_some(),
            fault: fault.is_some(),
            chosen: self.chosen == slot,
            hovered,
        }
    }

    /// The color of a fitted part, and of text on it.
    fn colors(&self, slot: Slot) -> (opendc_render::Rgba, opendc_render::Rgba) {
        let dark = theme::TEXT;
        match slot.kind {
            SlotKind::Cpu => (rgb(0xc4c8d0), dark),
            SlotKind::Cooler => (rgb(0xcc8c58), dark),
            SlotKind::Memory => (rgb(0x68d07c), dark),
            SlotKind::Card => (rgb(0x4c6ca4), theme::TEXT_LIGHT),
            SlotKind::LffBay | SlotKind::SffBay | SlotKind::U2Bay | SlotKind::M2Slot => {
                let drive = self
                    .design
                    .part(slot)
                    .and_then(|id| self.registry.drive.get(id));
                if drive.is_some_and(|d| d.spec.item.media == Media::Hdd) {
                    (rgb(0xa8b0c0), dark)
                } else {
                    (rgb(0x58c4b0), dark)
                }
            }
            SlotKind::Psu => (rgb(0xd4c494), dark),
        }
    }

    /// A rectangular slot, with a label if there is room for one.
    fn plain(&mut self, pass: &mut Pass<'_>, slot: Slot, rect: Rect, label: &str) {
        let state = self.state(pass, slot, &[rect]);
        let (face, text) = if state.fault {
            (FAULT, theme::TEXT_LIGHT)
        } else if state.fitted {
            self.colors(slot)
        } else {
            (self.shades.empty, self.shades.text)
        };
        let usual = if state.fitted {
            theme::OUTLINE
        } else {
            self.shades.line
        };
        pass.fill(rect, state.edge().unwrap_or(usual));
        let border = if state.chosen && rect.w > 4 && rect.h > 6 {
            2
        } else {
            1
        };
        pass.fill(rect.inset(border), face);
        if rect.h >= 8 {
            let label = pass.font().fit(label, rect.w - 4);
            let x = rect.x + (rect.w - pass.font().width(&label)) / 2;
            pass.text(x, rect.y + (rect.h - 7) / 2, &label, text);
        }
    }

    /// An expansion or M.2 slot, labelled with its part's name if all of it
    /// fits. A clipped name says little, and the tooltip has the whole one.
    fn fitted_or(&mut self, pass: &mut Pass<'_>, slot: Slot, rect: Rect, short: &str) {
        let name = self
            .design
            .part(slot)
            .map(|id| name_of(self.registry, id))
            .filter(|name| pass.font().width(name) <= rect.w - 4);
        let label = name.unwrap_or(short).to_owned();
        self.plain(pass, slot, rect, &label);
    }

    /// A memory slot: a thin bar with its latches at the ends. There is no
    /// room for an outline, so the whole bar shows how it stands.
    fn memory(&mut self, pass: &mut Pass<'_>, slot: Slot, rect: Rect) {
        let state = self.state(pass, slot, &[rect]);
        let bar = Rect::new(rect.x, rect.y, rect.w, (rect.h - 1).max(1));
        let face = if state.chosen {
            CHOSEN
        } else if state.fault {
            FAULT
        } else if state.hovered {
            theme::TEXT_LIGHT
        } else if state.fitted {
            self.colors(slot).0
        } else {
            self.shades.empty
        };
        pass.fill(bar, face);
        let latch = if state.fitted {
            theme::OUTLINE
        } else {
            self.shades.line
        };
        for x in [bar.x, bar.right() - 3] {
            pass.fill(Rect::new(x, bar.y, 3, bar.h), latch);
        }
    }

    /// The cooler is the square rim around its processor.
    fn cooler(&mut self, pass: &mut Pass<'_>, slot: Slot, square: Rect) {
        let hole = chip(square);
        let rim = hole.x - square.x;
        // Four strips, so the processor's own area is left alone.
        let strips = [
            Rect::new(square.x, square.y, square.w, rim),
            Rect::new(
                square.x,
                hole.bottom(),
                square.w,
                square.bottom() - hole.bottom(),
            ),
            Rect::new(square.x, hole.y, rim, hole.h),
            Rect::new(hole.right(), hole.y, square.right() - hole.right(), hole.h),
        ];
        let state = self.state(pass, slot, &strips);
        let face = if state.fault {
            FAULT
        } else if state.fitted {
            self.colors(slot).0
        } else {
            self.shades.empty
        };
        let usual = if state.fitted {
            theme::OUTLINE
        } else {
            self.shades.line
        };
        art::heatsink_rim(pass, square, hole, face, state.fitted && !state.fault);
        let width = if state.chosen { 2 } else { 1 };
        art::frame(pass, square, state.edge().unwrap_or(usual), width);
        if !state.fitted {
            let label = self.strings.get("ui.board.cooler");
            if pass.font().width(&label) <= square.w - 4 && rim >= 9 {
                let x = square.x + (square.w - pass.font().width(&label)) / 2;
                pass.text(x, square.y + (rim - 7) / 2 + 1, &label, self.shades.text);
            }
        }
    }

    fn processor(&mut self, pass: &mut Pass<'_>, slot: Slot, rect: Rect) {
        let state = self.state(pass, slot, &[rect]);
        // The socket's metal frame.
        pass.fill(rect, state.edge().unwrap_or(METAL));
        let width = if state.chosen { 2 } else { 1 };
        let inside = rect.inset(width);
        let text = if state.fault {
            pass.fill(inside, FAULT);
            theme::TEXT_LIGHT
        } else if state.fitted {
            art::lid(pass, inside, self.colors(slot).0);
            theme::TEXT
        } else {
            art::pins(pass, inside, self.shades.empty);
            theme::TEXT_LIGHT
        };
        let sockets = slot_count(self.registry, self.design, SlotKind::Cpu);
        let number = (u32::from(slot.index) + 1).to_string();
        let long = self.strings.with("ui.board.cpu", &number);
        // A lone processor needs no number, and on a small one only the number
        // may fit.
        let label = if sockets == 1 {
            self.strings.get("ui.board.chip")
        } else if pass.font().width(&long) <= rect.w - 6 {
            long
        } else {
            number
        };
        let w = pass.font().width(&label);
        let (x, y) = (rect.x + (rect.w - w) / 2, rect.y + (rect.h - 7) / 2);
        if !state.fitted && !state.fault {
            // Clear of the pins.
            pass.fill(Rect::new(x - 1, y - 1, w + 2, 9), self.shades.empty);
        }
        pass.text(x, y, &label, text);
    }

    fn slot(&mut self, pass: &mut Pass<'_>, slot: Slot, rect: Rect) {
        match slot.kind {
            SlotKind::Cpu => self.processor(pass, slot, rect),
            SlotKind::Cooler => self.cooler(pass, slot, rect),
            SlotKind::Memory => self.memory(pass, slot, rect),
            SlotKind::Card => {
                let wired = self
                    .registry
                    .motherboard
                    .get(&self.design.board)
                    .and_then(|b| b.spec.item.pcie_slots.get(usize::from(slot.index)));
                let lanes = wired.map_or(0, |w| w.lanes).to_string();
                let short = self.strings.with("ui.board.card", &lanes);
                self.fitted_or(pass, slot, rect, &short);
                art::contacts(pass, rect);
            }
            SlotKind::M2Slot => {
                let short = self.strings.get("ui.board.m2");
                self.fitted_or(pass, slot, rect, &short);
            }
            SlotKind::Psu => {
                let watts = self
                    .design
                    .part(slot)
                    .and_then(|id| self.registry.psu.get(id))
                    .map(|p| p.spec.item.watts.to_string());
                let label = match watts {
                    Some(watts) => self.strings.with("ui.board.watts", &watts),
                    None => {
                        let number = (u32::from(slot.index) + 1).to_string();
                        self.strings.with("ui.board.psu", &number)
                    }
                };
                self.plain(pass, slot, rect, &label);
            }
            SlotKind::LffBay | SlotKind::SffBay | SlotKind::U2Bay => {
                let key = match slot.kind {
                    SlotKind::LffBay => "ui.board.lff",
                    SlotKind::SffBay => "ui.board.sff",
                    _ => "ui.board.u2",
                };
                let label = self.strings.get(key);
                self.plain(pass, slot, rect, &label);
            }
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
    let plan: Plan = plan(registry, design, area)?;
    art::fans(pass, plan.fans);
    let shades = Shades::of(plan.color);
    art::board(pass, plan.board, &shades);
    if let Some(board) = registry.motherboard.get(&design.board) {
        for &(kind, rect) in &plan.details {
            art::detail(pass, kind, rect, &board.spec.item);
        }
    }
    let mut picture = Picture {
        registry,
        strings,
        design,
        report,
        chosen,
        shades,
        clicked: None,
    };
    // A processor is listed after its cooler, so it is drawn on top.
    for (slot, rect) in plan.slots {
        picture.slot(pass, slot, rect);
    }
    picture.clicked
}
