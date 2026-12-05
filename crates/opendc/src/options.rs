//! Settings for how the game is drawn, how often it saves, and how it tells
//! the player things. Each reads and writes a table of the settings file, and
//! a file without it gives the usual choices.

/// Frame rate limits, in frames a second. Zero is no limit.
pub const FPS_CAPS: [u16; 7] = [30, 60, 90, 120, 144, 240, 0];
/// The frame rate while the window is not the one in use, if that is asked
/// for. The game never draws fewer frames than this.
pub const IDLE_FPS: u16 = 30;
/// And while the game is paused and the player is not touching anything.
pub const PAUSED_FPS: u16 = 30;
/// Window sizes offered when there is no list from the display.
pub const SIZES: [(u32, u32); 5] = [
    (1280, 800),
    (1366, 768),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowMode {
    #[default]
    Windowed,
    Borderless,
    Exclusive,
    /// A window that starts as large as the screen allows.
    Maximized,
}

impl WindowMode {
    pub const ALL: [Self; 4] = [
        Self::Windowed,
        Self::Borderless,
        Self::Exclusive,
        Self::Maximized,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Windowed => "windowed",
            Self::Borderless => "borderless",
            Self::Exclusive => "exclusive",
            Self::Maximized => "maximized",
        }
    }
}

/// How much the light of the day and night changes the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visuals {
    Off,
    Subtle,
    #[default]
    Full,
}

impl Visuals {
    pub const ALL: [Self; 3] = [Self::Off, Self::Subtle, Self::Full];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Subtle => "subtle",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graphics {
    /// Frames a second at most, or zero for no limit.
    pub fps_cap: u16,
    pub vsync: bool,
    pub show_fps: bool,
    pub mode: WindowMode,
    /// The size of the window or of the screen, or none for the usual.
    pub size: Option<(u32, u32)>,
    pub visuals: Visuals,
    /// Draws less often while the game is paused.
    pub idle_saving: bool,
    /// Draws less often while the window is not the one in use.
    pub background_saving: bool,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            fps_cap: 0,
            vsync: true,
            show_fps: false,
            mode: WindowMode::default(),
            size: None,
            visuals: Visuals::default(),
            idle_saving: true,
            background_saving: true,
        }
    }
}

fn pick<T: Copy>(all: &[T], name: Option<&str>, of: impl Fn(T) -> &'static str) -> Option<T> {
    all.iter().copied().find(|&t| Some(of(t)) == name)
}

impl Graphics {
    pub fn read(table: &toml::Table) -> Self {
        let mut found = Self::default();
        let text = |key: &str| table.get(key).and_then(toml::Value::as_str);
        let flag = |key: &str, usual: bool| {
            table
                .get(key)
                .and_then(toml::Value::as_bool)
                .unwrap_or(usual)
        };
        if let Some(cap) = table.get("fps_cap").and_then(toml::Value::as_integer)
            && let Ok(cap) = u16::try_from(cap)
            && FPS_CAPS.contains(&cap)
        {
            found.fps_cap = cap;
        }
        found.vsync = flag("vsync", found.vsync);
        found.show_fps = flag("show_fps", found.show_fps);
        found.idle_saving = flag("idle_saving", found.idle_saving);
        found.background_saving = flag("background_saving", found.background_saving);
        found.mode = pick(&WindowMode::ALL, text("mode"), WindowMode::name).unwrap_or_default();
        found.visuals = pick(&Visuals::ALL, text("visuals"), Visuals::name).unwrap_or_default();
        let number = |key: &str| {
            let value = table.get(key).and_then(toml::Value::as_integer)?;
            u32::try_from(value)
                .ok()
                .filter(|v| (320..=16384).contains(v))
        };
        found.size = number("width").zip(number("height"));
        found
    }

    pub fn write(&self) -> toml::Table {
        let mut table = toml::Table::new();
        table.insert("fps_cap".into(), i64::from(self.fps_cap).into());
        table.insert("vsync".into(), self.vsync.into());
        table.insert("show_fps".into(), self.show_fps.into());
        table.insert("idle_saving".into(), self.idle_saving.into());
        table.insert("background_saving".into(), self.background_saving.into());
        table.insert("mode".into(), self.mode.name().into());
        table.insert("visuals".into(), self.visuals.name().into());
        if let Some((w, h)) = self.size {
            table.insert("width".into(), i64::from(w).into());
            table.insert("height".into(), i64::from(h).into());
        }
        table
    }

    /// The frames a second to hold to, given what the player is doing.
    /// `resting` is a paused game that the player has left alone for a moment:
    /// while they pan or point, frames come at the full rate.
    pub fn limit(&self, focused: bool, resting: bool) -> u16 {
        let idle = match (focused, resting) {
            (false, _) if self.background_saving => IDLE_FPS,
            (true, true) if self.idle_saving => PAUSED_FPS,
            _ => 0,
        };
        match (self.fps_cap, idle) {
            (cap, 0) => cap,
            (0, idle) => idle,
            (cap, idle) => cap.min(idle),
        }
    }
}

/// The fewest and most minutes between autosaves, and how many are kept.
pub const AUTOSAVE_MINUTES: (u16, u16) = (2, 60);
pub const AUTOSAVE_KEEP: (u8, u8) = (1, 20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Autosave {
    pub on: bool,
    /// Whether the game is saved as the player leaves it.
    pub on_exit: bool,
    pub minutes: u16,
    pub keep: u8,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            on: true,
            on_exit: true,
            minutes: 10,
            keep: 5,
        }
    }
}

