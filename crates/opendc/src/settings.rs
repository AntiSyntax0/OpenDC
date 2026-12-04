//! What the player has chosen, kept in a file beside their saves, so that it
//! outlasts updates. The game that wrote a file may be newer or older than the
//! one that reads it, so anything not understood is passed over.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::keys::Keys;
use crate::locale::Units;
use crate::mods::Choice;
use crate::scene::WallMode;
use crate::update::{Channel, CheckMode, UpdateSettings, parse_repo};

/// The smallest and largest size of the interface, and the step between, in
/// percent. At 100 one pixel of the interface is one pixel of the screen.
pub const SCALE_RANGE: (u16, u16) = (50, 500);
pub const SCALE_STEP: u16 = 10;
/// Larger files than this are not settings.
const MOST_BYTES: u64 = 64 * 1024;

/// How a rack that is about to be placed is turned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnWith {
    /// R turns it a quarter, and Shift and R the other way.
    #[default]
    KeyR,
    /// Q and E turn it, in place of turning the view while it is in hand.
    QAndE,
    /// Its front goes to the side of the tile nearest the pointer.
    Pointer,
}

impl TurnWith {
    pub const ALL: [Self; 3] = [Self::KeyR, Self::QAndE, Self::Pointer];

    pub fn name(self) -> &'static str {
        match self {
            Self::KeyR => "r",
            Self::QAndE => "q_e",
            Self::Pointer => "pointer",
        }
    }
}

/// How the names of rooms show on the site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoomNames {
    /// Written on the floor.
    #[default]
    Floor,
    /// On a sign, in the room's color.
    Sign,
    Off,
}

impl RoomNames {
    pub const ALL: [Self; 3] = [Self::Floor, Self::Sign, Self::Off];

    pub fn name(self) -> &'static str {
        match self {
            Self::Floor => "floor",
            Self::Sign => "sign",
            Self::Off => "off",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The size of the interface in percent, or none to follow the display.
    pub ui_scale: Option<u16>,
    pub walls: WallMode,
    pub day_night: bool,
    pub turn_with: TurnWith,
    pub room_names: RoomNames,
    pub graphics: crate::options::Graphics,
    pub autosave: crate::options::Autosave,
    pub alerts: crate::options::Alerts,
    pub vision: crate::options::Vision,
    /// Whether planned things show over the site when not planning.
    pub show_plans: bool,
    /// Whether the weather shows in the bottom bar.
    pub weather: bool,
    /// The width of the names in the rack window, or none to fit the longest.
    pub rack_names: Option<u16>,
    /// The currency money is shown in, or none to follow the computer.
    pub currency: Option<String>,
    /// How lengths are shown, or none to follow the computer.
    pub units: Option<Units>,
    /// The language of the interface by its code, or none to follow the
    /// computer.
    pub language: Option<String>,
    /// Whether a game that is begun or loaded starts with the clock stopped.
    pub pause_on_join: bool,
    /// A folder of the player's choosing for saves, such as one that is kept
    /// in step between computers.
    pub saves_folder: Option<String>,
    pub sound: SoundSettings,
    /// Notes kept for every game, as title and text.
    pub notes: Vec<(String, String)>,
    /// The keys of every keyboard action.
    pub keys: Keys,
    /// Which mods are wanted.
    pub mods: Choice,
    pub updates: UpdateSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_scale: None,
            walls: WallMode::default(),
            day_night: true,
            turn_with: TurnWith::default(),
            room_names: RoomNames::default(),
            graphics: crate::options::Graphics::default(),
            autosave: crate::options::Autosave::default(),
            alerts: crate::options::Alerts::default(),
            vision: crate::options::Vision::default(),
            show_plans: true,
            weather: true,
            rack_names: None,
            currency: None,
            units: None,
            language: None,
            pause_on_join: false,
            saves_folder: None,
            sound: SoundSettings::default(),
            notes: Vec::new(),
            keys: Keys::default(),
            mods: Choice::default(),
            updates: UpdateSettings::default(),
        }
    }
}

