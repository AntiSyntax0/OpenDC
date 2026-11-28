//! The interface over the game: the toolbar, the status bar and the windows.

mod build;
mod business;
mod column;
mod monitor;
mod new_game;
mod pointing;
mod power;
mod rack;
mod saves;
mod servers;
mod tutorial;
mod utilities;

pub use servers::words;

use std::collections::BTreeMap;

use opendc_data::{Id, LoadOutcome, Registry};
use opendc_render::Rgba;
use opendc_sim::{Command, CommandError, GameState, Money, Quote};
use opendc_ui::{Font, Pass, Rect, Ui, WidgetId, WindowId, theme};

use crate::art::Interface;
use crate::catalog::{self, Category};
use crate::clock::Speed;
use crate::scene::WallMode;
use crate::strings::Strings;
use crate::tools::Tool;

pub use new_game::{starts, usual_region};
#[cfg(test)]
pub use utilities::Tab;

pub const TOOLBAR_HEIGHT: i32 = 22;
pub const STATUS_HEIGHT: i32 = 14;
pub const MAX_SCALE: u32 = 4;
/// The least room, in interface pixels, that every window fits in.
const MIN_ROOM: (u32, u32) = (640, 360);

/// How many screen pixels make one interface pixel. Without a choice it follows
/// the display's own scaling, and is doubled on tall screens. Either way it is
/// limited so that the windows fit.
pub fn scale(choice: Option<u32>, display: f64, viewport: (u32, u32)) -> u32 {
    let automatic = (display.round() as u32).max(if viewport.1 >= 1000 { 2 } else { 1 });
    let fits = (viewport.0 / MIN_ROOM.0).min(viewport.1 / MIN_ROOM.1);
    choice.unwrap_or(automatic).min(fits).clamp(1, MAX_SCALE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Build,
    Utilities,
    Servers,
    Rack,
    Power,
    NewGame,
    Catalog,
    Mods,
    Settings,
    Business,
    Monitor,
    Saves,
    Tutorial,
}

impl Screen {
    pub const ALL: [Self; 13] = [
        Self::Build,
        Self::Utilities,
        Self::Servers,
        Self::Rack,
        Self::Power,
        Self::NewGame,
        Self::Catalog,
        Self::Mods,
        Self::Settings,
        Self::Business,
        Self::Monitor,
        Self::Saves,
        Self::Tutorial,
    ];

    pub fn id(self) -> WindowId {
        WindowId(self as u32)
    }

    fn size(self) -> (i32, i32) {
        match self {
            Self::Build => (176, 224),
            Self::Utilities => (560, 264),
            Self::Servers => (632, 322),
            Self::Rack => (632, 322),
            Self::Power => (632, 300),
            Self::Business => (632, 322),
            Self::Monitor => (632, 322),
            Self::NewGame => (330, 226),
            Self::Saves => (520, 270),
            Self::Tutorial => (250, 236),
            Self::Catalog => (580, 270),
            Self::Mods => (420, 230),
            Self::Settings => (330, 136),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Utilities => "utilities",
            Self::Servers => "servers",
            Self::Rack => "rack",
            Self::Power => "power",
            Self::NewGame => "new_game",
            Self::Catalog => "catalog",
            Self::Mods => "mods",
            Self::Settings => "settings",
            Self::Business => "business",
            Self::Monitor => "monitor",
            Self::Saves => "saves",
            Self::Tutorial => "tutorial",
        }
    }

    pub fn toggle(self, ui: &mut Ui) {
        if ui.windows().last() == Some(&self.id()) {
            ui.close(self.id());
        } else {
            self.open(ui);
        }
    }

    pub fn open(self, ui: &mut Ui) {
        if self == Self::Build {
            // At the side, where it leaves the land in view.
            ui.open_at(self.id(), self.size(), (4, TOOLBAR_HEIGHT + 4));
        } else if self == Self::Tutorial {
            // As far to the right as the screen goes.
            ui.open_at(self.id(), self.size(), (i32::MAX / 2, TOOLBAR_HEIGHT + 4));
        } else {
            ui.open(self.id(), self.size());
        }
    }
}

/// What the player asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetSpeed(Speed),
    Toggle(Screen),
    Close(Screen),
    /// Opens a window, or brings it to the front.
    Open(Screen),
    PickTool(Option<Tool>),
    SetRemove(bool),
    /// Something for the simulation to do.
    Issue(Command),
    /// Begin again from the start with this ID, on the mains of a region.
    NewGame {
        start: Id,
        region: Id,
        /// How often drives fail, in percent of what is true to life.
        failures: u16,
    },
    /// Begins a new game in the first of the ways to begin, with the tutorial.
    StartTutorial {
        start: Id,
        region: Id,
    },
    /// Writes the game to the slot of this name.
    Save(String),
    /// Reads the game in this slot's file.
    Load(String),
    DeleteSave(String),
    RotateLeft,
    RotateRight,
    ZoomIn,
    ZoomOut,
    SetWalls(WallMode),
    SetDayNight(bool),
    SetScale(Option<u32>),
    Quit,
}