impl Autosave {
    pub fn read(table: &toml::Table) -> Self {
        let mut found = Self::default();
        if let Some(on) = table.get("on").and_then(toml::Value::as_bool) {
            found.on = on;
        }
        if let Some(on) = table.get("on_exit").and_then(toml::Value::as_bool) {
            found.on_exit = on;
        }
        let number = |key: &str| table.get(key).and_then(toml::Value::as_integer);
        if let Some(m) = number("minutes").and_then(|m| u16::try_from(m).ok()) {
            found.minutes = m.clamp(AUTOSAVE_MINUTES.0, AUTOSAVE_MINUTES.1);
        }
        if let Some(k) = number("keep").and_then(|k| u8::try_from(k).ok()) {
            found.keep = k.clamp(AUTOSAVE_KEEP.0, AUTOSAVE_KEEP.1);
        }
        found
    }

    pub fn write(&self) -> toml::Table {
        let mut table = toml::Table::new();
        table.insert("on".into(), self.on.into());
        table.insert("on_exit".into(), self.on_exit.into());
        table.insert("minutes".into(), i64::from(self.minutes).into());
        table.insert("keep".into(), i64::from(self.keep).into());
        table
    }
}

/// What the game does when something goes wrong.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alerts {
    #[default]
    Off,
    /// Back to normal speed.
    Slow,
    Pause,
}

impl Alerts {
    pub const ALL: [Self; 3] = [Self::Off, Self::Slow, Self::Pause];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Slow => "slow",
            Self::Pause => "pause",
        }
    }

    pub fn read(table: &toml::Table) -> Self {
        let name = table.get("alerts").and_then(toml::Value::as_str);
        pick(&Self::ALL, name, Self::name).unwrap_or_default()
    }
}

/// How the colors are changed for the player's eyes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vision {
    #[default]
    Normal = 0,
    /// Reds and greens that look alike are moved apart.
    RedGreen = 1,
    /// Blues and yellows are moved apart.
    BlueYellow = 2,
    HighContrast = 3,
}

impl Vision {
    pub const ALL: [Self; 4] = [
        Self::Normal,
        Self::RedGreen,
        Self::BlueYellow,
        Self::HighContrast,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::RedGreen => "red_green",
            Self::BlueYellow => "blue_yellow",
            Self::HighContrast => "high_contrast",
        }
    }

    pub fn read(table: &toml::Table) -> Self {
        let name = table.get("vision").and_then(toml::Value::as_str);
        pick(&Self::ALL, name, Self::name).unwrap_or_default()
    }
}

/// Whether news is bad enough to stop for.
pub fn is_alert(event: &opendc_sim::business::Event) -> bool {
    use opendc_sim::business::Event::*;
    matches!(
        event,
        Left(_)
            | CutOff
            | Overheated
            | DriveFailed
            | DataLost
            | JobLate
            | JobFailed
            | JobLost
            | SlaMissed
            | PowerFailed
            | LineFailed
            | GearFault
            | ServerHung
            | SupplyFailed
            | FanFailed
            | HeatWaveBegins
            | WaterFailed
            | Suspended
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_come_back_as_they_were_written() {
        let graphics = Graphics {
            fps_cap: 144,
            vsync: false,
            show_fps: true,
            mode: WindowMode::Borderless,
            size: Some((1920, 1080)),
            visuals: Visuals::Subtle,
            idle_saving: false,
            background_saving: false,
        };
        assert_eq!(Graphics::read(&graphics.write()), graphics);
        assert_eq!(Graphics::read(&toml::Table::new()), Graphics::default());
    }

    #[test]
    fn unlikely_numbers_are_left_out() {
        let table: toml::Table = "fps_cap = 7\nwidth = 5\nheight = 5".parse().unwrap();
        let read = Graphics::read(&table);
        assert_eq!(read.fps_cap, 0);
        assert_eq!(read.size, None);
        let table: toml::Table = "minutes = 1\nkeep = 99".parse().unwrap();
        let read = Autosave::read(&table);
        assert_eq!(
            (read.minutes, read.keep),
            (AUTOSAVE_MINUTES.0, AUTOSAVE_KEEP.1)
        );
    }

    #[test]
    fn vision_is_read_by_name() {
        let table: toml::Table = "vision = \"high_contrast\"".parse().unwrap();
        assert_eq!(Vision::read(&table), Vision::HighContrast);
        assert_eq!(Vision::read(&toml::Table::new()), Vision::Normal);
    }

    #[test]
    fn only_bad_news_is_an_alert() {
        use opendc_sim::business::Event;
        assert!(is_alert(&Event::Overheated));
        assert!(!is_alert(&Event::Signed));
        let table: toml::Table = "alerts = \"pause\"".parse().unwrap();
        assert_eq!(Alerts::read(&table), Alerts::Pause);
    }

    #[test]
    fn the_limit_follows_what_the_player_is_doing() {
        let mut graphics = Graphics::default();
        assert_eq!(graphics.limit(true, false), 0);
        assert_eq!(graphics.limit(false, false), IDLE_FPS);
        assert_eq!(graphics.limit(true, true), PAUSED_FPS);
        graphics.fps_cap = 60;
        assert_eq!(graphics.limit(true, false), 60);
        assert_eq!(graphics.limit(true, true), PAUSED_FPS);
        assert_eq!(graphics.limit(false, true), IDLE_FPS);
        graphics.idle_saving = false;
        assert_eq!(graphics.limit(true, true), 60);
        graphics.background_saving = false;
        assert_eq!(graphics.limit(false, true), 60);
    }
}
