//! The interface over the game: the toolbar, the status bar and the windows.

mod areas;
mod arrays;
mod blueprints;
mod build;
mod bulk;
mod business;
mod column;
mod company;
pub mod cooling;
mod credits;
mod customize;
mod drives;
mod feedback;
mod finder;
mod glossary;
mod health;
pub mod inventory;
mod keybinds;
mod levels;
mod log;
mod maintenance;
mod map;
mod menu;
mod mods;
mod monitor;
mod music;
mod netbuild;
mod notes;
mod palette;
mod settings;
pub use notes::MOST_GLOBAL as MOST_GLOBAL_NOTES;
pub use rooms::room_tags_of;
mod new_game;
mod plans;
mod pointing;
mod power;
mod rack;
mod rooms;
mod rules;
mod saves;
mod servers;
mod shelf;
pub(crate) mod trouble;
mod tutorial;
mod updates;

#[cfg(not(target_arch = "wasm32"))]
pub use updates::problem as update_problem;
mod utilities;
mod weather;

pub use servers::words;

use std::collections::BTreeMap;

use opendc_data::{Id, LoadOutcome, Registry};
use opendc_render::Rgba;
use opendc_sim::Levels;
use opendc_sim::plant::MoveReport;
use opendc_sim::{Command, CommandError, GameState, Money, Quote};
use opendc_ui::{Font, Pass, Rect, Ui, WidgetId, WindowId, theme};

use crate::art::Interface;
use crate::audio::{Deck, Jukebox};
use crate::catalog::{self, Category};
use crate::clock::Speed;
use crate::locale::Units;
use crate::mods::Choice;
use crate::scene::WallMode;
use crate::settings::SoundSettings;
use crate::strings::Strings;
use crate::tools::Tool;
use crate::update::UpdateAction;

pub use blueprints::{BenchPanel, BlueprintAction};
pub use business::Tab as BusinessTab;
pub use menu::{Menu, MenuChoice};
pub use new_game::{Setup, starts, usual_region};
pub use settings::Tab as SettingsTab;
#[cfg(test)]
pub use utilities::Tab;

pub const TOOLBAR_HEIGHT: i32 = 22;
pub const STATUS_HEIGHT: i32 = 14;
/// Space kept between the message and what is beside it in the bottom bar.
const GAP: i32 = 10;
/// The largest size chosen without being asked.
const MAX_AUTOMATIC: u32 = 4;
/// The least room, in interface pixels, that every window fits in.
const MIN_ROOM: (u32, u32) = (640, 360);

/// The largest whole size at which every window fits.
fn fits(viewport: (u32, u32)) -> u32 {
    (viewport.0 / MIN_ROOM.0)
        .min(viewport.1 / MIN_ROOM.1)
        .max(1)
}

/// How many screen pixels make one interface pixel. Without a choice, which is
/// in percent, it follows the display's own scaling, is doubled on tall
/// screens and is limited so that the windows fit.
pub fn scale(choice: Option<u16>, display: f64, viewport: (u32, u32)) -> f32 {
    if let Some(percent) = choice {
        return f32::from(percent) / 100.0;
    }
    let automatic = (display.round() as u32).max(if viewport.1 >= 1000 { 2 } else { 1 });
    automatic.min(fits(viewport)).clamp(1, MAX_AUTOMATIC) as f32
}

/// The size of the interface in its own pixels, on a screen of this many.
pub fn room(scale: f32, viewport: (u32, u32)) -> (i32, i32) {
    (
        (viewport.0 as f32 / scale) as i32,
        (viewport.1 as f32 / scale) as i32,
    )
}

/// Whether a chosen size may leave the player unable to use the interface: too
/// small to read, or too large for the windows.
pub fn risky(percent: u16, viewport: (u32, u32)) -> bool {
    percent < 100 || u32::from(percent) > fits(viewport) * 100
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Build,
    Utilities,
    Servers,
    Rack,
    Inventory,
    Power,
    NewGame,
    Catalog,
    Mods,
    Settings,
    Business,
    Monitor,
    Saves,
    Tutorial,
    /// Asks whether to keep a size of the interface that may not be usable.
    KeepScale,
    /// Everything that wants attention.
    Problems,
    /// What one piece of equipment depends on, and where that breaks.
    Why,
    /// How a server's drives are set up.
    Arrays,
    /// How worn the drives are.
    Drives,
    /// Cabling many things at once.
    Cabling,
    /// Plans of the site.
    Plans,
    /// The library of rack blueprints.
    Blueprints,
    /// Temperatures, fans and air conditioners.
    Cooling,
    /// Modular switches and routers.
    NetBuild,
    /// Notes kept with the game and for every game.
    Notes,
    /// A walled room: its name, use and what is in it.
    Room,
    /// The world map, to buy land in other places.
    Map,
    /// Every site of the company on one page.
    Company,
    /// What the status bar said lately.
    Log,
    /// A box to type what to open.
    Palette,
    /// The rule list of a router or firewall.
    Rules,
    /// Maintenance plans.
    Maintenance,
    /// The people of the company.
    Staff,
    /// The bank, advertising and rivals.
    Finance,
    /// Projects that unlock things.
    Research,
    /// Words of the trade, explained.
    Glossary,
    /// Who made the game and under which licenses.
    Credits,
    /// A bug or an idea, sent as a GitHub issue.
    Feedback,
}