/// The state of the game that the interface shows.
pub struct Info {
    pub date: String,
    pub cash: String,
    pub speed: Speed,
    pub walls: WallMode,
    pub day_night: bool,
    pub scale_choice: Option<u32>,
    /// The tile under the pointer.
    pub tile: Option<(i32, i32)>,
    pub tool: Option<Tool>,
    pub remove: bool,
    /// What there is to say about a cable that is lit up.
    pub shown: Option<String>,
    /// What the tool would do here: its price and any new trench.
    pub quote: Option<(Quote, Option<usize>)>,
    /// Why the last thing asked for was refused.
    pub refused: Option<CommandError>,
    /// News of a save or a load, and whether it failed.
    pub notice: Option<(String, bool)>,
    /// The pointer, in interface pixels, while it is on the world.
    pub pointer: Option<(i32, i32)>,
}

/// The game that the windows look into.
pub struct World<'a> {
    pub registry: &'a Registry,
    pub game: &'a GameState,
}

enum Line {
    Heading(String),
    Text(String),
    Problem(String),
    Gap,
}

pub struct Hud {
    strings: Strings,
    categories: Vec<Category>,
    category: usize,
    /// The chosen part in each category.
    chosen: Vec<usize>,
    mod_report: Vec<Line>,
    mod_problems: usize,
    build_items: Vec<build::BuildItem>,
    pub utilities: utilities::UtilitiesState,
    pub servers: servers::ServersState,
    pub racks: rack::RackState,
    power: power::PowerState,
    pub business: business::BusinessState,
    pub saves: saves::SavesState,
    tutorial: tutorial::TutorialState,
    /// The cable whose way is lit up in the world.
    pub shown_link: Option<u32>,
    /// The region picked for the next new game.
    pub region: Id,
    /// Which rate of failures is picked for it.
    pub(crate) failures: usize,
    /// What the catalog says about each part.
    parts: BTreeMap<Id, catalog::Item>,
    /// The browser demo: nothing about saving is offered.
    pub demo: bool,
}

fn mod_report(outcome: &LoadOutcome, unreadable: &[String], strings: &Strings) -> Vec<Line> {
    let report = &outcome.report;
    let mut lines = Vec::new();
    if !unreadable.is_empty() || !report.disabled.is_empty() {
        lines.push(Line::Heading(strings.get("ui.mods.not_loaded")));
        lines.extend(unreadable.iter().map(|e| Line::Problem(e.clone())));
        for disabled in &report.disabled {
            lines.push(Line::Problem(format!(
                "{}: {}",
                disabled.id, disabled.reason
            )));
        }
        lines.push(Line::Gap);
    }
    lines.push(Line::Heading(strings.get("ui.mods.loaded")));
    for m in &report.loaded {
        lines.push(Line::Text(format!("{}  {}  ({})", m.name, m.version, m.id)));
    }
    lines.push(Line::Gap);
    lines.push(Line::Heading(strings.get("ui.mods.conflicts")));
    if report.conflicts.is_empty() {
        lines.push(Line::Text(strings.get("ui.none")));
    }
    for c in &report.conflicts {
        let field = if c.field.is_empty() {
            strings.get("ui.mods.whole_entry")
        } else {
            c.field.clone()
        };
        lines.push(Line::Text(format!(
            "{}, {field}: {} > {}",
            c.target, c.winner, c.overridden
        )));
    }
    lines.push(Line::Gap);
    lines.push(Line::Text(strings.with(
        "ui.mods.fingerprint",
        &format!("{:016x}", outcome.registry.fingerprint()),
    )));
    lines
}

