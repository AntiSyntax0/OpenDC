//! Choosing how to begin.

use opendc_data::{Id, Registry, fnv1a64};
use opendc_sim::{Complexity, Difficulty, Levels, MAX_NAME_CHARS, Money, Terms};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::catalog::money;
use crate::strings::Strings;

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
    /// What decides the new game's luck.
    pub seed: u64,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            difficulty: Difficulty::Normal,
            complexity: Complexity::Engineer,
            levels: None,
            switches: [true, true, false, false, true],
            seed: 1,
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

/// The most digits a seed is typed with.
const SEED_DIGITS: usize = 20;
/// Seeds that are rolled have this many digits, to be easy to note down.
const ROLLED_SEED: (u64, u64) = (100_000_000, 900_000_000);

/// The names and the seed on the new game screen. A name left empty is the
/// suggestion shown for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Naming {
    pub company: String,
    pub site: String,
    company_hint: String,
    site_hint: String,
    /// The seed rolled, and what is in its box.
    seed: u64,
    pub seed_text: String,
    /// Rolls so far, so that each one differs.
    rolls: u64,
    /// The time the window first asked, which makes each visit's rolls new.
    salt: u64,
}

impl Naming {
    /// Names and a seed that always come out the same, for tests.
    #[cfg(test)]
    pub fn fixed(salt: u64) -> Self {
        Self {
            salt: salt.max(1),
            ..Self::default()
        }
    }

    fn next(&mut self) -> u64 {
        if self.salt == 0 {
            self.salt = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
                .max(1);
        }
        self.rolls += 1;
        let mut bytes = self.salt.to_le_bytes().to_vec();
        bytes.extend(self.rolls.to_le_bytes());
        fnv1a64(&bytes)
    }

    /// Fills in the suggestions and the seed, the first time they are
    /// needed.
    fn ready(&mut self, strings: &Strings) {
        if self.company_hint.is_empty() {
            self.company_hint = self.suggest(strings, "company");
        }
        if self.site_hint.is_empty() {
            self.site_hint = self.suggest(strings, "site");
        }
        if self.seed == 0 {
            self.roll_seed();
        }
    }

    /// A name of two words, each from its list in the language file.
    fn suggest(&mut self, strings: &Strings, what: &str) -> String {
        let roll = self.next();
        let pick = |list: String, at: u64| -> String {
            let words: Vec<&str> = list
                .split(',')
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .collect();
            words
                .get((at % words.len().max(1) as u64) as usize)
                .map_or_else(String::new, |w| (*w).to_owned())
        };
        let first = pick(
            strings.get(&format!("ui.new_game.words.{what}_first")),
            roll,
        );
        let second = pick(
            strings.get(&format!("ui.new_game.words.{what}_second")),
            roll >> 32,
        );
        strings
            .get("ui.new_game.name_pattern")
            .replacen("{}", &first, 1)
            .replacen("{}", &second, 1)
    }

    fn roll_seed(&mut self) {
        let (least, more) = ROLLED_SEED;
        self.seed = least + self.next() % more;
        self.seed_text = self.seed.to_string();
    }

    /// The company's name as it will be.
    pub fn company_name(&self) -> String {
        let typed = self.company.trim();
        if typed.is_empty() {
            self.company_hint.clone()
        } else {
            typed.to_owned()
        }
    }

    /// The first site's name as it will be.
    pub fn site_name(&self) -> String {
        let typed = self.site.trim();
        if typed.is_empty() {
            self.site_hint.clone()
        } else {
            typed.to_owned()
        }
    }

