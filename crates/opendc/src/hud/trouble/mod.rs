//! What is wrong and why: the Problems window, which lists everything that
//! wants attention, and the "Why?" window, which follows the chain that one
//! piece of equipment depends on and shows where it breaks.

mod chain;
mod find;

pub use chain::{Mark, chain};
pub use find::{Goto, Level, find, has_router};

use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::servers::{row_colors, tall_row};
use super::{Action, Hud, Screen, World, text_area, wrapped};
use crate::gear::{label, model};
use opendc_sim::plant::{Kind, Place};

const LIST: WidgetId = WidgetId("problems.list", 0);
const CHAIN: WidgetId = WidgetId("why.chain", 0);
const ROW: i32 = 24;
const BUTTON: i32 = 16;

#[derive(Default)]
pub struct TroubleState {
    /// The problem picked in the list, by what it says, so that it stays
    /// picked as others come and go.
    picked: Option<(String, String)>,
    /// The equipment the "Why?" window is about.
    pub why: Option<u32>,
}

impl Hud {
    /// Sets what the "Why?" window is about.
    pub fn preset_why(&mut self, gear: u32) {
        self.trouble.why = Some(gear);
    }

    /// Opens the "Why?" window about a piece of equipment.
    pub(super) fn ask_why(&mut self, gear: u32, actions: &mut Vec<Action>) {
        self.trouble.why = Some(gear);
        actions.push(Action::Open(Screen::Why));
    }

    /// Opens whatever shows the thing in question, and turns the view to it.
    pub(super) fn go_to(&mut self, world: &World<'_>, goto: Goto, actions: &mut Vec<Action>) {
        let plant = world.game.plant();
        match goto {
            Goto::Gear(id) => {
                let Some(gear) = plant.item(id) else {
                    return;
                };
                if let Some(tile) = plant.tile_of(id) {
                    actions.push(Action::LookAt(tile));
                }
                match gear.place {
                    _ if matches!(gear.kind, Kind::Cooler(_)) => {
                        self.cooling.show_unit(id);
                        actions.push(Action::Open(Screen::Cooling));
                    }
                    Place::Store => actions.push(Action::Open(Screen::Inventory)),
                    Place::Wall { .. } => {
                        self.power.show_panel(id);
                        actions.push(Action::Open(Screen::Power));
                    }
                    // Only fans and units stand on roofs, and they are
                    // seen to above.
                    Place::Roof { .. } => {}
                    Place::Floor { .. } | Place::Yard { .. }
                        if matches!(gear.kind, Kind::Unit(_)) =>
                    {
                        self.power.show_unit(id);
                        actions.push(Action::Open(Screen::Power));
                    }
                    Place::Floor { .. } | Place::Yard { .. } => {
                        self.show_rack(id);
                        actions.push(Action::Open(Screen::Rack));
                    }
                    Place::Rack { rack, .. } | Place::Side { rack, .. } => {
                        self.show_rack(rack);
                        self.racks.select_gear(id);
                        actions.push(Action::Open(Screen::Rack));
                    }
                }
            }
            Goto::Circuit(link) => {
                self.power.show_circuit(link);
                actions.push(Action::Open(Screen::Power));
            }
            Goto::Care(gear) => {
                let cools = world
                    .game
                    .plant()
                    .item(gear)
                    .and_then(|g| opendc_sim::plant::Plant::care_sort(world.registry, g))
                    .is_some_and(super::power::is_cooling);
                if cools {
                    self.cooling.show_upkeep(gear);
                    actions.push(Action::Open(Screen::Cooling));
                } else {
                    self.power.show_care(gear);
                    actions.push(Action::Open(Screen::Power));
                }
            }
            Goto::Cables(gear, cable) => {
                self.power.show_cables(Some(gear), cable);
                actions.push(Action::Open(Screen::Power));
            }
            Goto::Business(tab) => {
                let screen = self.business.show(tab);
                actions.push(Action::Open(screen));
            }
            Goto::Window(screen) => actions.push(Action::Open(screen)),
            Goto::Moves => {
                self.show_moves();
                actions.push(Action::Open(Screen::Blueprints));
            }
            Goto::Drives(gear) => {
                self.drives.show(Some(gear));
                actions.push(Action::Open(Screen::Drives));
            }
        }
    }