impl Screen {
    pub const ALL: [Self; 38] = [
        Self::Build,
        Self::Utilities,
        Self::Servers,
        Self::Rack,
        Self::Inventory,
        Self::Power,
        Self::NewGame,
        Self::Catalog,
        Self::Mods,
        Self::Settings,
        Self::Business,
        Self::Monitor,
        Self::Saves,
        Self::Tutorial,
        Self::KeepScale,
        Self::Problems,
        Self::Why,
        Self::Arrays,
        Self::Drives,
        Self::Cabling,
        Self::Plans,
        Self::Blueprints,
        Self::Cooling,
        Self::NetBuild,
        Self::Notes,
        Self::Room,
        Self::Map,
        Self::Company,
        Self::Log,
        Self::Palette,
        Self::Rules,
        Self::Maintenance,
        Self::Staff,
        Self::Finance,
        Self::Research,
        Self::Glossary,
        Self::Credits,
        Self::Feedback,
    ];

    pub fn id(self) -> WindowId {
        WindowId(self as u32)
    }

    fn size(self) -> (i32, i32) {
        match self {
            Self::Build => (176, 240),
            Self::Utilities => (560, 264),
            Self::Servers => (632, 322),
            Self::Rack => (632, 322),
            Self::Inventory => (568, 300),
            Self::Power => (632, 322),
            Self::Business => (632, 322),
            Self::Monitor => (632, 322),
            Self::NewGame => (330, 322),
            Self::Saves => (520, 270),
            Self::Tutorial => (250, 236),
            Self::Catalog => (580, 270),
            Self::Mods => (470, 270),
            Self::Settings => (632, 322),
            // Small enough to be seen at the largest sizes.
            Self::KeepScale => (200, 74),
            Self::Problems => (470, 270),
            Self::Why => (420, 290),
            Self::Arrays => (470, 268),
            Self::Drives => (520, 322),
            Self::Cabling => (632, 322),
            Self::Blueprints => (632, 322),
            Self::Cooling => (600, 322),
            Self::NetBuild => (632, 322),
            // Narrow, so that the land stays in sight beside it.
            Self::Plans => (300, 322),
            Self::Notes => (480, 270),
            Self::Room => (430, 250),
            Self::Map => (632, 322),
            Self::Company => (632, 322),
            Self::Log => (420, 250),
            Self::Palette => (300, 200),
            Self::Rules => (470, 270),
            Self::Maintenance => (632, 322),
            Self::Staff | Self::Finance | Self::Research => (632, 322),
            Self::Glossary => (520, 300),
            Self::Credits => (460, 322),
            Self::Feedback => (420, 262),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Utilities => "utilities",
            Self::Servers => "servers",
            Self::Rack => "rack",
            Self::Inventory => "inventory",
            Self::Power => "power",
            Self::NewGame => "new_game",
            Self::Catalog => "catalog",
            Self::Mods => "mods",
            Self::Settings => "settings",
            Self::Business => "business",
            Self::Monitor => "monitor",
            Self::Saves => "saves",
            Self::Tutorial => "tutorial",
            Self::KeepScale => "keep_scale",
            Self::Problems => "problems",
            Self::Why => "why",
            Self::Arrays => "arrays",
            Self::Drives => "drives",
            Self::Cabling => "cabling",
            Self::Plans => "plans",
            Self::Blueprints => "blueprints",
            Self::Cooling => "cooling",
            Self::NetBuild => "netbuild",
            Self::Notes => "notes",
            Self::Room => "room",
            Self::Map => "map",
            Self::Company => "company",
            Self::Log => "log",
            Self::Palette => "palette",
            Self::Rules => "rules",
            Self::Maintenance => "maintenance",
            Self::Staff => "staff",
            Self::Finance => "finance",
            Self::Research => "research",
            Self::Glossary => "glossary",
            Self::Credits => "credits",
            Self::Feedback => "feedback",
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
        } else if matches!(self, Self::Tutorial | Self::Plans) {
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
    /// Goes into planning mode, or out of it.
    TogglePlanning,
    /// Whether planned things show over the site when not planning.
    SetShowPlans(bool),
    SetShowWeather(bool),
    /// Replaces the notes kept for every game.
    SetNotes(Vec<(String, String)>),
    /// Replaces the keys of the keyboard actions.
    SetKeys(crate::keys::Keys),
    Toggle(Screen),
    Close(Screen),
    /// Opens a window, or brings it to the front.
    Open(Screen),
    PickTool(Option<Tool>),
    SetRemove(bool),
    SetLanguage(Option<String>),
    SetPauseOnJoin(bool),
    SetTurnWith(crate::settings::TurnWith),
    SetRoomNames(crate::settings::RoomNames),
    SetGraphics(crate::options::Graphics),
    SetAutosave(crate::options::Autosave),
    SetAlerts(crate::options::Alerts),
    SetVision(crate::options::Vision),
    /// The width of the names in the rack window, or none to fit them.
    SetRackNames(Option<u16>),
    /// A currency by its ID, or none to follow the computer.
    SetCurrency(Option<String>),
    SetUnits(Option<Units>),
    /// Which mods are wanted from the next start.
    SetMods(Choice),
    /// Shows the arrays of a delivered server, or of the design being
    /// built.
    ShowArrays(Option<u32>),
    /// Shows how worn the drives of a server are, or all of them.
    ShowDrives(Option<u32>),
    /// Shows the Parts tab of the Servers window, on one kind of part.
    ShowParts(&'static str),
    /// Shows the folders inside one, to choose where saves go.
    Browse(std::path::PathBuf),
    /// A folder for saves, or none for the usual one.
    SetSavesFolder(Option<std::path::PathBuf>),
    /// Closes the game and starts it again.
    RestartGame,
    /// Turns the view to a tile.
    LookAt((i32, i32)),
    /// Something for the simulation to do.
    Issue(Command),
    /// Opens a web address in the browser.
    OpenLink(String),
    /// Something to do with the library of blueprints or the workbench.
    Blueprint(BlueprintAction),
    /// Puts a blueprint down, with the command that does it.
    PlaceBlueprint(Box<Command>),
    /// Confirms a move of an area.
    MoveArea(Box<Command>),
    /// Begin again from the start with this ID, on the mains of a region.
    NewGame {
        start: Id,
        region: Id,
        /// Where on the map, if the player picked a city.
        place: Option<Id>,
        setup: new_game::Setup,
        /// The company's name and the first site's.
        names: (String, String),
    },
    /// Begins a new game in the first of the ways to begin, with the tutorial.
    StartTutorial {
        start: Id,
        region: Id,
        place: Option<Id>,
        names: (String, String),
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
    /// Colors the floor by how warm the air is.
    SetHeatMap(bool),
    /// The size of the interface in percent, or to follow the display.
    SetScale(Option<u16>),
    /// Settles on a size that was on trial, or goes back.
    KeepScale,
    RevertScale,
    Update(UpdateAction),
    /// Changes how the game sounds.
    SetSound(SoundSettings),
    Jukebox(Deck),
    /// A button of the main menu or the pause menu.
    Menu(MenuChoice),
    Quit,
}

/// The state of the game that the interface shows.
/// A room's name, where it is to be written on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomTag {
    pub at: (i32, i32),
    pub name: String,
    pub color: Option<u8>,
}

pub struct Info {
    /// How a rack being placed is turned, which its hint tells.
    pub turn_with: crate::settings::TurnWith,
    /// The menu that is up over everything, if one is.
    pub menu: Option<Menu>,
    /// Whether there is a save to carry on from.
    pub can_continue: bool,
    pub jukebox: Jukebox,
    pub date: String,
    pub cash: String,
    pub levels: Levels,
    /// How many clients a higher network level would give a VLAN each.
    pub to_separate: usize,
    /// What was picked, where none follows the computer.
    pub currency_choice: Option<String>,
    pub units_choice: Option<Units>,
    pub speed: Speed,
    pub walls: WallMode,
    pub day_night: bool,
    pub heat: bool,
    pub scale_choice: Option<u16>,
    /// The language by its code, or none to follow the computer.
    pub language: Option<String>,
    pub pause_on_join: bool,
    pub room_names: crate::settings::RoomNames,
    pub graphics: crate::options::Graphics,
    pub autosave: crate::options::Autosave,
    pub alerts: crate::options::Alerts,
    /// The cash in hand, for what a purchase would leave.
    pub money: opendc_sim::Money,
    pub vision: crate::options::Vision,
    /// The frames a second drawn lately, if it is to be shown.
    pub fps: Option<u16>,
    /// The sizes the screen can be set to.
    pub screen_sizes: Vec<(u32, u32)>,
    /// Where on the screen each room's name goes.
    pub room_tags: Vec<RoomTag>,
    pub rack_names: Option<u16>,
    /// The size in use, in percent.
    pub scale_percent: u16,
    /// Seconds left to settle on a size that is on trial.
    pub scale_trial: Option<u32>,
    /// The name of the plan in hand, while in planning mode.
    pub planning: Option<String>,
    pub show_plans: bool,
    /// Whether the weather shows in the bottom bar.
    pub show_weather: bool,
    /// The notes kept for every game, as title and text.
    pub global_notes: Vec<(String, String)>,
    /// The keys of every keyboard action.
    pub keys: crate::keys::Keys,
    /// Where on the screen to label each plan, in interface pixels.
    pub plan_tags: Vec<(u32, (i32, i32))>,
    /// The tile under the pointer.
    pub tile: Option<(i32, i32)>,
    pub tool: Option<Tool>,
    pub remove: bool,
    /// What there is to say about a cable that is lit up.
    pub shown: Option<String>,
    /// What the tool would do here: its price and any new trench.
    pub quote: Option<(Quote, Option<usize>)>,
    /// What a move would do to cables.
    pub moving: Option<MoveReport>,
    /// Why the last thing asked for was refused.
    pub refused: Option<CommandError>,
    /// News of a save or a load, and whether it failed.
    pub notice: Option<(String, bool)>,
    /// Whether the key for picking several things is held: Ctrl, or Cmd on a
    /// Mac.
    pub picking: bool,
    /// The pointer, in interface pixels, while it is on the world.
    pub pointer: Option<(i32, i32)>,
}

/// The game that the windows look into.
pub struct World<'a> {
    /// The content as shown, with names and descriptions in the player's
    /// language ([`Hud::set_language`]).
    pub registry: &'a Registry,
    /// The game on show: while planning, the site as it would be.
    pub game: &'a GameState,
    /// The game as it is.
    pub real: &'a GameState,
}

impl World<'_> {
    /// The same, looking at nothing but what is built.
    fn built(&self) -> Self {
        World {
            registry: self.registry,
            game: self.real,
            real: self.real,
        }
    }
}

enum Line {
    Heading(String),
    Text(String),
    Problem(String),
    Gap,
}

pub struct Hud {
    strings: Strings,
    /// Trays are hidden, so a click passes through them to what is beneath.
    pub trays_hidden: bool,
    /// The same for the new game window.
    new_game_levels: bool,
    categories: Vec<Category>,
    category: usize,
    /// The chosen part in each category.
    chosen: Vec<usize>,
    /// What is typed and picked above each long list.
    finds: finder::Finds,
    mod_report: Vec<Line>,
    mod_problems: usize,
    pub(crate) mods: mods::ModsState,
    pub(crate) trouble: trouble::TroubleState,
    build_items: Vec<build::BuildItem>,
    /// The page of the build window on show, and the tool it last followed.
    build_page: usize,
    build_seen: Option<Tool>,
    pub utilities: utilities::UtilitiesState,
    pub cooling: cooling::CoolingState,
    pub servers: servers::ServersState,
    pub inventory: inventory::InventoryState,
    pub racks: rack::RackState,
    pub bulk: bulk::BulkState,
    power: power::PowerState,
    arrays: arrays::ArraysState,
    drives: drives::DrivesState,
    netbuild: netbuild::NetBuildState,
    pub business: business::BusinessState,
    pub saves: saves::SavesState,
    music: music::MusicState,
    notes: notes::NotesState,
    map: map::MapState,
    company: company::CompanyState,
    /// The city picked for the next new game, if any.
    pub place: Option<Id>,
    rooms: rooms::RoomsState,
    customize: customize::CustomizeState,
    pub settings: settings::SettingsState,
    keybinds: keybinds::KeybindsState,
    log: log::LogState,
    rules: rules::RulesState,
    palette: palette::PaletteState,
    maintenance: maintenance::MaintenanceState,
    glossary: glossary::GlossaryState,
    pub(crate) feedback: feedback::FeedbackState,
    plans: plans::PlansState,
    blueprints: blueprints::BlueprintsState,
    tutorial: tutorial::TutorialState,
    pub updates: updates::UpdatesState,
    /// What is in the box for the size of the interface, and whether it was
    /// being typed in.
    scale_text: String,
    scale_typed: bool,
    /// The cable whose way is lit up in the world.
    pub shown_link: Option<u32>,
    /// The region picked for the next new game.
    pub region: Id,
    /// How it is to be played.
    pub(crate) setup: new_game::Setup,
    /// What the company and its first site are to be called, and the seed.
    pub(crate) naming: new_game::Naming,
    /// What the catalog says about each part.
    parts: BTreeMap<Id, catalog::Item>,
    /// Every currency's ID and name, cheapest unit last.
    currencies: Vec<(String, String)>,
    /// The browser demo: nothing about saving is offered.
    pub demo: bool,
}

/// Text of one color per row, in a scrolling area.
fn text_area(pass: &mut Pass<'_>, id: WidgetId, rect: Rect, rows: &[(String, Rgba)]) {
    pass.list(id, rect, Font::LINE, rows.len(), None, |pass, i, row, _| {
        let (text, color) = &rows[i];
        pass.text(row.x + 3, row.y + 2, text, *color);
    });
}

/// Wrapped text at the top of an area.
fn wrapped_text(pass: &mut Pass<'_>, area: Rect, text: &str) {
    let lines = pass.font().wrap(text, area.w - 4);
    for (i, line) in lines.iter().enumerate() {
        let y = area.y + 2 + Font::LINE * i as i32;
        pass.text(area.x + 2, y, line, theme::TEXT);
    }
}

/// Wraps text to an area that may have a scrollbar.
fn wrapped(pass: &Pass<'_>, rect: Rect, text: &str, color: Rgba, rows: &mut Vec<(String, Rgba)>) {
    let lines = pass.font().wrap(text, rect.w - 18);
    rows.extend(lines.into_iter().map(|line| (line, color)));
}

const KINDS: WidgetId = WidgetId("catalog.kinds", 0);
const PARTS: WidgetId = WidgetId("catalog.parts", 0);
const DETAILS: WidgetId = WidgetId("catalog.details", 0);

/// The currencies by name, the usual one first.
fn currencies(registry: &Registry) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = registry
        .currency
        .iter()
        .map(|(id, entry)| (id.to_string(), entry.name.clone()))
        .collect();
    all.sort_by_key(|(id, name)| (id != crate::locale::BASE_CURRENCY, name.clone()));
    all
}