/// How loud the game is, and what is heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundSettings {
    /// Volumes from 0 to 100.
    pub music: u8,
    pub effects: u8,
    /// How loud everything is, from 0 to 100: what each volume is multiplied
    /// by.
    pub master: u8,
    /// Whether the main menu has music.
    pub menu_music: bool,
    pub music_on: bool,
    pub effects_on: bool,
    pub shuffle: bool,
    /// Everything is silent while the window is not the one in use.
    pub mute_unfocused: bool,
    /// Kinds of music that are left out, by name.
    pub moods_off: BTreeSet<String>,
    /// Tracks that are left out, by key.
    pub tracks_off: BTreeSet<String>,
    /// Kinds of effects that are left out, by name.
    pub effects_off: BTreeSet<String>,
    /// How loud each kind of effect is, as a percent, where not full.
    pub mix: std::collections::BTreeMap<String, u8>,
}

impl Default for SoundSettings {
    /// Everything on, and quietly.
    fn default() -> Self {
        Self {
            music: 40,
            effects: 40,
            master: 100,
            menu_music: true,
            music_on: true,
            effects_on: true,
            shuffle: true,
            mute_unfocused: false,
            moods_off: BTreeSet::new(),
            tracks_off: BTreeSet::new(),
            effects_off: BTreeSet::new(),
            mix: Default::default(),
        }
    }
}

impl SoundSettings {
    fn read(table: &toml::Table) -> Self {
        let mut sound = Self::default();
        let volume = |key: &str, usual: u8| {
            let found = table.get(key).and_then(toml::Value::as_integer);
            found.map_or(usual, |v| v.clamp(0, 100) as u8)
        };
        sound.music = volume("music", sound.music);
        sound.effects = volume("effects", sound.effects);
        let switch = |key: &str, usual: bool| {
            let found = table.get(key).and_then(toml::Value::as_bool);
            found.unwrap_or(usual)
        };
        sound.menu_music = switch("menu_music", sound.menu_music);
        // Files from before the master volume could silence everything.
        if switch("muted", false) {
            sound.master = 0;
        }
        sound.master = volume("master", sound.master);
        sound.music_on = switch("music_on", sound.music_on);
        sound.effects_on = switch("effects_on", sound.effects_on);
        sound.shuffle = switch("shuffle", sound.shuffle);
        sound.mute_unfocused = switch("mute_unfocused", sound.mute_unfocused);
        let list = |key: &str| {
            let found = table.get(key).and_then(toml::Value::as_array);
            let texts = found.into_iter().flatten().filter_map(toml::Value::as_str);
            texts.map(str::to_owned).collect()
        };
        sound.moods_off = list("moods_off");
        sound.tracks_off = list("tracks_off");
        sound.effects_off = list("effects_off");
        if let Some(mix) = table.get("mix").and_then(toml::Value::as_table) {
            for (name, value) in mix {
                if let Some(v) = value.as_integer().and_then(|v| u8::try_from(v).ok())
                    && v < 100
                {
                    sound.mix.insert(name.clone(), v);
                }
            }
        }
        sound
    }

    fn write(&self) -> toml::Table {
        let mut table = toml::Table::new();
        table.insert("music".into(), i64::from(self.music).into());
        table.insert("effects".into(), i64::from(self.effects).into());
        table.insert("master".into(), i64::from(self.master).into());
        table.insert("menu_music".into(), self.menu_music.into());
        table.insert("music_on".into(), self.music_on.into());
        table.insert("effects_on".into(), self.effects_on.into());
        table.insert("shuffle".into(), self.shuffle.into());
        table.insert("mute_unfocused".into(), self.mute_unfocused.into());
        if !self.mix.is_empty() {
            let mix = self
                .mix
                .iter()
                .map(|(k, v)| (k.clone(), i64::from(*v).into()));
            table.insert("mix".into(), toml::Value::Table(mix.collect()));
        }
        for (key, set) in [
            ("moods_off", &self.moods_off),
            ("tracks_off", &self.tracks_off),
            ("effects_off", &self.effects_off),
        ] {
            let texts = set.iter().map(|t| t.as_str().into()).collect();
            table.insert(key.into(), toml::Value::Array(texts));
        }
        table
    }