    pub(super) fn problems_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.problems");
        let area = pass.window(Screen::Problems.id(), &title, theme::TITLE_BROWN);
        let problems = find(world, &self.strings);
        if problems.is_empty() {
            let mut rows = Vec::new();
            let text = self.strings.get("ui.problems.none");
            wrapped(pass, area, &text, theme::MONEY, &mut rows);
            text_area(pass, LIST, area, &rows);
            return;
        }
        let selected = problems.iter().position(|p| {
            self.trouble
                .picked
                .as_ref()
                .is_some_and(|(subject, text)| p.subject == *subject && p.text == *text)
        });
        let selected = selected.unwrap_or(0);
        let list = Rect::new(area.x, area.y, area.w, area.h - BUTTON - 3);
        let strings = &self.strings;
        let clicked = pass.list(
            LIST,
            list,
            ROW,
            problems.len(),
            Some(selected),
            |pass, i, row, picked| {
                let problem = &problems[i];
                let mut colors = row_colors(picked);
                if !picked && problem.level == Level::Broken {
                    colors[0] = theme::WARNING;
                }
                let level = strings.get(problem.level.key());
                tall_row(pass, row, colors, [&problem.subject, &level], &problem.text);
            },
        );
        if let Some(i) = clicked {
            let problem = &problems[i];
            self.trouble.picked = Some((problem.subject.clone(), problem.text.clone()));
        }
        let problem = &problems[clicked.unwrap_or(selected)];
        let y = area.bottom() - BUTTON;
        let rect = Rect::new(area.right() - 110, y, 110, BUTTON);
        let text = self.strings.get("ui.problems.show");
        let goto = problem.goto;
        if pass.button(WidgetId("problems.show", 0), rect, &text, false, "") {
            self.go_to(world, goto, actions);
        }
        if let Some(gear) = problem.gear {
            let rect = Rect::new(rect.x - 113, y, 110, BUTTON);
            let text = self.strings.get("ui.why.button");
            let tip = self.strings.get("ui.why.tip");
            if pass.button(WidgetId("problems.why", 0), rect, &text, false, &tip) {
                self.ask_why(gear, actions);
            }
        }
        let count = self
            .strings
            .with("ui.problems.count", &problems.len().to_string());
        pass.text(area.x + 2, y + 4, &count, theme::TEXT_SOFT);
    }

    pub(super) fn why_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.why");
        let area = pass.window(Screen::Why.id(), &title, theme::TITLE_BROWN);
        let plant = world.game.plant();
        let about = self.trouble.why.filter(|&id| plant.item(id).is_some());
        let Some((id, gear)) = about.and_then(|id| Some((id, plant.item(id)?))) else {
            let mut rows = Vec::new();
            let text = self.strings.get("ui.why.nothing");
            wrapped(pass, area, &text, theme::TEXT_SOFT, &mut rows);
            text_area(pass, CHAIN, area, &rows);
            return;
        };
        let heading = format!(
            "{}  {}",
            label(&self.strings, gear),
            model(world.registry, gear)
        );
        let heading = pass.font().fit(&heading, area.w - 116);
        pass.text(area.x + 2, area.y + 4, &heading, theme::HEADING);
        let rect = Rect::new(area.right() - 110, area.y, 110, BUTTON);
        let text = self.strings.get("ui.problems.show");
        if pass.button(WidgetId("why.show", 0), rect, &text, false, "") {
            self.go_to(world, Goto::Gear(id), actions);
        }
        let below = Rect::new(area.x, area.y + BUTTON + 3, area.w, area.h - BUTTON - 3);
        let mut rows = Vec::new();
        for step in chain(world, &self.strings, id) {
            let (color, mark) = match step.mark {
                Mark::Heading => (theme::HEADING, None),
                Mark::Good => (theme::TEXT, Some("ui.why.mark.good")),
                Mark::Bad => (theme::WARNING, Some("ui.why.mark.bad")),
                Mark::Note => (theme::TEXT_SOFT, Some("ui.why.mark.note")),
            };
            let line = match mark {
                Some(key) => format!("{} {}", self.strings.get(key), step.text),
                None => step.text,
            };
            if step.mark == Mark::Heading && !rows.is_empty() {
                rows.push((String::new(), color));
            }
            wrapped(pass, below, &line, color, &mut rows);
        }
        if let Some(term) = super::glossary::linked_area(pass, CHAIN, below, &rows) {
            self.open_glossary(&term, actions);
        }
    }
}
