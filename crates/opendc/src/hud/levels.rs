//! A level for each part of the game, chosen for a new one or changed while
//! playing.

use opendc_sim::{Complexity, Levels, Skill};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::new_game::complexity_key;
use crate::strings::Strings;

const ROW: i32 = 18;
const NAMES: i32 = 150;

pub fn skill_key(skill: Skill) -> &'static str {
    match skill {
        Skill::Power => "power",
        Skill::Cooling => "cooling",
        Skill::Cabling => "cabling",
        Skill::Network => "network",
        Skill::Hardware => "hardware",
        Skill::Chores => "chores",
    }
}

/// A row of choices for each area, from `y` down. Says which was newly chosen,
/// and where the rows end.
pub(super) fn level_rows(
    pass: &mut Pass<'_>,
    strings: &Strings,
    area: Rect,
    mut y: i32,
    name: &'static str,
    levels: Levels,
) -> (Option<(Skill, Complexity)>, i32) {
    let mut chosen = None;
    let left = area.x + NAMES;
    let width = (area.right() - left) / Complexity::ALL.len() as i32;
    for (row, skill) in Skill::ALL.into_iter().enumerate() {
        let key = skill_key(skill);
        let label = strings.get(&format!("ui.skill.{key}"));
        let label = pass.font().fit(&label, NAMES - 8);
        pass.text(area.x + 3, y + 4, &label, theme::TEXT);
        for (i, level) in Complexity::ALL.into_iter().enumerate() {
            let rect = Rect::new(left + i as i32 * width, y, width - 1, 15);
            let text = strings.get(&format!("ui.complexity.{}", complexity_key(level)));
            let tip = strings.get(&format!("ui.skill.{key}.{}", complexity_key(level)));
            let id = WidgetId(name, (row * Complexity::ALL.len() + i) as u32);
            let on = levels.of(skill) == level;
            if pass.button(id, rect, &text, on, &tip) && !on {
                chosen = Some((skill, level));
            }
        }
        y += ROW;
    }
    (chosen, y)
}