impl Hud {
    /// Changes the language of the text, which is the computer's when none is
    /// given. What the language files do not have is shown in English. Gives
    /// back the content as the interface shows it, with the names and
    /// descriptions in that language ([`Registry::shown_in`]), for the
    /// [`World`] it is given from now on.
    #[must_use]
    pub fn set_language(&mut self, registry: &Registry, language: Option<&str>) -> Registry {
        let code = language.unwrap_or_else(|| crate::locale::language_of_this_computer());
        let shown = registry.shown_in(code);
        self.strings = Strings::new(registry, code);
        self.show_afresh(&shown);
        self.chosen = vec![0; self.categories.len()];
        self.category = 0;
        self.currencies = currencies(&shown);
        shown
    }

    pub fn new(outcome: &LoadOutcome, unreadable: &[String]) -> Self {
        let registry: &Registry = &outcome.registry;
        let strings = Strings::new(registry, "en");
        let categories = catalog::build(registry, &strings);
        let mod_report = mods::report(outcome, unreadable, &strings);
        Self {
            trays_hidden: false,
            chosen: vec![0; categories.len()],
            categories,
            category: 0,
            finds: finder::Finds::default(),
            new_game_levels: false,
            mod_problems: unreadable.len() + outcome.report.disabled.len(),
            mod_report,
            mods: mods::ModsState::default(),
            trouble: trouble::TroubleState::default(),
            build_items: build::items(registry, &strings),
            build_page: 1,
            build_seen: None,
            utilities: utilities::UtilitiesState::default(),
            cooling: cooling::CoolingState::default(),
            servers: servers::ServersState::default(),
            inventory: inventory::InventoryState::default(),
            racks: rack::RackState::default(),
            bulk: Default::default(),
            power: power::PowerState::default(),
            arrays: arrays::ArraysState::default(),
            drives: drives::DrivesState::default(),
            netbuild: netbuild::NetBuildState::default(),
            business: business::BusinessState::default(),
            saves: saves::SavesState::playing(registry.fingerprint(), &outcome.report),
            tutorial: tutorial::TutorialState::default(),
            music: music::MusicState::default(),
            notes: notes::NotesState::default(),
            map: map::MapState::default(),
            company: company::CompanyState::default(),
            place: None,
            rooms: rooms::RoomsState::default(),
            customize: customize::CustomizeState::default(),
            settings: settings::SettingsState::default(),
            keybinds: keybinds::KeybindsState::default(),
            log: log::LogState::default(),
            rules: rules::RulesState::default(),
            palette: palette::PaletteState::default(),
            maintenance: maintenance::MaintenanceState::default(),
            glossary: glossary::GlossaryState::default(),
            feedback: feedback::FeedbackState::default(),
            plans: Default::default(),
            blueprints: Default::default(),
            updates: updates::UpdatesState::default(),
            scale_text: String::new(),
            scale_typed: false,
            shown_link: None,
            region: usual_region(),
            setup: new_game::Setup::default(),
            naming: new_game::Naming::default(),
            parts: catalog::by_id(registry, &strings),
            currencies: currencies(registry),
            demo: false,
            strings,
        }
    }