/// Text of one color per row, in a scrolling area.
fn text_area(pass: &mut Pass<'_>, id: WidgetId, rect: Rect, rows: &[(String, Rgba)]) {
    pass.list(id, rect, Font::LINE, rows.len(), None, |pass, i, row, _| {
        let (text, color) = &rows[i];
        pass.text(row.x + 3, row.y + 2, text, *color);
    });
}

/// Wraps text to an area that may have a scrollbar.
fn wrapped(pass: &Pass<'_>, rect: Rect, text: &str, color: Rgba, rows: &mut Vec<(String, Rgba)>) {
    let lines = pass.font().wrap(text, rect.w - 18);
    rows.extend(lines.into_iter().map(|line| (line, color)));
}

const KINDS: WidgetId = WidgetId("catalog.kinds", 0);
const PARTS: WidgetId = WidgetId("catalog.parts", 0);
const DETAILS: WidgetId = WidgetId("catalog.details", 0);

impl Hud {
    pub fn new(outcome: &LoadOutcome, unreadable: &[String]) -> Self {
        let registry: &Registry = &outcome.registry;
        let strings = Strings::new(registry, "en");
        let categories = catalog::build(registry, &strings);
        let mod_report = mod_report(outcome, unreadable, &strings);
        Self {
            chosen: vec![0; categories.len()],
            categories,
            category: 0,
            mod_problems: unreadable.len() + outcome.report.disabled.len(),
            mod_report,
            build_items: build::items(registry, &strings),
            utilities: utilities::UtilitiesState::default(),
            servers: servers::ServersState::default(),
            racks: rack::RackState::default(),
            power: power::PowerState::default(),
            business: business::BusinessState::default(),
            saves: saves::SavesState::default(),
            tutorial: tutorial::TutorialState::default(),
            shown_link: None,
            region: usual_region(),
            failures: 0,
            parts: catalog::by_id(registry, &strings),
            demo: false,
            strings,
        }
    }

    /// Follows the tutorial from its start, or takes it up if it is not
    /// being followed.
    pub fn begin_tutorial(&mut self) {
        self.tutorial = tutorial::TutorialState::begin();
    }

    pub fn take_up_tutorial(&mut self) {
        if !self.tutorial.active {
            self.begin_tutorial();
        }
    }

    /// Describes the whole interface for one pass.
    pub fn build(
        &mut self,
        pass: &mut Pass<'_>,
        art: &Interface,
        info: &Info,
        world: &World<'_>,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        self.tutorial.follow(world);
        self.toolbar(pass, art, info, &mut actions);
        self.status_bar(pass, info, world);
        for id in pass.windows() {
            let Some(screen) = Screen::ALL.into_iter().find(|s| s.id() == id) else {
                continue;
            };
            match screen {
                Screen::Build => self.build_window(pass, info, world, &mut actions),
                Screen::Utilities => self.utilities_window(pass, world, &mut actions),
                Screen::Servers => self.servers_window(pass, world, &mut actions),
                Screen::Rack => self.rack_window(pass, world, &mut actions),
                Screen::Power => self.power_window(pass, world, &mut actions),
                Screen::NewGame => self.new_game_window(pass, world, &mut actions),
                Screen::Catalog => self.catalog_window(pass),
                Screen::Mods => self.mods_window(pass),
                Screen::Settings => self.settings_window(pass, info, &mut actions),
                Screen::Business => self.business_window(pass, world, &mut actions),
                Screen::Monitor => self.monitor_window(pass, world),
                Screen::Saves => self.saves_window(pass, &mut actions),
                Screen::Tutorial => self.tutorial_window(pass, &mut actions),
            }
        }
        self.cost_label(pass, info);
        actions
    }

    /// What the tool would cost, in words, and whether it is allowed.
    fn cost_text(&self, quote: Quote, trench: Option<usize>) -> (String, bool) {
        let mut text = match quote.error {
            None => utilities::charge(&self.strings, quote.cost),
            // The price is still worth knowing.
            Some(error) if quote.cost != Money::ZERO => format!(
                "{}: {}",
                utilities::charge(&self.strings, quote.cost),
                self.strings.get(error.key())
            ),
            Some(error) => self.strings.get(error.key()),
        };
        if let Some(tiles) = trench
            && quote.error.is_none()
        {
            text = format!(
                "{text}, {}",
                self.strings.with("ui.cost.trench", &tiles.to_string())
            );
        }
        (text, quote.error.is_none())
    }

