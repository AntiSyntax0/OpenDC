//! The game's side of sound: finding the tracks there are, telling the player
//! what the settings ask for, and noticing what in the game should be heard.

use std::fs;
use std::path::{Path, PathBuf};

use opendc_audio::{Ambient, Category, Mixer, Mood, Now, Output, Sfx, Source, Track};
use opendc_sim::business::{Event, News};
use opendc_sim::plant::{Engine, Kind};
use opendc_sim::{Command, Complexity, GameState, Money};
use web_time::Instant;

use crate::settings::SoundSettings;
use crate::site_life::{Look, SiteLife};

/// Larger files than this are not taken for music.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
const MOST_FILES: usize = 500;
/// Seconds between two sounds of money coming in, which at the fastest speed
/// would otherwise hardly stop.
const MONEY_APART: u64 = 30;
const DONE_APART: u64 = 6;

/// A track as the jukebox lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub key: String,
    pub title: String,
    pub mood: Mood,
}

/// What the interface shows of the jukebox.
#[derive(Clone, Debug, Default)]
pub struct Jukebox {
    pub settings: SoundSettings,
    pub tracks: std::rc::Rc<Vec<Listed>>,
    pub now: Now,
    /// Whether there is a device to play on.
    pub available: bool,
    /// Where the player's own music goes.
    pub folder: String,
}

/// What can be asked of the jukebox beyond its settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deck {
    /// The track at this place in the list.
    Play(usize),
    Skip,
    Back,
    Pause(bool),
}

/// The OGG files of a music folder. Those in a folder named for a kind of
/// music are of that kind. `owner` goes in front of the key of each.
pub fn tracks_in(folder: &Path, owner: &str) -> Vec<Track> {
    let mut found = Vec::new();
    let mut look = |inside: &Path, prefix: &str, mood: Mood| {
        let Ok(entries) = fs::read_dir(inside) else {
            return;
        };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            let ogg = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ogg"));
            let fits = fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MOST_BYTES);
            let (Some(name), true, true) = (path.file_stem(), ogg, fits) else {
                continue;
            };
            // Names come from strangers, and are drawn on the screen.
            let title: String = name
                .to_string_lossy()
                .chars()
                .filter(|c| !c.is_control())
                .take(60)
                .collect();
            found.push(Track {
                key: format!("{owner}:{prefix}{title}"),
                title,
                mood,
                source: Source::File(path),
            });
        }
    };
    look(folder, "", Mood::Added);
    for mood in Mood::ALL.into_iter().filter(|&m| m != Mood::Added) {
        let name = mood.name();
        look(&folder.join(name), &format!("{name}/"), mood);
    }
    found.truncate(MOST_FILES);
    found
}

/// The sound of a command that has gone through.
pub fn command_sound(command: &Command, cost: Money) -> Option<Sfx> {
    use Command as C;
    Some(match command {
        C::Connect { .. } | C::Recable { .. } => Sfx::Plug,
        C::Disconnect { .. }
        | C::Remove { .. }
        | C::RemoveFloor { .. }
        | C::RemoveWalls { .. }
        | C::RemoveTrays { .. }
        | C::RemoveShelving { .. }
        | C::RemoveHookup { .. }
        | C::SellLand { .. } => Sfx::Remove,
        C::Install { .. }
        | C::Move { .. }
        | C::MoveHookup { .. }
        | C::BuildWalls { .. }
        | C::LayFloor { .. }
        | C::LayTrays { .. }
        | C::LayShelving { .. } => Sfx::Place,
        _ if cost > Money::ZERO => Sfx::Buy,
        _ => return None,
    })
}

/// The sound that goes with a piece of news.
fn news_sound(event: Event) -> Option<Sfx> {
    use Event as E;
    Some(match event {
        E::PowerFailed => Sfx::PowerFail,
        E::PowerBack => Sfx::PowerBack,
        E::DriveFailed
        | E::DataLost
        | E::GearFault
        | E::CoolerBroke
        | E::LineFailed
        | E::LineCut => Sfx::Failure,
        E::DriveFailing
        | E::SlaMissed
        | E::CutOff
        | E::PaymentLate
        | E::JobLate
        | E::JobFailed
        | E::JobLost => Sfx::Warning,
        E::Asked | E::Signed | E::BidWon | E::DirectOffer | E::RenewalOffered => Sfx::Offer,
        E::JobDone
        | E::Rebuilt
        | E::DriveReplaced
        | E::FuelArrived
        | E::VendorFixed
        | E::LevelUp => Sfx::Done,
        _ => return None,
    })
}

/// What was last seen of the game, to notice what is new.
#[derive(Default)]
pub struct Watch {
    seen: Option<Seen>,
    money_at: Option<Instant>,
    done_at: Option<Instant>,
}

struct Seen {
    news: Option<News>,
    tripped: usize,
    cables: usize,
    tickets: usize,
    jobs: usize,
    cash: Money,
}