    /// The seed the game will use: what is typed, or else the one rolled.
    pub fn seed(&self) -> u64 {
        self.seed_text.trim().parse().unwrap_or(self.seed)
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

/// The city a start puts the first site in, on these mains if it can, by
/// name.
fn start_city(
    registry: &Registry,
    start: &opendc_data::defs::Start,
    region: &Id,
) -> Option<String> {
    let on_mains = start.places.iter().find(|p| {
        registry
            .place
            .get(*p)
            .is_some_and(|e| e.spec.standard == *region)
    });
    let place = on_mains.or_else(|| start.places.first())?;
    registry.place.get(place).map(|e| e.name.clone())
}

/// The start the tutorial is written for: the back room.
const TUTORIAL_START: &str = "base:start/starter_room";

/// The start the tutorial begins in, or the first there is if a mod took the
/// back room away.
pub fn tutorial_start(ids: &[Id]) -> Option<&Id> {
    ids.iter()
        .find(|id| id.to_string() == TUTORIAL_START)
        .or_else(|| ids.first())
}

/// The ways to begin: the tutorial's first, then those that need the least
/// borrowing.
pub fn starts(registry: &Registry) -> Vec<Id> {
    let mut found: Vec<_> = registry.start.iter().collect();
    // The tutorial's start leads.
    found.sort_by_key(|(id, e)| (id.to_string() != TUTORIAL_START, e.spec.loan, (*id).clone()));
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
        let top = self.naming_rows(pass, area);
        let strings = &self.strings;

        let list = Rect::new(area.x, top, area.w, 2 * ROW + 2);
        let region = self.region.clone();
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
            // A start with a city of its own is there, whatever was picked.
            if let Some(city) = start_city(world.registry, &entry.spec, &region) {
                let text = strings.with("ui.new_game.start_place", &city);
                let room = row.w - 18 - pass.font().width(&funds);
                let text = pass.font().fit(&text, room);
                let x = row.right() - 6 - pass.font().width(&text);
                pass.text(x, row.y + 39, &text, theme::HEADING);
            }
        });
        if let Some(index) = clicked {
            actions.push(Action::NewGame {
                start: ids[index].clone(),
                region: self.region.clone(),
                place: self.place.clone(),
                setup: Setup {
                    seed: self.naming.seed(),
                    ..self.setup
                },
                names: (self.naming.company_name(), self.naming.site_name()),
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
                names: (self.naming.company_name(), self.naming.site_name()),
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
        // Below a sandbox's switches there may be no room left for them.
        for (note, color) in notes {
            for line in pass.font().wrap(&note, area.w - 6) {
                if y + 9 > area.bottom() {
                    break;
                }
                pass.text(area.x + 3, y, &line, color);
                y += 10;
            }
        }
    }

    /// The boxes for the company's name, the first site's name and the seed,
    /// each with a button that rolls another. Returns where the rest begins.
    fn naming_rows(&mut self, pass: &mut Pass<'_>, area: Rect) -> i32 {
        let strings = &self.strings;
        let naming = &mut self.naming;
        naming.ready(strings);
        let roll = strings.get("ui.new_game.roll");
        let field_x = area.x + 58;
        let roll_w = 34;
        let field_w = area.right() - field_x - roll_w - 5;
        let mut y = area.y + 2;
        for (i, what) in ["company", "site", "seed"].into_iter().enumerate() {
            let label = strings.get(&format!("ui.new_game.{what}"));
            pass.text(area.x + 3, y + 3, &label, theme::TEXT);
            let tip = strings.get(&format!("ui.new_game.{what}.help"));
            let field = Rect::new(field_x, y, field_w, 13);
            let id = WidgetId("new_game.name", i as u32);
            let typing = match what {
                "company" => pass.text_field(id, field, &mut naming.company, MAX_NAME_CHARS, &tip),
                "site" => pass.text_field(id, field, &mut naming.site, MAX_NAME_CHARS, &tip),
                _ => {
                    let typing =
                        pass.text_field(id, field, &mut naming.seed_text, SEED_DIGITS, &tip);
                    naming.seed_text.retain(|c| c.is_ascii_digit());
                    if !typing && naming.seed_text.parse::<u64>().is_err() {
                        naming.seed_text = naming.seed.to_string();
                    }
                    typing
                }
            };
            // An empty box shows what it will be, in a softer color.
            let hint = match what {
                "company" if naming.company.is_empty() => Some(&naming.company_hint),
                "site" if naming.site.is_empty() => Some(&naming.site_hint),
                _ => None,
            };
            if let Some(hint) = hint.filter(|_| !typing) {
                let shown = pass.font().fit(hint, field.w - 8);
                pass.text(field.x + 4, field.y + 3, &shown, theme::TEXT_SOFT);
            }
            let button = Rect::new(field.right() + 3, y, roll_w, 13);
            let roll_tip = strings.get(&format!("ui.new_game.roll_{what}.help"));
            if pass.button(
                WidgetId("new_game.roll", i as u32),
                button,
                &roll,
                false,
                &roll_tip,
            ) {
                match what {
                    "company" => {
                        naming.company.clear();
                        naming.company_hint = naming.suggest(strings, "company");
                    }
                    "site" => {
                        naming.site.clear();
                        naming.site_hint = naming.suggest(strings, "site");
                    }
                    _ => naming.roll_seed(),
                }
            }
            y += 14;
        }
        y + 2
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
