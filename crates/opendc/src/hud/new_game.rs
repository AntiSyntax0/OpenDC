//! Choosing how to begin.

use opendc_data::{Id, Registry};
use opendc_sim::Money;
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::catalog::money;

const STARTS: WidgetId = WidgetId("new_game.starts", 0);
const ROW: i32 = 52;

/// The ways to begin, those that need the least borrowing first.
pub fn starts(registry: &Registry) -> Vec<Id> {
    let mut found: Vec<_> = registry.start.iter().collect();
    found.sort_by_key(|(id, e)| (e.spec.loan, (*id).clone()));
    found.into_iter().map(|(id, _)| id.clone()).collect()
}

impl Hud {
    pub(super) fn new_game_window(
        &self,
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
            actions.push(Action::NewGame(ids[index].clone()));
        }

        let notes = [
            (strings.get("ui.new_game.choose"), theme::TEXT),
            (strings.get("ui.new_game.not_saved"), theme::TEXT_SOFT),
        ];
        let mut y = list.bottom() + 4;
        for (note, color) in notes {
            for line in pass.font().wrap(&note, area.w - 6) {
                pass.text(area.x + 3, y, &line, color);
                y += 10;
            }
        }
    }
}
