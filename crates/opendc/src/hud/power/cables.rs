//! The cables, for finding the ones that have failed and putting new ones in.
//! At the expert level nothing says which has failed: they have to be tested,
//! or changed to see.

use opendc_sim::plant::{Link, Task};
use opendc_sim::{Command, Complexity};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::super::column::Column;
use super::super::servers::{row_colors, tall_row};
use super::super::words::{duration, fill, name_of};
use super::super::{Action, Hud, World};
use crate::catalog::money;
use crate::gear::{end_label, label_of, wait_label};
use crate::strings::Strings;

const LIST_WIDTH: i32 = 392;
const ROW: i32 = 22;
const BUTTON: i32 = 16;
const LIST: WidgetId = WidgetId("power.cables", 0);

/// What is known of a cable, and whether that wants attention.
pub fn cable_state(strings: &Strings, world: &World<'_>, id: u32, link: &Link) -> (String, bool) {
    let (plant, game) = (world.game.plant(), world.game);
    let waiting = |task| {
        plant
            .waits_for(game.campus(), task)
            .map(|wait| wait_label(strings, wait))
    };
    if !link.installed {
        let text = waiting(Task::Cable(id)).unwrap_or_else(|| strings.get("ui.state.queued"));
        return (text, false);
    }
    if let Some(new) = plant.being_replaced_by(id) {
        let mut text = strings.get("ui.cables.changing");
        if let Some(wait) = waiting(Task::Recable(new)) {
            text = format!("{text}: {wait}");
        }
        return (text, false);
    }
    if plant.replacing_cable(id) {
        let mut text = strings.get("ui.cables.replacing");
        if let Some(wait) = waiting(Task::Replace(id)) {
            text = format!("{text}: {wait}");
        }
        return (text, true);
    }
    if plant.testing_cable(id) {
        return (strings.get("ui.cables.testing"), false);
    }
    if game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert {
        // Only a test tells.
        return match link.checked {
            Some(checked) => {
                let key = if checked.good {
                    "ui.cables.tested_good"
                } else {
                    "ui.cables.tested_bad"
                };
                let ago = duration(strings, game.tick().saturating_sub(checked.at).max(1));
                (strings.with(key, &ago), !checked.good)
            }
            None => (strings.get("ui.cables.untested"), false),
        };
    }
    match link.fault {
        Some(fault) if fault.flapping => (strings.get("ui.cables.dropping"), true),
        Some(_) => (strings.get("ui.cables.failed"), true),
        None => (strings.get("ui.cables.good"), false),
    }
}

impl Hud {
    pub(super) fn cables_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let expert = game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert;
        let about = self.power.cables_of.filter(|&g| plant.item(g).is_some());
        let mut cables: Vec<(u32, &Link)> = plant
            .links()
            .filter(|(_, l)| about.is_none_or(|g| l.a.gear() == Some(g) || l.b.gear() == Some(g)))
            .collect();
        // Those that want attention come first.
        cables.sort_by_key(|&(id, l)| (!cable_state(strings, world, id, l).1, id));

        let mut top = area.y;
        if let Some(gear) = about {
            let text = strings.with("ui.cables.of", &label_of(strings, game, gear));
            pass.text(area.x + 2, top + 5, &text, theme::HEADING);
            let rect = Rect::new(area.x + LIST_WIDTH - 90, top, 90, BUTTON);
            let text = strings.get("ui.cables.all");
            if pass.button(WidgetId("cables.all", 0), rect, &text, false, "") {
                self.power.cables_of = None;
            }
            top += BUTTON + 2;
        }
        let strings = &self.strings;
        if cables.is_empty() {
            let mut column = Column::new(Rect::new(area.x + 2, top + 2, area.w - 4, 40));
            column.text(pass, &strings.get("ui.cables.none"), theme::TEXT_SOFT);
            return;
        }
        let chosen = self
            .power
            .cable
            .and_then(|c| cables.iter().position(|x| x.0 == c))
            .unwrap_or(0);
        let list = Rect::new(area.x, top, LIST_WIDTH, area.bottom() - top);
        let ends = |link: &Link| {
            fill(
                strings,
                "ui.cables.ends",
                &[
                    &end_label(strings, game, link.a),
                    &end_label(strings, game, link.b),
                ],
            )
        };
        let clicked = pass.list(
            LIST,
            list,
            ROW,
            cables.len(),
            Some(chosen),
            |pass, i, row, _| {
                let (id, link) = cables[i];
                let (state, warn) = cable_state(strings, world, id, link);
                let mut colors = row_colors(i == chosen);
                if warn && i != chosen {
                    colors[1] = theme::WARNING;
                }
                let under = format!("{}: {state}", name_of(registry, &link.cable));
                tall_row(pass, row, colors, [&ends(link), ""], &under);
            },
        );
        let (id, link) = cables[clicked.unwrap_or(chosen)];
        self.power.cable = Some(id);

        let x = list.right() + 6;
        let mut column = Column::new(Rect::new(x, area.y, area.right() - x, area.h));
        column.text(pass, name_of(registry, &link.cable), theme::HEADING);
        let length = crate::locale::metres(link.length_m.into());
        column.text(pass, &length, theme::TEXT_SOFT);
        column.text(pass, &ends(link), theme::TEXT);
        let (state, warn) = cable_state(strings, world, id, link);
        let color = if warn { theme::WARNING } else { theme::TEXT };
        column.text(pass, &state, color);
        column.gap();
        let strings = &self.strings;
        let offer = |pass: &mut Pass<'_>,
                     column: &mut Column,
                     actions: &mut Vec<Action>,
                     key: &str,
                     widget: u32,
                     command: Command| {
            let quote = game.quote(registry, &command);
            let mut text = strings.get(key);
            if quote.cost > opendc_sim::Money::ZERO {
                text = fill(strings, "ui.upkeep.priced", &[&text, &money(quote.cost)]);
            }
            let tip = quote
                .error
                .map_or_else(String::new, |e| strings.get(e.key()));
            let id = WidgetId("cables.job", widget);
            if column.button(pass, id, &text, quote.error.is_none(), &tip) {
                actions.push(Action::Issue(command));
            }
        };
        if expert {
            let command = Command::TestCable { link: id };
            offer(pass, &mut column, actions, "ui.cables.test", 0, command);
        }
        let command = Command::ReplaceCable { link: id };
        offer(pass, &mut column, actions, "ui.cables.replace", 1, command);
        column.gap();
        let help = if expert {
            "ui.cables.help_expert"
        } else if game.level_of(opendc_sim::Skill::Cabling) == Complexity::Technician {
            "ui.cables.help_technician"
        } else {
            "ui.cables.help_engineer"
        };
        column.text(pass, &strings.get(help), theme::TEXT_SOFT);
    }
}
