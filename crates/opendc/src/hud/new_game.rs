//! Choosing how to begin.

use opendc_data::{Id, Registry};
use opendc_sim::Money;
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::catalog::money;

const STARTS: WidgetId = WidgetId("new_game.starts", 0);
const ROW: i32 = 52;
/// How often drives fail, in percent of what is true to life.
pub(super) const FAILURES: [(&str, u16); 3] = [("real", 100), ("often", 2500), ("never", 0)];

/// The region a new game is in unless the player picks another.
pub fn usual_region() -> Id {
    "base:region/na".parse().expect("a valid ID")
}

/// The ways to begin, those that need the least borrowing first.
pub fn starts(registry: &Registry) -> Vec<Id> {
    let mut found: Vec<_> = registry.start.iter().collect();
    found.sort_by_key(|(id, e)| (e.spec.loan, (*id).clone()));
    found.into_iter().map(|(id, _)| id.clone()).collect()
}

impl Hud {
    pub(super) fn new_game_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.new_game");
        let area = pass.window(Screen::NewGame.id(), &title, theme::TITLE_GREEN);
        let ids = starts(world.registry);

        let list = Rect::new(area.x, area.y, area.w, 2 * ROW + 2);
        let clicked = pass.list(STARTS, list, ROW, ids.len(), None, |pass, i, row, over| {
            let entry = &world.registry.start[&ids[i]];
            let face = if over { theme::FACE_HOVER } else { theme::FACE };
            pass.bevel(row, face, true);
            pass.text(row.x + 6, row.y + 5, &entry.name, theme::HEADING);
            let lines = pass.font().wrap(&entry.description, row.w - 12);
            for (line, text) in lines.iter().take(2).enumerate() {
                let y = row.y + 16 + line as i32 * 10;
                pass.text(row.x + 6, y, text, theme::TEXT);
            }
            let borrowed = Money::from_units(entry.spec.loan);
            let total = Money::from_units(entry.spec.cash).plus(borrowed);
            let funds = strings
                .get("ui.new_game.funds")
                .replacen("{}", &money(total), 1)
                .replacen("{}", &money(borrowed), 1);
            pass.text(row.x + 6, row.y + 39, &funds, theme::MONEY);
        });
        if let Some(index) = clicked {
            actions.push(Action::NewGame {
                start: ids[index].clone(),
                region: self.region.clone(),
                failures: FAILURES[self.failures].1,
            });
        }
        let strings = &self.strings;

        // The mains, which stay the same for the whole game.
        let mut y = list.bottom() + 4;
        let label = strings.get("ui.new_game.region");
        pass.text(area.x + 3, y + 3, &label, theme::TEXT);
        let mut x = area.x + 52;
        for (i, (id, entry)) in world.registry.region.iter().enumerate() {
            let rect = Rect::new(x, y, 92, 13);
            let on = *id == self.region;
            let widget = WidgetId("new_game.region", i as u32);
            if pass.button(widget, rect, &entry.name, on, &entry.description) {
                self.region = id.clone();
            }
            x += 94;
        }
        y += 16;
        if let Some(region) = world.registry.region.get(&self.region) {
            for line in pass
                .font()
                .wrap(&region.description, area.w - 6)
                .iter()
                .take(2)
            {
                pass.text(area.x + 3, y, line, theme::TEXT_SOFT);
                y += 10;
            }
        }
        y += 4;
        let label = strings.get("ui.new_game.failures");
        pass.text(area.x + 3, y + 3, &label, theme::TEXT);
        for (i, (key, _)) in FAILURES.into_iter().enumerate() {
            let rect = Rect::new(area.x + 82 + i as i32 * 78, y, 76, 13);
            let name = strings.get(&format!("ui.new_game.failures.{key}"));
            let tip = strings.get(&format!("ui.new_game.failures.{key}.help"));
            let id = WidgetId("new_game.failures", i as u32);
            if pass.button(id, rect, &name, self.failures == i, &tip) {
                self.failures = i;
            }
        }
        y += 17;
        let half = if self.demo {
            area.w - 6
        } else {
            (area.w - 8) / 2
        };
        let teach = strings.get("ui.new_game.tutorial");
        let tip = strings.get("ui.new_game.tutorial.help");
        let rect = Rect::new(area.x + 3, y, half, 14);
        if pass.button(WidgetId("new_game.tutorial", 0), rect, &teach, false, &tip)
            && let Some(start) = ids.first()
        {
            actions.push(Action::StartTutorial {
                start: start.clone(),
                region: self.region.clone(),
            });
        }
        if !self.demo {
            let load = strings.get("ui.new_game.load");
            let rect = Rect::new(area.x + 5 + half, y, half, 14);
            if pass.button(WidgetId("new_game.load", 0), rect, &load, false, "") {
                actions.push(Action::Open(Screen::Saves));
            }
        }
        y += 18;

        let mut notes = vec![(strings.get("ui.new_game.choose"), theme::TEXT)];
        if self.demo {
            let build = option_env!("OPENDC_BUILD").unwrap_or("local");
            let note = strings.with("ui.new_game.demo", build);
            notes.push((note, theme::TEXT_SOFT));
        }
        for (note, color) in notes {
            for line in pass.font().wrap(&note, area.w - 6) {
                pass.text(area.x + 3, y, &line, color);
                y += 10;
            }
        }
    }
}
