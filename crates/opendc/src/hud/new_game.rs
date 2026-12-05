//! Choosing how to begin.

use opendc_data::{Id, Registry};
use opendc_sim::{Complexity, Difficulty, Levels, Money, Terms};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::catalog::money;

const STARTS: WidgetId = WidgetId("new_game.starts", 0);
const ROW: i32 = 52;
/// The switches of a sandbox, by their names in the language files.
const SWITCHES: [&str; 5] = ["money", "unlocked", "failures", "late", "routers"];

/// How a new game is to be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub difficulty: Difficulty,
    pub complexity: Complexity,
    /// A level for each area, where they were chosen apart.
    pub levels: Option<Levels>,
    /// A sandbox's switches: unlimited money, everything unlocked, drive
    /// failures, late payments and the need for routers. Other difficulties
    /// pay them no heed.
    pub switches: [bool; 5],
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            difficulty: Difficulty::Normal,
            complexity: Complexity::Engineer,
            levels: None,
            switches: [true, true, false, false, true],
        }
    }
}

impl Setup {
    /// The level of each area.
    pub fn starting_levels(self) -> Levels {
        self.levels.unwrap_or(Levels::all(self.complexity))
    }

    /// The rates of drive failures and late payments, and the other terms.
    pub fn rates(self) -> (u16, u16, Terms) {
        let mut terms = self.difficulty.terms();
        if self.difficulty != Difficulty::Sandbox {
            let difficulty = self.difficulty;
            return (
                difficulty.failure_percent(),
                difficulty.late_percent(),
                terms,
            );
        }
        let [money, unlocked, failures, late, routers] = self.switches;
        (terms.unlimited_money, terms.all_unlocked) = (money, unlocked);
        terms.router_rule = routers;
        let usual = |on: bool| if on { 100 } else { 0 };
        (usual(failures), usual(late), terms)
    }
}

pub fn difficulty_key(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "easy",
        Difficulty::Normal => "normal",
        Difficulty::Hard => "hard",
        Difficulty::Sandbox => "sandbox",
    }
}

pub fn complexity_key(complexity: Complexity) -> &'static str {
    match complexity {
        Complexity::Technician => "technician",
        Complexity::Engineer => "engineer",
        Complexity::Expert => "expert",
    }
}

/// The region a new game is in unless the player picks another.
pub fn usual_region() -> Id {
    "base:region/na".parse().expect("a valid ID")
}

/// The ways to begin, those that need the least borrowing first.
/// The start the tutorial is written for: the back room.
const TUTORIAL_START: &str = "base:start/starter_room";