    /// The volumes in force, music then effects.
    pub fn volumes(&self) -> (u8, u8) {
        let heard = |on: bool, volume: u8| {
            if on {
                (u16::from(volume) * u16::from(self.master.min(100)) / 100) as u8
            } else {
                0
            }
        };
        (
            heard(self.music_on, self.music),
            heard(self.effects_on, self.effects),
        )
    }
}

/// The nearest size of the interface that can be had.
pub fn nearest_scale(percent: u32) -> u16 {
    let step = u32::from(SCALE_STEP);
    let rounded = percent.saturating_add(step / 2) / step * step;
    rounded.clamp(SCALE_RANGE.0.into(), SCALE_RANGE.1.into()) as u16
}

const WALLS: [WallMode; 3] = [WallMode::Cutaway, WallMode::Full, WallMode::Hidden];

impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        let Ok(table) = text.parse::<toml::Table>() else {
            log::warn!("the settings file is damaged; using the usual settings");
            return settings;
        };
        if let Some(percent) = table.get("ui_scale").and_then(toml::Value::as_integer) {
            settings.ui_scale = u32::try_from(percent).ok().map(nearest_scale);
        }
        if let Some(name) = table.get("walls").and_then(toml::Value::as_str)
            && let Some(mode) = WALLS.into_iter().find(|m| m.name() == name)
        {
            settings.walls = mode;
        }
        if let Some(on) = table.get("day_night").and_then(toml::Value::as_bool) {
            settings.day_night = on;
        }
        if let Some(name) = table.get("turn_with").and_then(toml::Value::as_str)
            && let Some(with) = TurnWith::ALL.into_iter().find(|t| t.name() == name)
        {
            settings.turn_with = with;
        }
        if let Some(name) = table.get("room_names").and_then(toml::Value::as_str)
            && let Some(mode) = RoomNames::ALL.into_iter().find(|m| m.name() == name)
        {
            settings.room_names = mode;
        }
        if let Some(on) = table.get("show_plans").and_then(toml::Value::as_bool) {
            settings.show_plans = on;
        }
        if let Some(on) = table.get("weather").and_then(toml::Value::as_bool) {
            settings.weather = on;
        }
        if let Some(width) = table.get("rack_names").and_then(toml::Value::as_integer) {
            settings.rack_names = u16::try_from(width).ok();
        }
        if let Some(id) = table.get("currency").and_then(toml::Value::as_str)
            && id.parse::<opendc_data::Id>().is_ok()
        {
            settings.currency = Some(id.to_owned());
        }
        if let Some(name) = table.get("units").and_then(toml::Value::as_str) {
            settings.units = Units::ALL.into_iter().find(|u| u.name() == name);
        }
        if let Some(code) = table.get("language").and_then(toml::Value::as_str) {
            settings.language = crate::locale::LANGUAGES
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(c, _)| (*c).to_owned());
        }
        if let Some(on) = table.get("pause_on_join").and_then(toml::Value::as_bool) {
            settings.pause_on_join = on;
        }
        if let Some(path) = table.get("saves_folder").and_then(toml::Value::as_str)
            && !path.is_empty()
        {
            settings.saves_folder = Some(path.to_owned());
        }
        if let Some(graphics) = table.get("graphics").and_then(toml::Value::as_table) {
            settings.graphics = crate::options::Graphics::read(graphics);
        }
        settings.alerts = crate::options::Alerts::read(&table);
        settings.vision = crate::options::Vision::read(&table);
        if let Some(autosave) = table.get("autosave").and_then(toml::Value::as_table) {
            settings.autosave = crate::options::Autosave::read(autosave);
        }
        if let Some(sound) = table.get("sound").and_then(toml::Value::as_table) {
            settings.sound = SoundSettings::read(sound);
        }
        if let Some(notes) = table.get("notes").and_then(toml::Value::as_array) {
            let text = |t: &toml::Table, key: &str| {
                t.get(key).and_then(toml::Value::as_str).map(str::to_owned)
            };
            settings.notes = notes
                .iter()
                .filter_map(toml::Value::as_table)
                .map(|t| {
                    (
                        text(t, "title").unwrap_or_default(),
                        text(t, "text").unwrap_or_default(),
                    )
                })
                .take(crate::hud::MOST_GLOBAL_NOTES)
                .collect();
        }
        if let Some(keys) = table.get("keys").and_then(toml::Value::as_table) {
            settings.keys = Keys::read(keys);
        }
        if let Some(mods) = table.get("mods").and_then(toml::Value::as_table) {
            let list = |key: &str| {
                let found = mods.get(key).and_then(toml::Value::as_array);
                let texts = found.into_iter().flatten().filter_map(toml::Value::as_str);
                texts.map(str::to_owned)
            };
            settings.mods.on = list("on").collect();
            settings.mods.off = list("off").collect();
            settings.mods.order = list("order").collect();
        }
        let Some(updates) = table.get("updates").and_then(toml::Value::as_table) else {
            return settings;
        };
        let text = |key: &str| updates.get(key).and_then(toml::Value::as_str);
        if let Some(check) = text("check").and_then(CheckMode::named) {
            settings.updates.check = check;
        }
        // Before there was a switch for it, `auto` put new builds in.
        settings.updates.auto_install =
            match updates.get("auto_install").and_then(toml::Value::as_bool) {
                Some(on) => on,
                None => text("check") == Some("auto"),
            };
        if let Some(channel) = text("channel").and_then(Channel::named) {
            settings.updates.channel = channel;
        }
        if let Some(repo) = text("repository").and_then(parse_repo) {
            settings.updates.repo = repo;
        }
        settings
    }

    pub fn write(&self) -> String {
        let mut table = toml::Table::new();
        if let Some(percent) = self.ui_scale {
            table.insert("ui_scale".into(), i64::from(percent).into());
        }
        table.insert("walls".into(), self.walls.name().into());
        table.insert("day_night".into(), self.day_night.into());
        table.insert("show_plans".into(), self.show_plans.into());
        table.insert("weather".into(), self.weather.into());
        table.insert("turn_with".into(), self.turn_with.name().into());
        table.insert("room_names".into(), self.room_names.name().into());
        if let Some(width) = self.rack_names {
            table.insert("rack_names".into(), i64::from(width).into());
        }
        if let Some(id) = &self.currency {
            table.insert("currency".into(), id.as_str().into());
        }
        if let Some(units) = self.units {
            table.insert("units".into(), units.name().into());
        }
        if let Some(code) = &self.language {
            table.insert("language".into(), code.as_str().into());
        }
        if self.pause_on_join {
            table.insert("pause_on_join".into(), true.into());
        }
        if let Some(path) = &self.saves_folder {
            table.insert("saves_folder".into(), path.as_str().into());
        }
        if self.graphics != crate::options::Graphics::default() {
            table.insert("graphics".into(), self.graphics.write().into());
        }
        if self.vision != crate::options::Vision::default() {
            table.insert("vision".into(), self.vision.name().into());
        }
        if self.alerts != crate::options::Alerts::default() {
            table.insert("alerts".into(), self.alerts.name().into());
        }
        if self.autosave != crate::options::Autosave::default() {
            table.insert("autosave".into(), self.autosave.write().into());
        }
        if self.sound != SoundSettings::default() {
            table.insert("sound".into(), self.sound.write().into());
        }
        if !self.notes.is_empty() {
            let notes = self.notes.iter().map(|(title, text)| {
                let mut t = toml::Table::new();
                t.insert("title".into(), title.as_str().into());
                t.insert("text".into(), text.as_str().into());
                toml::Value::Table(t)
            });
            table.insert("notes".into(), toml::Value::Array(notes.collect()));
        }
        if self.keys != Keys::default() {
            table.insert("keys".into(), self.keys.write().into());
        }
        if self.mods != Choice::default() {
            let list = |ids: &mut dyn Iterator<Item = &String>| {
                toml::Value::Array(ids.map(|id| id.as_str().into()).collect())
            };
            let mut mods = toml::Table::new();
            mods.insert("on".into(), list(&mut self.mods.on.iter()));
            mods.insert("off".into(), list(&mut self.mods.off.iter()));
            mods.insert("order".into(), list(&mut self.mods.order.iter()));
            table.insert("mods".into(), mods.into());
        }
        let mut updates = toml::Table::new();
        updates.insert("check".into(), self.updates.check.name().into());
        updates.insert("auto_install".into(), self.updates.auto_install.into());
        updates.insert("channel".into(), self.updates.channel.name().into());
        updates.insert("repository".into(), self.updates.repo.as_str().into());
        table.insert("updates".into(), updates.into());
        table.to_string()
    }

    /// The settings in a file, or the usual ones where there is none.
    pub fn load(file: &Path) -> Self {
        let fits = fs::metadata(file).is_ok_and(|m| m.len() <= MOST_BYTES);
        match fits.then(|| fs::read_to_string(file)) {
            Some(Ok(text)) => Self::parse(&text),
            _ => Self::default(),
        }
    }

    /// Writes the file. The old one is only replaced once the new one is
    /// whole.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        fs::write(&new, self.write())?;
        fs::rename(&new, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::KeyAction;
    use winit::keyboard::KeyCode;

    #[test]
    fn what_is_written_comes_back() {
        let settings = Settings {
            ui_scale: Some(170),
            walls: WallMode::Hidden,
            day_night: false,
            turn_with: TurnWith::QAndE,
            room_names: RoomNames::Sign,
            graphics: crate::options::Graphics {
                fps_cap: 60,
                ..Default::default()
            },
            autosave: crate::options::Autosave {
                minutes: 20,
                ..Default::default()
            },
            rack_names: Some(130),
            show_plans: false,
            weather: false,
            currency: Some("base:currency/eur".into()),
            units: Some(Units::Imperial),
            language: Some("fr".into()),
            pause_on_join: true,
            saves_folder: Some(r"G:\My Drive\OpenDC saves".into()),
            notes: vec![("Title".to_owned(), "Text".to_owned())],
            alerts: crate::options::Alerts::Slow,
            vision: crate::options::Vision::RedGreen,
            keys: {
                let mut keys = Keys::default();
                keys.bind(KeyAction::SpeedFast, 0, KeyCode::F11).unwrap();
                keys
            },
            sound: SoundSettings {
                music: 70,
                effects: 10,
                master: 80,
                menu_music: false,
                music_on: false,
                effects_on: false,
                shuffle: false,
                mute_unfocused: true,
                moods_off: ["funk".to_owned()].into(),
                tracks_off: ["Load Test".to_owned()].into(),
                effects_off: ["alerts".to_owned()].into(),
                mix: [("world".to_owned(), 50)].into(),
            },
            mods: Choice {
                on: ["painted-walls".to_owned()].into(),
                off: ["mine".to_owned()].into(),
                order: vec!["mine".into(), "painted-walls".into()],
            },
            updates: UpdateSettings {
                check: CheckMode::Automatic,
                auto_install: true,
                channel: Channel::Testing,
                repo: "someone/Fork".into(),
            },
        };
        assert_eq!(Settings::parse(&settings.write()), settings);
        assert_eq!(
            Settings::parse(&Settings::default().write()),
            Settings::default()
        );
    }

    #[test]
    fn an_old_file_without_keys_has_the_usual_ones() {
        let settings = Settings::parse("walls = \"full\"\n[updates]\ncheck = \"auto\"\n");
        assert_eq!(settings.keys, Keys::default());
    }

    #[test]
    fn what_is_not_understood_is_passed_over() {
        let text = "ui_scale = 9000\nwalls = \"glass\"\nfrom_the_future = 1\n\
                    [updates]\ncheck = \"auto\"\nrepository = \"../../etc\"\n";
        let settings = Settings::parse(text);
        assert_eq!(settings.ui_scale, Some(500));
        assert_eq!(settings.walls, WallMode::Cutaway);
        assert_eq!(settings.updates.check, CheckMode::Launch);
        assert!(settings.updates.auto_install);
        assert_eq!(settings.updates.repo, UpdateSettings::default().repo);
        assert_eq!(Settings::parse("[[["), Settings::default());
    }

    #[test]
    fn sizes_go_in_tens_from_50_to_500() {
        for (asked, had) in [
            (0, 50),
            (54, 50),
            (55, 60),
            (144, 140),
            (145, 150),
            (999, 500),
        ] {
            assert_eq!(nearest_scale(asked), had, "{asked}");
        }
    }
}
