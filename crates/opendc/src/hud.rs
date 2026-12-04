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
mod customize;
mod drives;
mod finder;
mod health;
pub mod inventory;
mod keybinds;
mod levels;
mod log;
mod map;
mod mods;
mod monitor;
mod music;
mod netbuild;
mod notes;
mod options;
mod palette;
pub use notes::MOST_GLOBAL as MOST_GLOBAL_NOTES;
pub use rooms::room_tags_of;
mod new_game;
mod plans;
mod pointing;
mod power;
mod rack;
mod rooms;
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
use opendc_sim::plant::MoveReport;
use opendc_sim::{Command, CommandError, GameState, Money, Quote};
use opendc_sim::{Complexity, Levels};
use opendc_ui::{Font, Pass, Rect, Ui, WidgetId, WindowId, theme};

use crate::art::Interface;
use crate::audio::{Deck, Jukebox};
use crate::catalog::{self, Category};
use crate::clock::Speed;
use crate::locale::Units;
use crate::mods::Choice;
use crate::scene::WallMode;
use crate::settings::SoundSettings;
use crate::settings::{SCALE_STEP, TurnWith, nearest_scale};
use crate::strings::Strings;
use crate::tools::Tool;
use crate::update::UpdateAction;

pub use blueprints::{BenchPanel, BlueprintAction};
pub use new_game::{Setup, starts, usual_region};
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
    Updates,
    /// Asks whether to keep a size of the interface that may not be usable.
    KeepScale,
    /// Everything that wants attention.
    Problems,
    /// What one piece of equipment depends on, and where that breaks.
    Why,
    /// How a server's drives are set up.
    Arrays,
    /// The jukebox, and how loud things are.
    Music,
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
    /// Names and colors for the data center.
    Customize,
    /// The world map, to buy land in other places.
    Map,
    /// Every site of the company on one page.
    Company,
    /// How the game is drawn and saved.
    Options,
    /// The keys of every keyboard action.
    Keybinds,
    /// What the status bar said lately.
    Log,
    /// A box to type what to open.
    Palette,
}