/// The start the tutorial begins in, or the first there is if a mod took the
/// back room away.
pub fn tutorial_start(ids: &[Id]) -> Option<&Id> {
    ids.iter()
        .find(|id| id.to_string() == TUTORIAL_START)
        .or_else(|| ids.first())
}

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
        if self.new_game_levels {
            self.new_game_by_area(pass, area);
            return;
        }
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
                place: self.place.clone(),
                setup: self.setup,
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
                // A city is on one region's mains.
                self.place = None;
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
        y += 2;
        let label = strings.get("ui.new_game.place");
        pass.text(area.x + 3, y + 3, &label, theme::TEXT);
        let named = match &self.place {
            Some(place) => Self::place_name(world.registry, place),
            None => strings.get("ui.new_game.place_usual"),
        };
        let named = pass.font().fit(&named, area.w - 150);
        pass.text(area.x + 52, y + 3, &named, theme::HEADING);
        let pick = Rect::new(area.right() - 94, y, 94, 13);
        let name = strings.get("ui.new_game.place_pick");
        let tip = strings.get("ui.new_game.place_pick.help");
        if pass.button(WidgetId("new_game.place", 0), pick, &name, false, &tip) {
            actions.push(Action::Open(Screen::Map));
        }
        y += 17;
        let label = strings.get("ui.new_game.difficulty");
        pass.text(area.x + 3, y + 3, &label, theme::TEXT);
        for (i, difficulty) in Difficulty::ALL.into_iter().enumerate() {
            let rect = Rect::new(area.x + 70 + i as i32 * 62, y, 60, 13);
            let key = difficulty_key(difficulty);
            let name = strings.get(&format!("ui.difficulty.{key}"));
            let tip = strings.get(&format!("ui.difficulty.{key}.help"));
            let id = WidgetId("new_game.difficulty", i as u32);
            if pass.button(id, rect, &name, self.setup.difficulty == difficulty, &tip) {
                self.setup.difficulty = difficulty;
            }
        }
        y += 16;
        if self.setup.difficulty == Difficulty::Sandbox {
            for (i, key) in SWITCHES.into_iter().enumerate() {
                let (across, down) = (i as i32 % 2, i as i32 / 2);
                let rect = Rect::new(area.x + 70 + across * 124, y + down * 14, 122, 13);
                let name = strings.get(&format!("ui.sandbox.{key}"));
                let tip = strings.get(&format!("ui.sandbox.{key}.help"));
                let id = WidgetId("new_game.sandbox", i as u32);
                if pass.button(id, rect, &name, self.setup.switches[i], &tip) {
                    self.setup.switches[i] = !self.setup.switches[i];
                }
            }
        } else {
            let key = difficulty_key(self.setup.difficulty);
            let help = strings.get(&format!("ui.difficulty.{key}.help"));
            let lines = pass.font().wrap(&help, area.w - 76);
            for (line, text) in lines.iter().take(3).enumerate() {
                let y = y + line as i32 * 10;
                pass.text(area.x + 70, y, text, theme::TEXT_SOFT);
            }
        }
        // A sandbox has a third row of switches.
        let sandbox = self.setup.difficulty == Difficulty::Sandbox;
        y += if sandbox { 45 } else { 31 };
        let label = strings.get("ui.new_game.complexity");
        pass.text(area.x + 3, y + 3, &label, theme::TEXT);
        let mixed = self.setup.starting_levels().overall().is_none();
        let rect = Rect::new(area.x + 70 + 3 * 62, y, 60, 13);
        let name = strings.get("ui.levels.by_area");
        let tip = strings.get("ui.levels.by_area.help");
        if pass.button(WidgetId("new_game.by_area", 0), rect, &name, mixed, &tip) {
            self.new_game_levels = true;
        }
        for (i, complexity) in Complexity::ALL.into_iter().enumerate() {
            let rect = Rect::new(area.x + 70 + i as i32 * 62, y, 60, 13);
            let key = complexity_key(complexity);
            let name = strings.get(&format!("ui.complexity.{key}"));
            let tip = strings.get(&format!("ui.complexity.{key}.help"));
            let id = WidgetId("new_game.complexity", i as u32);
            let on = self.setup.starting_levels().overall() == Some(complexity);
            if pass.button(id, rect, &name, on, &tip) {
                (self.setup.complexity, self.setup.levels) = (complexity, None);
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
            && let Some(start) = tutorial_start(&ids)
        {
            actions.push(Action::StartTutorial {
                start: start.clone(),
                region: self.region.clone(),
                place: self.place.clone(),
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

    /// The new game window turned to the level of each area.
    fn new_game_by_area(&mut self, pass: &mut Pass<'_>, area: Rect) {
        let strings = &self.strings;
        let mut y = area.y + 2;
        for line in pass.font().wrap(&strings.get("ui.levels.help"), area.w - 6) {
            pass.text(area.x + 3, y, &line, theme::TEXT_SOFT);
            y += 10;
        }
        let levels = self.setup.starting_levels();
        let (chosen, y) =
            super::levels::level_rows(pass, strings, area, y + 4, "new_game.skill", levels);
        if let Some((skill, level)) = chosen {
            self.setup.levels = Some(levels.with(skill, level));
        }
        let back = Rect::new(area.x + 3, y + 4, 90, 16);
        let name = strings.get("ui.levels.back");
        if pass.button(WidgetId("new_game.back", 0), back, &name, false, "") {
            self.new_game_levels = false;
        }
    }
}