    /// Writes out afresh what holds money or lengths, after a change of
    /// currency or units.
    pub fn show_afresh(&mut self, registry: &Registry) {
        self.categories = catalog::build(registry, &self.strings);
        self.parts = catalog::by_id(registry, &self.strings);
        self.build_items = build::items(registry, &self.strings);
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
        self.keybinds.keys.clone_from(&info.keys);
        let racks_open = pass.windows().contains(&Screen::Rack.id());
        if !racks_open {
            // A move that was not finished is forgotten with the window.
            self.racks.moving = None;
        }
        if let Some(menu) = info.menu {
            self.menu_buttons(pass, menu, info, &mut actions);
        } else {
            self.toolbar(pass, art, info, &mut actions);
            self.record_messages(info, world);
            if !pass.windows().contains(&Screen::Palette.id()) {
                self.palette.active = false;
            }
            self.status_bar(pass, info, world);
            self.paint_strip(pass, world, &mut actions);
            self.plans.faint = info.show_plans && info.planning.is_none();
            self.plans.on = info.planning.is_some();
            if let Some(plan) = &info.planning {
                // With its window closed, planning mode needs a way back to it.
                if !pass.windows().contains(&Screen::Plans.id()) {
                    self.plan_return(pass, plan, &mut actions);
                }
            } else if info.show_plans {
                self.plan_tags(pass, info, world, &mut actions);
            }
            self.room_tags(pass, info);
            self.show_fps(pass, info);
            if !pass.windows().contains(&Screen::Blueprints.id()) {
                self.blueprint_return(pass, &mut actions);
            }
        }
        for id in pass.windows() {
            let Some(screen) = Screen::ALL.into_iter().find(|s| s.id() == id) else {
                continue;
            };
            match screen {
                Screen::Build => self.build_window(pass, info, world, &mut actions),
                Screen::Utilities => self.utilities_window(pass, world, &mut actions),
                Screen::Servers => self.servers_window(pass, world, &mut actions),
                Screen::Rack => self.rack_window(pass, info, world, &mut actions),
                Screen::Inventory => self.inventory_window(pass, world, &mut actions),
                Screen::Power => self.power_window(pass, world, &mut actions),
                Screen::NewGame => self.new_game_window(pass, world, &mut actions),
                Screen::Catalog => self.catalog_window(pass, world),
                Screen::Mods => self.mods_window(pass, &mut actions),
                Screen::Problems => self.problems_window(pass, world, &mut actions),
                Screen::Why => self.why_window(pass, world, &mut actions),
                Screen::Settings => self.settings_window(pass, info, world, &mut actions),
                Screen::KeepScale => self.keep_scale_window(pass, info, &mut actions),
                // The company and its readings are never the planned ones.
                Screen::Business | Screen::Staff | Screen::Finance | Screen::Research => {
                    self.business_window(pass, screen, &world.built(), &mut actions);
                }
                Screen::Monitor => self.monitor_window(pass, &world.built()),
                Screen::Saves => self.saves_window(pass, &mut actions),
                Screen::Tutorial => self.tutorial_window(pass, &mut actions),
                Screen::Arrays => self.arrays_window(pass, world, &mut actions),
                Screen::Drives => self.drives_window(pass, world, &mut actions),
                Screen::Cabling => self.cabling_window(pass, world, &mut actions),
                Screen::Plans => self.plans_window(pass, info, world, &mut actions),
                Screen::Blueprints => self.blueprints_window(pass, world, &mut actions),
                Screen::Cooling => self.cooling_window(pass, world, info.heat, &mut actions),
                Screen::NetBuild => self.netbuild_window(pass, world, &mut actions),
                Screen::Notes => self.notes_window(pass, info, world, &mut actions),
                Screen::Room => self.rooms_window(pass, world, &mut actions),
                Screen::Log => self.log_window(pass, &mut actions),
                Screen::Map => self.map_window(pass, world, &mut actions),
                Screen::Company => self.company_window(pass, &world.built(), &mut actions),
                Screen::Palette => self.palette_window(pass, &mut actions),
                Screen::Rules => self.rules_window(pass, world, &mut actions),
                Screen::Maintenance => {
                    self.maintenance_window(pass, &world.built(), &mut actions);
                }
                Screen::Glossary => self.glossary_window(pass),
                Screen::Credits => self.credits_window(pass),
                Screen::Feedback => self.feedback_window(pass, info, world, &mut actions),
            }
        }
        let open = pass.windows().contains(&Screen::Notes.id());
        self.keep_notes(open, info, &mut actions);
        self.show_arrays(&mut actions);
        self.show_drives(&mut actions);
        self.show_parts(&mut actions);
        self.cost_label(pass, info);
        self.heat_label(pass, info, world);
        actions
    }