impl Screen {
    pub const ALL: [Self; 35] = [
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
        Self::Updates,
        Self::KeepScale,
        Self::Problems,
        Self::Why,
        Self::Arrays,
        Self::Music,
        Self::Drives,
        Self::Cabling,
        Self::Plans,
        Self::Blueprints,
        Self::Cooling,
        Self::NetBuild,
        Self::Notes,
        Self::Room,
        Self::Customize,
        Self::Map,
        Self::Company,
        Self::Options,
        Self::Keybinds,
        Self::Log,
        Self::Palette,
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
            Self::NewGame => (330, 296),
            Self::Saves => (520, 270),
            Self::Tutorial => (250, 236),
            Self::Catalog => (580, 270),
            Self::Mods => (470, 270),
            Self::Settings => (380, 276),
            Self::Updates => (440, 300),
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
            Self::Music => (340, 312),
            Self::Notes => (480, 270),
            Self::Room => (430, 250),
            Self::Customize => (520, 290),
            Self::Map => (632, 322),
            Self::Company => (632, 322),
            Self::Options => (470, 232),
            Self::Keybinds => (360, 300),
            Self::Log => (420, 250),
            Self::Palette => (300, 200),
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
            Self::Updates => "updates",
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
            Self::Music => "music",
            Self::Notes => "notes",
            Self::Room => "room",
            Self::Customize => "customize",
            Self::Map => "map",
            Self::Company => "company",
            Self::Options => "options",
            Self::Keybinds => "keybinds",
            Self::Log => "log",
            Self::Palette => "palette",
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
    SetTurnWith(TurnWith),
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
    },
    /// Begins a new game in the first of the ways to begin, with the tutorial.
    StartTutorial {
        start: Id,
        region: Id,
        place: Option<Id>,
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
    pub turn_with: TurnWith,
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
    /// Whether the settings window shows each area's level.
    levels_shown: bool,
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
    options: options::OptionsState,
    keybinds: keybinds::KeybindsState,
    log: log::LogState,
    palette: palette::PaletteState,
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
    pub fn new(outcome: &LoadOutcome, unreadable: &[String]) -> Self {
        let registry: &Registry = &outcome.registry;
        let strings = Strings::new(registry, "en");
        let categories = catalog::build(registry, &strings);
        let mod_report = mods::report(outcome, unreadable, &strings);
        Self {
            chosen: vec![0; categories.len()],
            categories,
            category: 0,
            finds: finder::Finds::default(),
            levels_shown: false,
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
            options: options::OptionsState::default(),
            keybinds: keybinds::KeybindsState::default(),
            log: log::LogState::default(),
            palette: palette::PaletteState::default(),
            plans: Default::default(),
            blueprints: Default::default(),
            updates: updates::UpdatesState::default(),
            scale_text: String::new(),
            scale_typed: false,
            shown_link: None,
            region: usual_region(),
            setup: new_game::Setup::default(),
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
                Screen::Settings => self.settings_window(pass, info, &mut actions),
                Screen::Updates => self.updates_window(pass, &mut actions),
                Screen::KeepScale => self.keep_scale_window(pass, info, &mut actions),
                // The company and its readings are never the planned ones.
                Screen::Business => self.business_window(pass, &world.built(), &mut actions),
                Screen::Monitor => self.monitor_window(pass, &world.built()),
                Screen::Saves => self.saves_window(pass, &mut actions),
                Screen::Tutorial => self.tutorial_window(pass, &mut actions),
                Screen::Arrays => self.arrays_window(pass, world, &mut actions),
                Screen::Drives => self.drives_window(pass, world, &mut actions),
                Screen::Cabling => self.cabling_window(pass, world, &mut actions),
                Screen::Music => self.music_window(pass, info, &mut actions),
                Screen::Plans => self.plans_window(pass, info, world, &mut actions),
                Screen::Blueprints => self.blueprints_window(pass, world, &mut actions),
                Screen::Cooling => self.cooling_window(pass, world, info.heat, &mut actions),
                Screen::NetBuild => self.netbuild_window(pass, world, &mut actions),
                Screen::Notes => self.notes_window(pass, info, world, &mut actions),
                Screen::Room => self.rooms_window(pass, world, &mut actions),
                Screen::Customize => self.customize_window(pass, info, world, &mut actions),
                Screen::Options => self.options_window(pass, info, &mut actions),
                Screen::Keybinds => self.keybinds_window(pass, info, &mut actions),
                Screen::Log => self.log_window(pass, &mut actions),
                Screen::Map => self.map_window(pass, world, &mut actions),
                Screen::Company => self.company_window(pass, &world.built(), &mut actions),
                Screen::Palette => self.palette_window(pass, &mut actions),
            }
        }
        let open = pass.windows().contains(&Screen::Notes.id());
        self.keep_notes(open, info, &mut actions);
        self.show_arrays(&mut actions);
        self.show_drives(&mut actions);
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
                    icons.planning,
                    "ui.tool.planning",
                    (Action::TogglePlanning, info.planning.is_some()),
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
                    icons.blueprints,
                    "ui.tool.blueprints",
                    (Action::Toggle(Screen::Blueprints), false),
                ),
                (
                    icons.inventory,
                    "ui.tool.inventory",
                    (Action::Toggle(Screen::Inventory), false),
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
                    icons.cooling,
                    "ui.tool.cooling",
                    (Action::Toggle(Screen::Cooling), false),
                ),
                (
                    icons.problems,
                    "ui.tool.problems",
                    (Action::Toggle(Screen::Problems), false),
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
                    icons.music,
                    "ui.tool.music",
                    (Action::Toggle(Screen::Music), false),
                ),
                (
                    icons.notes,
                    "ui.tool.notes",
                    (Action::Toggle(Screen::Notes), false),
                ),
                (
                    icons.globe,
                    "ui.tool.map",
                    (Action::Toggle(Screen::Map), false),
                ),
                (
                    icons.company,
                    "ui.tool.company",
                    (Action::Toggle(Screen::Company), false),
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
                // The demo has nowhere to save to, and no sound.
                let left_out = [Screen::Saves, Screen::Music].map(Action::Toggle);
                if self.demo && left_out.contains(action) {
                    continue;
                }
                let rect = Rect::new(x, 2, 18, 18);
                let tip = info.keys.relabel(&self.strings.get(tip));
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

    fn settings_window(&mut self, pass: &mut Pass<'_>, info: &Info, actions: &mut Vec<Action>) {
        let title = self.strings.get("ui.window.settings");
        let area = pass.window(Screen::Settings.id(), &title, theme::TITLE_BLUE);
        if self.levels_shown {
            self.settings_levels(pass, area, info, actions);
            return;
        }
        self.scale_row(pass, area, info, actions);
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
        let turns = TurnWith::ALL.map(|with| {
            let text = strings.get(&format!("ui.turn_with.{}", with.name()));
            (text, Action::SetTurnWith(with), info.turn_with == with)
        });
        row(pass, 3, "settings.turn", "ui.settings.turn", &turns);
        let y = area.y + 2 + 20 * 4;
        let label = strings.get("ui.settings.complexity");
        pass.text(area.x + 3, y + 4, &label, theme::TEXT);
        let left = area.x + 96;
        // The three levels for everything, and the way to each area's own.
        let width = (area.right() - left) / (Complexity::ALL.len() as i32 + 1);
        let mixed = info.levels.overall().is_none();
        let rect = Rect::new(left + 3 * width, y, width - 1, 16);
        let name = strings.get("ui.levels.by_area");
        let tip = strings.get("ui.levels.by_area.help");
        if pass.button(WidgetId("settings.by_area", 0), rect, &name, mixed, &tip) {
            self.levels_shown = true;
        }
        for (i, complexity) in Complexity::ALL.into_iter().enumerate() {
            let rect = Rect::new(left + i as i32 * width, y, width - 1, 16);
            let key = new_game::complexity_key(complexity);
            let name = strings.get(&format!("ui.complexity.{key}"));
            let tip = strings.get(&format!("ui.complexity.{key}.help"));
            let id = WidgetId("settings.complexity", i as u32);
            let on = info.levels.overall() == Some(complexity);
            if pass.button(id, rect, &name, on, &tip) && !on {
                actions.push(Action::Issue(Command::SetComplexity { complexity }));
            }
        }

        self.money_rows(pass, area, info, actions);
        self.weather_row(pass, area, info, actions);
        let strings = &self.strings;

        // A browser tab keeps nothing, brings itself up to date and is closed
        // by the browser.
        if self.demo {
            let note = strings.get("ui.settings.not_saved");
            pass.text(area.x + 3, area.y + 166, &note, theme::TEXT_SOFT);
            return;
        }
        let updates = Rect::new(area.x, area.bottom() - 18, 80, 16);
        let label = strings.get("ui.settings.updates");
        if pass.button(WidgetId("settings.updates", 0), updates, &label, false, "") {
            actions.push(Action::Open(Screen::Updates));
        }
        let sound = Rect::new(area.x + 82, area.bottom() - 18, 118, 16);
        let label = strings.get("ui.settings.sound");
        if pass.button(WidgetId("settings.sound", 0), sound, &label, false, "") {
            actions.push(Action::Open(Screen::Music));
        }
        let messages = Rect::new(area.x, area.bottom() - 58, 110, 16);
        let label = strings.get("ui.settings.log");
        if pass.button(WidgetId("settings.log", 0), messages, &label, false, "") {
            actions.push(Action::Open(Screen::Log));
        }
        let custom = Rect::new(area.x, area.bottom() - 38, 110, 16);
        let label = strings.get("ui.settings.customize");
        if pass.button(WidgetId("settings.customize", 0), custom, &label, false, "") {
            actions.push(Action::Open(Screen::Customize));
        }
        let more = Rect::new(area.x + 112, area.bottom() - 38, 118, 16);
        let label = strings.get("ui.settings.options");
        if pass.button(WidgetId("settings.options", 0), more, &label, false, "") {
            actions.push(Action::Open(Screen::Options));
        }
        let keys = Rect::new(area.x + 232, area.bottom() - 38, 100, 16);
        let label = strings.get("ui.settings.keys");
        if pass.button(WidgetId("settings.keys", 0), keys, &label, false, "") {
            actions.push(Action::Open(Screen::Keybinds));
        }
        let quit = Rect::new(area.right() - 90, area.bottom() - 18, 90, 16);
        let label = strings.get("ui.settings.quit");
        if pass.button(WidgetId("settings.quit", 0), quit, &label, false, "") {
            actions.push(Action::Quit);
        }
    }

    /// The settings window turned to the level of each area.
    fn settings_levels(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let mut y = area.y + 2;
        for line in pass.font().wrap(&strings.get("ui.levels.help"), area.w - 6) {
            pass.text(area.x + 3, y, &line, theme::TEXT_SOFT);
            y += 10;
        }
        let (chosen, y) =
            levels::level_rows(pass, strings, area, y + 4, "settings.skill", info.levels);
        if let Some((skill, level)) = chosen {
            actions.push(Action::Issue(Command::SetLevel { skill, level }));
        }
        let mut y = y;
        if info.to_separate > 0 && info.levels.network == opendc_sim::Complexity::Technician {
            let text = strings.with("ui.levels.separate", &info.to_separate.to_string());
            for line in pass.font().wrap(&text, area.w - 6) {
                pass.text(area.x + 3, y + 4, &line, theme::TEXT_SOFT);
                y += 10;
            }
        }
        let back = Rect::new(area.x + 3, y + 4, 90, 16);
        let name = strings.get("ui.levels.back");
        if pass.button(WidgetId("settings.back", 0), back, &name, false, "") {
            self.levels_shown = false;
        }
    }

    /// The currency, picked by stepping through them, and the units.
    fn money_rows(&self, pass: &mut Pass<'_>, area: Rect, info: &Info, actions: &mut Vec<Action>) {
        let strings = &self.strings;
        let left = area.x + 96;
        let auto = strings.get("ui.settings.auto");
        let auto_help = strings.get("ui.settings.auto.help");

        let y = area.y + 2 + 20 * 5;
        let label = strings.get("ui.settings.currency");
        pass.text(area.x + 3, y + 4, &label, theme::TEXT);
        let following = info.currency_choice.is_none();
        let rect = Rect::new(left, y, 70, 16);
        let id = WidgetId("settings.currency", 0);
        if pass.button(id, rect, &auto, following, &auto_help) && !following {
            actions.push(Action::SetCurrency(None));
        }
        let count = self.currencies.len();
        let at = info
            .currency_choice
            .as_ref()
            .and_then(|id| self.currencies.iter().position(|(c, _)| c == id));
        let help = strings.get("ui.settings.currency.help");
        for (i, (arrow, x, step)) in [
            ("<", left + 74, count.saturating_sub(1)),
            (">", area.right() - 18, 1),
        ]
        .into_iter()
        .enumerate()
        {
            let id = WidgetId("settings.currency", 1 + i as u32);
            if pass.button(id, Rect::new(x, y, 17, 16), arrow, false, &help) && count > 0 {
                // Stepping from the computer's choice starts at an end.
                let next = at.map_or(if i == 0 { count - 1 } else { 0 }, |at| (at + step) % count);
                actions.push(Action::SetCurrency(Some(self.currencies[next].0.clone())));
            }
        }
        // What is in use, and what a thousand comes to in it.
        let thousand = crate::catalog::money(Money::from_units(1000));
        let text = match at {
            Some(at) => format!("{}  ({thousand})", self.currencies[at].1),
            None => thousand,
        };
        let room = area.right() - 22 - (left + 95);
        let text = pass.font().fit(&text, room);
        let x = left + 95 + (room - pass.font().width(&text)) / 2;
        pass.text(x, y + 4, &text, theme::TEXT);

        let y = y + 20;
        let label = strings.get("ui.settings.units");
        pass.text(area.x + 3, y + 4, &label, theme::TEXT);
        let choices = [None, Some(Units::Metric), Some(Units::Imperial)];
        let width = (area.right() - left) / choices.len() as i32;
        for (i, choice) in choices.into_iter().enumerate() {
            let rect = Rect::new(left + i as i32 * width, y, width - 1, 16);
            let (name, tip) = match choice {
                None => (auto.clone(), auto_help.as_str()),
                Some(units) => (strings.get(&format!("ui.settings.{}", units.name())), ""),
            };
            let id = WidgetId("settings.units", i as u32);
            let on = info.units_choice == choice;
            if pass.button(id, rect, &name, on, tip) && !on {
                actions.push(Action::SetUnits(choice));
            }
        }
    }

    /// The size of the interface: following the display, or typed in.
    /// A line from the language files, with `value` where it leaves room.
    pub fn text(&self, key: &str, value: &str) -> String {
        self.strings.with(key, value)
    }

    fn scale_row(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let y = area.y + 2;
        pass.text(
            area.x + 3,
            y + 4,
            &strings.get("ui.settings.scale"),
            theme::TEXT,
        );
        let left = area.x + 96;
        let auto = Rect::new(left, y, 70, 16);
        let on = info.scale_choice.is_none();
        let label = strings.get("ui.settings.auto");
        if pass.button(WidgetId("settings.scale", 0), auto, &label, on, "") && !on {
            actions.push(Action::SetScale(None));
        }
        let step = |pass: &mut Pass<'_>, i: u32, x: i32, label: &str, by: i32| {
            let rect = Rect::new(x, y, 18, 16);
            if !pass.button(WidgetId("settings.scale", i), rect, label, false, "") {
                return None;
            }
            let next = i32::from(info.scale_percent) + by;
            Some(nearest_scale(next.max(0) as u32))
        };
        let down = step(pass, 1, left + 76, "-", -i32::from(SCALE_STEP));
        let field = Rect::new(left + 96, y + 1, 40, 14);
        let up = step(pass, 2, left + 154, "+", i32::from(SCALE_STEP));
        if let Some(percent) = down.or(up) {
            actions.push(Action::SetScale(Some(percent)));
        }
        let tip = strings.get("ui.settings.scale_help");
        let id = WidgetId("settings.scale_text", 0);
        let typing = pass.text_field(id, field, &mut self.scale_text, 3, &tip);
        pass.text(field.right() + 3, y + 4, "%", theme::TEXT);
        if typing {
            // Taking up the box empties it, ready for a new size.
            if !std::mem::replace(&mut self.scale_typed, true) {
                self.scale_text.clear();
            }
            self.scale_text.retain(|c| c.is_ascii_digit());
        } else {
            // What was typed takes hold on leaving the box.
            if std::mem::take(&mut self.scale_typed)
                && let Ok(percent) = self.scale_text.parse()
            {
                let percent = nearest_scale(percent);
                if percent != info.scale_percent || info.scale_choice.is_none() {
                    actions.push(Action::SetScale(Some(percent)));
                }
            }
            self.scale_text = info.scale_percent.to_string();
        }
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