fn seen(game: &GameState) -> Seen {
    let plant = game.plant();
    let tripped = plant.links().filter(|(_, l)| l.trip.tripped).count();
    Seen {
        news: game.business().news().next_back().cloned(),
        tripped,
        // At the expert level a failed cable gives only its symptoms away.
        cables: if game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert {
            0
        } else {
            plant.failed_cables().count()
        },
        tickets: game.business().tickets().len(),
        jobs: plant.jobs().count(),
        cash: game.company().cash,
    }
}

impl Watch {
    /// Takes the game as it is, so that nothing in it counts as news.
    pub fn forget(&mut self) {
        self.seen = None;
    }

    /// The sounds for what has happened in the game since it was last looked
    /// at. `time_ran` tells apart what happened from what the player did,
    /// which has sounds of its own.
    pub fn hear(&mut self, game: &GameState, time_ran: bool, now: Instant) -> Vec<Sfx> {
        let new = seen(game);
        let Some(old) = self.seen.replace(new) else {
            return Vec::new();
        };
        let new = self.seen.as_ref().expect("just put there");
        let mut heard = Vec::new();
        let mut add = |sound: Sfx| {
            if !heard.contains(&sound) {
                heard.push(sound);
            }
        };
        if new.news != old.news {
            let news = game.business().news().rev();
            for item in news.take_while(|n| Some(*n) != old.news.as_ref()).take(8) {
                if let Some(sound) = news_sound(item.event) {
                    add(sound);
                }
            }
        }
        if new.tripped > old.tripped {
            add(Sfx::Trip);
        }
        if new.cables > old.cables {
            add(Sfx::Failure);
        }
        if new.tickets > old.tickets {
            add(Sfx::Ticket);
        }
        if time_ran {
            let due = |last: Option<Instant>, apart: u64| {
                last.is_none_or(|t| now.duration_since(t).as_secs() >= apart)
            };
            if new.jobs < old.jobs && due(self.done_at, DONE_APART) {
                self.done_at = Some(now);
                add(Sfx::Done);
            }
            if new.cash > old.cash && due(self.money_at, MONEY_APART) {
                self.money_at = Some(now);
                add(Sfx::Money);
            }
        }
        heard
    }
}

/// What the site sounds like from where the view is. `center` is the tile in
/// the middle of the view and `zoom` how close it is, from 1 to 8.
pub fn ambient(game: &GameState, life: &SiteLife, center: (f32, f32), zoom: u32) -> Ambient {
    // The closer the view, the less of the site it takes in.
    let reach = 30.0 / zoom.max(1) as f32 + 6.0;
    let near = |x: f32, y: f32| {
        let away = (x - center.0).hypot(y - center.1);
        (1.0 - (away - reach * 0.4).max(0.0) / reach).clamp(0.0, 1.0)
    };
    let tile = |(x, y): (i32, i32)| near(x as f32 + 0.5, y as f32 + 0.5);
    let mut heard = Ambient::default();
    for actor in &life.actors {
        let loud = near(actor.at.0, actor.at.1);
        match actor.look {
            Look::Truck(..) | Look::Excavator(..) => heard.engines = heard.engines.max(loud),
            // Poses 2 and 3 are of someone at work.
            Look::Worker(_, pose) if pose >= 2 => heard.work = heard.work.max(loud),
            _ => {}
        }
    }
    let plant = game.plant();
    let mut fans = 0.0;
    for (number, gear) in plant.gear() {
        let loud = || plant.tile_of(number).map_or(0.0, tile);
        if matches!(gear.energy.engine, Engine::Running(_)) {
            heard.generator = heard.generator.max(loud());
        }
        let spins = matches!(gear.kind, Kind::Server { .. } | Kind::Client(_));
        if spins && gear.energy.up {
            fans += loud();
        }
    }
    // Fans are only heard from close up, and more of them only a little more.
    let close = ((zoom as f32 - 2.0) / 3.0).clamp(0.0, 1.0);
    heard.fans = (fans / 8.0).sqrt().min(1.0) * close;
    heard
}

/// The player, if there is a device for it.
#[derive(Default)]
pub struct Desk {
    output: Option<Output>,
    tracks: std::rc::Rc<Vec<Listed>>,
    pub watch: Watch,
    effects_off: Vec<Category>,
    folder: String,
    /// Which menu is up, which changes what is heard.
    menu: Option<crate::hud::Menu>,
}

const CATEGORIES: [(Category, &str); 5] = [
    (Category::Interface, "interface"),
    (Category::Building, "building"),
    (Category::Alerts, "alerts"),
    (Category::Requests, "requests"),
    (Category::World, "world"),
];