    /// The price of what the tool would do, beside the pointer.
    fn cost_label(&self, pass: &mut Pass<'_>, info: &Info) {
        let (Some((quote, trench)), Some((x, y))) = (info.quote, info.pointer) else {
            return;
        };
        let (text, allowed) = self.cost_text(quote, trench);
        let (width, height) = pass.screen();
        let w = pass.font().width(&text) + 6;
        let x = (x + 12).min(width - w - 1).max(0);
        let y = (y + 12).min(height - STATUS_HEIGHT - 14);
        pass.fill(Rect::new(x - 1, y - 1, w + 2, 13), theme::OUTLINE);
        pass.fill(Rect::new(x, y, w, 11), theme::TOOLTIP);
        let color = if allowed { theme::TEXT } else { theme::WARNING };
        pass.text(x + 3, y + 2, &text, color);
    }

    fn toolbar(
        &self,
        pass: &mut Pass<'_>,
        art: &Interface,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let width = pass.screen().0;
        pass.bar(0, Rect::new(0, 0, width, TOOLBAR_HEIGHT));
        let icons = &art.icons;
        let speed = |s| (Action::SetSpeed(s), info.speed == s);
        let walls = Action::SetWalls(info.walls.next());
        let day_night = Action::SetDayNight(!info.day_night);
        // Each group is set apart by a gap.
        let groups: [&[_]; 3] = [
            &[
                (icons.pause, "ui.tool.pause", speed(Speed::Paused)),
                (icons.speeds[0], "ui.tool.speed_1", speed(Speed::Normal)),
                (icons.speeds[1], "ui.tool.speed_2", speed(Speed::Fast)),
                (icons.speeds[2], "ui.tool.speed_3", speed(Speed::Fastest)),
            ],
            &[
                (
                    icons.build,
                    "ui.tool.build",
                    (
                        Action::Toggle(Screen::Build),
                        info.tool.as_ref().is_some_and(Tool::is_construction),
                    ),
                ),
                (
                    icons.utilities,
                    "ui.tool.utilities",
                    (Action::Toggle(Screen::Utilities), false),
                ),
                (
                    icons.servers,
                    "ui.tool.servers",
                    (Action::Toggle(Screen::Servers), false),
                ),
                (
                    icons.racks,
                    "ui.tool.racks",
                    (Action::Toggle(Screen::Rack), false),
                ),
                (
                    icons.business,
                    "ui.tool.business",
                    (Action::Toggle(Screen::Business), false),
                ),
                (
                    icons.monitor,
                    "ui.tool.monitor",
                    (Action::Toggle(Screen::Monitor), false),
                ),
                (
                    icons.catalog,
                    "ui.tool.catalog",
                    (Action::Toggle(Screen::Catalog), false),
                ),
                (
                    icons.mods,
                    "ui.tool.mods",
                    (Action::Toggle(Screen::Mods), false),
                ),
                (
                    icons.settings,
                    "ui.tool.settings",
                    (Action::Toggle(Screen::Settings), false),
                ),
                (
                    icons.saves,
                    "ui.tool.saves",
                    (Action::Toggle(Screen::Saves), false),
                ),
                (
                    icons.help,
                    "ui.tool.tutorial",
                    (Action::Toggle(Screen::Tutorial), self.tutorial.active),
                ),
                (
                    icons.new_game,
                    "ui.tool.new_game",
                    (Action::Toggle(Screen::NewGame), false),
                ),
            ],
            &[
                (
                    icons.rotate_left,
                    "ui.tool.rotate_left",
                    (Action::RotateLeft, false),
                ),
                (
                    icons.rotate_right,
                    "ui.tool.rotate_right",
                    (Action::RotateRight, false),
                ),
                (icons.zoom_in, "ui.tool.zoom_in", (Action::ZoomIn, false)),
                (icons.zoom_out, "ui.tool.zoom_out", (Action::ZoomOut, false)),
                (icons.walls, "ui.tool.walls", (walls, false)),
                (
                    icons.day_night,
                    "ui.tool.day_night",
                    (day_night, info.day_night),
                ),
            ],
        ];
        let mut x = 3;
        let mut number = 0;
        for group in groups {
            for (icon, tip, (action, on)) in group {
                if self.demo && *action == Action::Toggle(Screen::Saves) {
                    continue;
                }
                let rect = Rect::new(x, 2, 18, 18);
                let tip = self.strings.get(tip);
                if pass.icon_button(WidgetId("tool", number), rect, *icon, *on, &tip) {
                    actions.push(action.clone());
                }
                x += 19;
                number += 1;
            }
            x += 10;
        }
    }