    /// What the tool would cost, in words, and whether it is allowed.
    /// The price and what comes with it, and whether there is nothing to be
    /// warned of.
    fn cost_text(
        &self,
        quote: Quote,
        trench: Option<usize>,
        moving: Option<MoveReport>,
        money: Money,
    ) -> (String, bool) {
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
        let mut fine = quote.error.is_none();
        // What is left after paying, with a warning when it is not much.
        if quote.error.is_none() && quote.cost > Money::ZERO {
            let left = money.minus(quote.cost);
            text = format!(
                "{text}. {}",
                self.strings
                    .with("ui.cost.left", &crate::catalog::money(left))
            );
            if left.cents() * 10 < money.cents() {
                text = format!("{text}. {}", self.strings.get("ui.cost.low"));
                fine = false;
            }
        }
        if let Some(report) = moving {
            for line in cable_lines(&self.strings, report) {
                text = format!("{text}. {line}");
            }
            fine &= report.dropped == 0;
        }
        (text, fine)
    }

    /// The price of what the tool would do, beside the pointer.
    fn cost_label(&self, pass: &mut Pass<'_>, info: &Info) {
        let (Some((quote, trench)), Some((x, y))) = (info.quote, info.pointer) else {
            return;
        };
        let (text, allowed) = self.cost_text(quote, trench, info.moving, info.money);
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
        let open = |screen: Screen| (Action::Toggle(screen), false);
        // Each group is set apart by a gap.
        let groups: [&[_]; 6] = [
            &[(icons.settings, "ui.tool.settings", open(Screen::Settings))],
            &[
                (icons.pause, "ui.tool.pause", speed(Speed::Paused)),
                (icons.speeds[0], "ui.tool.speed_1", speed(Speed::Normal)),
                (icons.speeds[1], "ui.tool.speed_2", speed(Speed::Fast)),
                (icons.speeds[2], "ui.tool.speed_3", speed(Speed::Fastest)),
            ],
            // Building the site.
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
                    icons.planning,
                    "ui.tool.planning",
                    (Action::TogglePlanning, info.planning.is_some()),
                ),
                (
                    icons.utilities,
                    "ui.tool.utilities",
                    open(Screen::Utilities),
                ),
                (icons.power, "ui.tool.power", open(Screen::Power)),
                (icons.cooling, "ui.tool.cooling", open(Screen::Cooling)),
                (icons.servers, "ui.tool.servers", open(Screen::Servers)),
                (icons.racks, "ui.tool.racks", open(Screen::Rack)),
                (
                    icons.blueprints,
                    "ui.tool.blueprints",
                    open(Screen::Blueprints),
                ),
                (
                    icons.inventory,
                    "ui.tool.inventory",
                    open(Screen::Inventory),
                ),
            ],
            // Running the company.
            &[
                (icons.business, "ui.tool.business", open(Screen::Business)),
                (icons.staff, "ui.tool.staff", open(Screen::Staff)),
                (icons.finance, "ui.tool.finance", open(Screen::Finance)),
                (icons.research, "ui.tool.research", open(Screen::Research)),
                (icons.company, "ui.tool.company", open(Screen::Company)),
                (icons.globe, "ui.tool.map", open(Screen::Map)),
            ],
            // Keeping watch, and help.
            &[
                (icons.monitor, "ui.tool.monitor", open(Screen::Monitor)),
                (icons.problems, "ui.tool.problems", open(Screen::Problems)),
                (icons.drives, "ui.tool.drives", open(Screen::Drives)),
                (icons.messages, "ui.tool.messages", open(Screen::Log)),
                (icons.catalog, "ui.tool.catalog", open(Screen::Catalog)),
                (icons.notes, "ui.tool.notes", open(Screen::Notes)),
                (
                    icons.help,
                    "ui.tool.tutorial",
                    (Action::Toggle(Screen::Tutorial), self.tutorial.active),
                ),
                (icons.glossary, "ui.tool.glossary", open(Screen::Glossary)),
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
        // On a narrow screen the buttons close up, so that all of them fit.
        let count: i32 = groups.iter().map(|g| g.len() as i32).sum();
        let wide = 3 + count * 19 + (groups.len() as i32 - 1) * 10 <= width;
        let (size, gap) = if wide { (18, 10) } else { (16, 6) };
        let mut x = 3;
        let mut number = 0;
        for group in groups {
            for (icon, tip, (action, on)) in group {
                let top = (TOOLBAR_HEIGHT - size) / 2;
                let rect = Rect::new(x, top, size, size);
                let tip = info.keys.relabel(&self.strings.get(tip));
                if pass.icon_button(WidgetId("tool", number), rect, *icon, *on, &tip) {
                    actions.push(action.clone());
                }
                x += size + 1;
                number += 1;
            }
            x += gap;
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
        // Where the money comes and goes, in a month as things stand.
        let game = world.real;
        let figure = |m: Money| crate::catalog::money(m);
        let mut tip = self.strings.get("ui.status.cash_tip");
        for value in [
            figure(game.business().monthly_sales()),
            figure(game.business().monthly_wages(world.registry)),
            figure(game.campus().monthly_fees()),
        ] {
            tip = tip.replacen("{}", &value, 1);
        }
        let rect = Rect::new(cash_x - 2, top, width - cash_x + 2, STATUS_HEIGHT);
        pass.region(WidgetId("status.cash", 0), rect, &tip);
        // The middle shows the most important thing to say.
        let message = if let Some((quote, trench)) = info.quote {
            let (text, allowed) = self.cost_text(quote, trench, info.moving, info.money);
            let color = if allowed { theme::TEXT } else { theme::WARNING };
            Some((text, color))
        } else if let Some(error) = info.refused {
            Some((self.strings.get(error.key()), theme::WARNING))
        } else if let Some(plan) = info.planning.as_ref().filter(|_| info.tool.is_none()) {
            let text = self.strings.with("ui.status.planning", plan);
            Some((text, theme::HEADING))
        } else if matches!(info.tool, Some(Tool::MoveHookup { .. })) {
            Some((self.strings.get("ui.status.move_hookup"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Lobby)) {
            Some((self.strings.get("ui.status.mark_lobby"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Hookup { .. })) {
            Some((self.strings.get("ui.status.place_hookup"), theme::HEADING))
        } else if matches!(
            info.tool,
            Some(Tool::Place { wall: false, .. } | Tool::Move { wall: false, .. })
        ) {
            let key = format!("ui.status.place_rack.{}", info.turn_with.name());
            Some((self.strings.get(&key), theme::HEADING))
        } else if matches!(
            info.tool,
            Some(Tool::Place { wall: true, .. } | Tool::Move { wall: true, .. })
        ) {
            Some((self.strings.get("ui.status.place_panel"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::SelectArea)) {
            Some((self.strings.get("ui.status.select_area"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Blueprint)) && self.aiming_area() {
            Some((self.strings.get("ui.status.place_area"), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::Blueprint)) {
            let key = format!("ui.status.place_blueprint.{}", info.turn_with.name());
            Some((self.strings.get(&key), theme::HEADING))
        } else if matches!(info.tool, Some(Tool::PickRacks)) {
            Some((self.strings.get("ui.status.pick_racks"), theme::HEADING))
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
        // The weather follows the date, and a message that would run into it
        // moves along.
        let wanted = message
            .as_ref()
            .map_or(0, |(text, _)| pass.font().width(text) + 2 * GAP);
        let mut left = 6 + pass.font().width(&info.date);
        if info.show_weather {
            let span = (left + 2 * GAP, cash_x - GAP);
            left = self.weather_line(pass, world, span, wanted, y);
        }
        if let Some((text, color)) = message {
            let w = pass.font().width(&text);
            let x = ((width - w) / 2).max(left + 2 * GAP);
            let text = pass.font().fit(&text, (cash_x - GAP - x).max(0));
            pass.text(x, y, &text, color);
        }
    }

    fn catalog_window(&mut self, pass: &mut Pass<'_>, world: &World<'_>) {
        let registry = world.registry;
        let reputation = world.game.business().trust(registry);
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

        let column = Rect::new(area.x + 92, area.y, 232, area.h);
        let kind = category.kind;
        let cards = shelf::cards(registry, &self.strings, kind, &category.ids);
        let bar = finder::Bar {
            filters: &shelf::filters(&self.strings, kind),
            sorts: &shelf::sorts(&self.strings, kind),
        };
        let found = finder::find(
            pass,
            &self.strings,
            &mut self.finds,
            &format!("catalog.{kind}"),
            "catalog.find",
            column,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        let mut chosen = self.chosen[self.category];
        if found.changed {
            pass.scroll_to_top(PARTS);
            if let Some(&first) = shown.first()
                && !shown.contains(&chosen)
            {
                chosen = first;
                self.chosen[self.category] = first;
            }
        }
        let at = shown.iter().position(|&i| i == chosen);
        let clicked = pass.list(
            PARTS,
            list,
            12,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, hovered| {
                let i = shown[i];
                let part = &category.parts[i];
                let id = &category.ids[i];
                let locked = !opendc_sim::server::trusted_with(registry, id, reputation);
                if hovered {
                    pass.hint(&part.from);
                }
                let color = if i == chosen {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                let price_width = pass.font().width(&part.price);
                let mut room = row.w - price_width - 12;
                if locked {
                    room -= shelf::LOCK_ROOM;
                    let x = row.right() - price_width - 3 - shelf::LOCK_ROOM;
                    shelf::padlock(pass, x, row.y + 2, color);
                }
                let name = pass.font().fit(&part.name, room);
                pass.text(row.x + 3, row.y + 3, &name, color);
                pass.text(row.right() - price_width - 3, row.y + 3, &part.price, color);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, &self.strings, list);
        }
        if let Some(index) = clicked.map(|i| shown[i])
            && index != chosen
        {
            self.chosen[self.category] = index;
            pass.scroll_to_top(DETAILS);
        }

        let rect = Rect::new(
            column.right() + 4,
            area.y,
            area.right() - column.right() - 4,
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

    /// The money in the bank, or that there is no end to it.
    pub fn cash_text(&self, company: &opendc_sim::Company) -> String {
        if company.unlimited {
            return self.strings.get("ui.status.unlimited");
        }
        crate::catalog::money(company.cash)
    }

    /// A line from the language files, with `value` where it leaves room.
    pub fn text(&self, key: &str, value: &str) -> String {
        self.strings.with(key, value)
    }

    fn keep_scale_window(&self, pass: &mut Pass<'_>, info: &Info, actions: &mut Vec<Action>) {
        let strings = &self.strings;
        let title = strings.get("ui.window.keep_scale");
        let area = pass.window(Screen::KeepScale.id(), &title, theme::TITLE_BLUE);
        let Some(seconds) = info.scale_trial else {
            return;
        };
        let text = strings.with("ui.settings.trial", &seconds.to_string());
        wrapped_text(pass, area, &text);
        let half = (area.w - 2) / 2;
        for (i, (key, action)) in [
            ("ui.settings.keep", Action::KeepScale),
            ("ui.settings.revert", Action::RevertScale),
        ]
        .into_iter()
        .enumerate()
        {
            let x = area.x + (half + 2) * i as i32;
            let rect = Rect::new(x, area.bottom() - 16, half, 16);
            let id = WidgetId("keep_scale", i as u32);
            if pass.button(id, rect, &strings.get(key), false, "") {
                actions.push(action);
            }
        }
    }
}

/// What a move does to cables, in words.
fn cable_lines(strings: &Strings, report: MoveReport) -> Vec<String> {
    [
        ("ui.move.rerun", report.rerun),
        ("ui.move.dropped", report.dropped),
    ]
    .into_iter()
    .filter(|&(_, count)| count > 0)
    .map(|(key, count)| strings.with(key, &count.to_string()))
    .collect()
}

#[cfg(test)]
mod tests;