/// The kinds of effects, with the names they are kept by.
pub fn categories() -> [(Category, &'static str); 5] {
    CATEGORIES
}

impl Desk {
    /// Opens the sound device. Without one the jukebox still lists the
    /// tracks, and everything stays quiet.
    pub fn open(
        mut tracks: Vec<Track>,
        folder: Option<&Path>,
        settings: &SoundSettings,
        silent: bool,
    ) -> Self {
        let mut all = Track::built_in();
        all.append(&mut tracks);
        let listed = all
            .iter()
            .map(|t| Listed {
                key: t.key.clone(),
                title: t.title.clone(),
                mood: t.mood,
            })
            .collect();
        // Any number that differs from one run to the next.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos());
        let output = if silent {
            None
        } else {
            match Output::open(|rate| Mixer::new(rate, all, seed)) {
                Ok(output) => Some(output),
                Err(error) => {
                    log::info!("playing without sound: {error}");
                    None
                }
            }
        };
        let mut desk = Self {
            output,
            tracks: std::rc::Rc::new(listed),
            folder: folder.map_or_else(String::new, |f| f.display().to_string()),
            ..Self::default()
        };
        desk.apply(settings);
        desk
    }

    /// Does what the settings ask for.
    pub fn apply(&mut self, settings: &SoundSettings) {
        self.effects_off = CATEGORIES
            .into_iter()
            .filter(|(_, name)| settings.effects_off.contains(*name))
            .map(|(category, _)| category)
            .collect();
        let (mut music, effects) = settings.volumes();
        if self.menu == Some(crate::hud::Menu::Main) {
            // The main menu has its own say over music.
            let loud = u16::from(settings.music) * u16::from(settings.master.min(100)) / 100;
            music = if settings.menu_music { loud as u8 } else { 0 };
        }
        let muffled = self.menu == Some(crate::hud::Menu::Pause);
        let mix = CATEGORIES.map(|(_, name)| settings.mix.get(name).copied().unwrap_or(100));
        let off = settings.tracks_off.clone();
        let moods = settings.moods_off.iter().filter_map(|m| Mood::named(m));
        let moods = moods.collect();
        if let Some(output) = &self.output {
            output.with(|mixer| {
                mixer.set_volumes(music, effects);
                mixer.set_muffled(muffled);
                mixer.set_mix(mix);
                mixer.choose(off, moods, settings.shuffle);
            });
        }
    }

    /// Tells it which menu is up, if one is, and does what the settings ask
    /// for in that case.
    pub fn in_menu(&mut self, menu: Option<crate::hud::Menu>, settings: &SoundSettings) {
        if self.menu != menu {
            self.menu = menu;
            self.apply(settings);
        }
    }

    pub fn deck(&mut self, asked: Deck) {
        if let Some(output) = &self.output {
            output.with(|mixer| match asked {
                Deck::Play(track) => mixer.play(track),
                Deck::Skip => mixer.skip(),
                Deck::Back => mixer.back(),
                Deck::Pause(paused) => mixer.pause(paused),
            });
        }
    }

    pub fn effect(&self, effect: Sfx) {
        if let Some(output) = &self.output
            && !self.effects_off.contains(&effect.category())
        {
            output.with(|mixer| mixer.effect(effect));
        }
    }

    pub fn ambient(&self, heard: Ambient) {
        if let Some(output) = &self.output {
            let wanted = if self.effects_off.contains(&Category::World) {
                Ambient::default()
            } else {
                heard
            };
            output.with(|mixer| mixer.ambient(wanted));
        }
    }

    pub fn view(&self, settings: &SoundSettings) -> Jukebox {
        Jukebox {
            settings: settings.clone(),
            tracks: self.tracks.clone(),
            now: self
                .output
                .as_ref()
                .map_or_else(Now::default, |o| o.with(|m| m.now())),
            available: self.output.is_some(),
            folder: self.folder.clone(),
        }
    }
}

/// Writes each of the game's own tracks to a WAV file in `folder`.
pub fn export(folder: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    for (n, track) in Track::built_in().iter().enumerate() {
        let name: String = track
            .title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let path = folder.join(format!("{:02}-{name}.wav", n + 1));
        let mut file = std::io::BufWriter::new(fs::File::create(&path)?);
        opendc_audio::wav::write_track(&mut file, n)?;
        std::io::Write::flush(&mut file)?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_named_for_a_kind_sort_the_tracks_in_them() {
        let root = std::env::temp_dir().join(format!("opendc-music-{}", std::process::id()));
        fs::create_dir_all(root.join("funk")).unwrap();
        for name in [
            "b.ogg",
            "a.OGG",
            "notes.txt",
            "funk/groove.ogg",
            "funk/x.mp3",
        ] {
            fs::write(root.join(name), b"x").unwrap();
        }
        let found = tracks_in(&root, "file");
        let listed: Vec<(&str, Mood)> = found.iter().map(|t| (t.key.as_str(), t.mood)).collect();
        assert_eq!(
            listed,
            [
                ("file:a", Mood::Added),
                ("file:b", Mood::Added),
                ("file:funk/groove", Mood::Funk),
            ]
        );
        fs::remove_dir_all(root).unwrap();
        assert!(tracks_in(Path::new("/no/such/folder"), "file").is_empty());
    }

    #[test]
    fn settings_turn_into_volumes() {
        let mut settings = SoundSettings::default();
        assert_eq!(settings.volumes(), (40, 40));
        settings.music_on = false;
        assert_eq!(settings.volumes(), (0, 40));
        settings.master = 50;
        assert_eq!(settings.volumes(), (0, 20));
        settings.master = 0;
        assert_eq!(settings.volumes(), (0, 0));
    }
}