    fn status_bar(&self, pass: &mut Pass<'_>, info: &Info, world: &World<'_>) {
        let (width, height) = pass.screen();
        let top = height - STATUS_HEIGHT;
        pass.bar(1, Rect::new(0, top, width, STATUS_HEIGHT));
        let y = top + 4;
        pass.text(6, y, &info.date, theme::TEXT);
        let cash_x = width - 6 - pass.font().width(&info.cash);
        pass.text(cash_x, y, &info.cash, theme::MONEY);
        // The middle shows the most important thing to say.
        let message = if let Some((quote, trench)) = info.quote {
            let (text, allowed) = self.cost_text(quote, trench);
            let color = if allowed { theme::TEXT } else { theme::WARNING };
            Some((text, color))
        } else if let Some(error) = info.refused {
            Some((self.strings.get(error.key()), theme::WARNING))
        } else if matches!(info.tool, Some(Tool::Hookup { .. })) {
            Some((self.strings.get("ui.status.place_hookup"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Place { wall: false, .. })) {
            Some((self.strings.get("ui.status.place_rack"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Place { wall: true, .. })) {
            Some((self.strings.get("ui.status.place_panel"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Via)) {
            Some((self.strings.get("ui.status.via"), theme::HEADING))
        } else if let Some(text) = &info.shown {
            Some((text.clone(), theme::HEADING))
        } else if let Some((text, failed)) = &info.notice {
            let color = if *failed {
                theme::WARNING
            } else {
                theme::MONEY
            };
            Some((text.clone(), color))
        } else if world.game.campus().suspended() {
            Some((self.strings.get("ui.status.cut_off"), theme::WARNING))
        } else if let Some(text) = self.tutorial_line() {
            Some((text, theme::HEADING))
        } else if info.speed == Speed::Paused {
            Some((self.strings.get("ui.status.paused"), theme::WARNING))
        } else if self.mod_problems > 0 {
            let count = self.mod_problems.to_string();
            Some((
                self.strings.with("ui.status.mod_problems", &count),
                theme::WARNING,
            ))
        } else {
            info.tile.map(|(x, y)| {
                let tile = format!("{x}, {y}");
                (self.strings.with("ui.status.tile", &tile), theme::TEXT_SOFT)
            })
        };
        if let Some((text, color)) = message {
            let x = (width - pass.font().width(&text)) / 2;
            pass.text(x, y, &text, color);
        }
    }

    fn catalog_window(&mut self, pass: &mut Pass<'_>) {
        let title = self.strings.get("ui.window.catalog");
        let area = pass.window(Screen::Catalog.id(), &title, theme::TITLE_BROWN);

        let kinds = Rect::new(area.x, area.y, 88, area.h);
        let current = self.category;
        let categories = &self.categories;
        let clicked = pass.list(
            KINDS,
            kinds,
            12,
            categories.len(),
            Some(current),
            |pass, i, row, _| {
                let color = if i == current {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                let label = pass.font().fit(&categories[i].label, row.w - 6);
                pass.text(row.x + 3, row.y + 3, &label, color);
            },
        );
        let switched = clicked.is_some_and(|i| i != current);
        if let Some(index) = clicked {
            self.category = index;
        }
        if switched {
            pass.scroll_to_top(PARTS);
            pass.scroll_to_top(DETAILS);
        }
        let Some(category) = self.categories.get(self.category) else {
            return;
        };

        let list = Rect::new(area.x + 92, area.y, 232, area.h);
        let chosen = self.chosen[self.category];
        let clicked = pass.list(
            PARTS,
            list,
            12,
            category.parts.len(),
            Some(chosen),
            |pass, i, row, _| {
                let part = &category.parts[i];
                let color = if i == chosen {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                let price_width = pass.font().width(&part.price);
                let name = pass.font().fit(&part.name, row.w - price_width - 12);
                pass.text(row.x + 3, row.y + 3, &name, color);
                pass.text(row.right() - price_width - 3, row.y + 3, &part.price, color);
            },
        );
        if let Some(index) = clicked
            && index != chosen
        {
            self.chosen[self.category] = index;
            pass.scroll_to_top(DETAILS);
        }

        let rect = Rect::new(
            list.right() + 4,
            area.y,
            area.right() - list.right() - 4,
            area.h,
        );
        let Some(part) = category.parts.get(self.chosen[self.category]) else {
            return;
        };
        let mut rows = Vec::new();
        wrapped(pass, rect, &part.name, theme::HEADING, &mut rows);
        wrapped(pass, rect, &part.price, theme::MONEY, &mut rows);
        if !part.description.is_empty() {
            rows.push((String::new(), theme::TEXT));
            wrapped(pass, rect, &part.description, theme::TEXT_SOFT, &mut rows);
        }
        rows.push((String::new(), theme::TEXT));
        for (label, value) in &part.details {
            let line = format!("{label}: {value}");
            wrapped(pass, rect, &line, theme::TEXT, &mut rows);
        }
        text_area(pass, DETAILS, rect, &rows);
    }

    fn mods_window(&self, pass: &mut Pass<'_>) {
        let title = self.strings.get("ui.window.mods");
        let area = pass.window(Screen::Mods.id(), &title, theme::TITLE_GREEN);
        let mut rows = Vec::new();
        for line in &self.mod_report {
            let (text, color) = match line {
                Line::Heading(text) => (text.as_str(), theme::HEADING),
                Line::Text(text) => (text.as_str(), theme::TEXT),
                Line::Problem(text) => (text.as_str(), theme::WARNING),
                Line::Gap => ("", theme::TEXT),
            };
            wrapped(pass, area, text, color, &mut rows);
        }
        text_area(pass, WidgetId("mods.report", 0), area, &rows);
    }

    fn settings_window(&self, pass: &mut Pass<'_>, info: &Info, actions: &mut Vec<Action>) {
        let title = self.strings.get("ui.window.settings");
        let area = pass.window(Screen::Settings.id(), &title, theme::TITLE_BLUE);
        let strings = &self.strings;

        // A labeled row of choices, one of which is pressed in.
        let mut row = |pass: &mut Pass<'_>,
                       line: i32,
                       name: &'static str,
                       label: &str,
                       choices: &[(String, Action, bool)]| {
            let y = area.y + 2 + 20 * line;
            pass.text(area.x + 3, y + 4, &strings.get(label), theme::TEXT);
            let left = area.x + 96;
            let width = (area.right() - left) / choices.len() as i32;
            for (i, (text, action, on)) in choices.iter().enumerate() {
                let rect = Rect::new(left + i as i32 * width, y, width - 1, 16);
                if pass.button(WidgetId(name, i as u32), rect, text, *on, "") && !on {
                    actions.push(action.clone());
                }
            }
        };

        let scales: Vec<_> = std::iter::once(None)
            .chain((1..=MAX_SCALE).map(Some))
            .map(|choice| {
                let text = choice
                    .map_or_else(|| strings.get("ui.settings.auto"), |n: u32| format!("{n}x"));
                (text, Action::SetScale(choice), info.scale_choice == choice)
            })
            .collect();
        row(pass, 0, "settings.scale", "ui.settings.scale", &scales);
        let walls: Vec<_> = [WallMode::Cutaway, WallMode::Full, WallMode::Hidden]
            .map(|mode| {
                let text = strings.get(&format!("ui.walls.{}", mode.name()));
                (text, Action::SetWalls(mode), info.walls == mode)
            })
            .into();
        row(pass, 1, "settings.walls", "ui.settings.walls", &walls);
        let day_night = [true, false].map(|on| {
            let text = strings.get(if on { "ui.on" } else { "ui.off" });
            (text, Action::SetDayNight(on), info.day_night == on)
        });
        row(
            pass,
            2,
            "settings.day_night",
            "ui.settings.day_night",
            &day_night,
        );

        let note = strings.get("ui.settings.not_saved");
        pass.text(area.x + 3, area.y + 68, &note, theme::TEXT_SOFT);
        // A browser tab is closed by the browser.
        if self.demo {
            return;
        }
        let quit = Rect::new(area.right() - 90, area.bottom() - 18, 90, 16);
        let label = strings.get("ui.settings.quit");
        if pass.button(WidgetId("settings.quit", 0), quit, &label, false, "") {
            actions.push(Action::Quit);
        }
    }
}

#[cfg(test)]
mod tests;
