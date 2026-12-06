//! Command-line options.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use opendc_render::iso::{Camera, Rotation};
use opendc_sim::plant::{End, Facing};

use crate::hud::Screen;
use crate::scene::WallMode;
use crate::settings::SCALE_RANGE;

pub const HELP: &str = "\
OpenDC - an open source data center building game

Usage: opendc [OPTIONS]

  --headless              render without opening a window
  --screenshot <FILE>     write a PNG (requires --headless)
  --demo                  show the browser demo's interface, which saves nothing
  --size <WxH>            screenshot size in pixels [default: 1280x800]
  --zoom <1-8>            starting zoom
  --rotation <0-3>        starting view rotation in quarter turns
  --center <X,Y>          start with the view centered on this point, in tiles
  --start <ID>            begin this start at once, without the new game window
  --region <ID>           the mains of the new game [default: base:region/na]
  --place <ID>            the city on the map the new game starts in
  --commands <FILE>       carry out the commands in a TOML file; may be repeated
  --advance <MINUTES>     then let this much game time pass
  --hover <X,Y>           highlight a tile in the screenshot
  --time <HH:MM>          time of day in the screenshot, or when the window
                          opens [default: 12:00 and 08:00]
  --walls <MODE>          cutaway, full or hidden [default: cutaway]
  --no-day-night          keep daylight around the clock
  --ui-scale <SIZE>       interface size, as 1 to 5 times or as 50% to 500%
                          [default: automatic]
  --heat                  show the heat map over the floor
  --open <WINDOW>         start with a window open: build, utilities, servers,
                          rack, inventory, power, business, staff, finance,
                          research, monitor, catalog, mods, settings, saves,
                          tutorial, new_game, plans, blueprints, cooling, map,
                          company, messages, glossary or credits (may be
                          repeated); bank, ads and rivals open Finance on
                          that tab
  --plan <NUMBER>         show this plan of the site in planning mode
  --language <CODE>       the language of the interface for a screenshot: en, fr,
                          it, de, es, cn, jp, ko, pt, ru, pl or mx
  --tab <NAME>            the tab of the settings window to show: general,
                          customization, graphics, locale, accessibility,
                          sound, saving, keybinds or updates
  --menu <main|pause>     start in the main menu or the pause menu
  --why <NUMBER>          open the Why? window on a piece of equipment
  --rack <NUMBER>         open the rack window on this rack, seen from the rear
  --front                 with --rack, see the front instead
  --unit <NUMBER>         with --rack, pick this empty unit
  --port <KIND:GEAR:N>    pick a port to cable: net, inlet or outlet (give two
                          to see the choice of cables)
  --show-cable <NUMBER>   light up the way a cable runs
  --design <ID>           open the server builder on a ready-made design
  --tool <NAME>           select a tool: land, or the ID of a flooring, wall,
                          tray or utility plan
                          (in a screenshot, also rack or panel from the store)
  --facing <0-3>          which way a rack in the screenshot is turned
  --remove                start with the tool set to remove
  --drag <X,Y,X,Y>        show the tool being dragged between two points, in
                          tiles, in the screenshot
  --pointer <X,Y>         put the mouse pointer here in the screenshot
  --exit-after <FRAMES>   close the window after this many frames (smoke tests)
  --check-update          say whether a newer build can be had
  --update                install it
  --rollback              go back to the build that an update replaced
  --export-music <DIR>    write the game's own music to WAV files in a folder
  --update-manifest       print what a release says about this build
  --check-mods            load all mods, print a report and exit; fails if any
                          mod could not be loaded
  --mods-dir <DIR>        also load mods from this folder (with --check-mods
                          or --screenshot; may be repeated)
  --enable-mod <ID>       turn an example mod on, in a screenshot
  -h, --help              show this help
  -V, --version           show the version";

const MAX_SIDE: u32 = 8192;
/// A year of game time.
const MAX_ADVANCE: u32 = 365 * 24 * 60;

#[derive(Debug, PartialEq)]
pub enum Action {
    Help,
    Version,
    Window,
    Screenshot(PathBuf),
    CheckMods,
    CheckUpdate,
    Update,
    RollBack,
    UpdateManifest,
    ExportMusic(PathBuf),
}

#[derive(Debug, PartialEq)]
pub struct Options {
    pub action: Action,
    pub size: (u32, u32),
    pub zoom: Option<u32>,
    pub rotation: Rotation,
    pub hover: Option<(i32, i32)>,
    pub exit_after: Option<u32>,
    pub mod_dirs: Vec<PathBuf>,
    /// Examples to turn on in a screenshot.
    pub enable_mods: Vec<String>,
    /// Minutes after midnight.
    pub time: Option<u32>,
    pub walls: WallMode,
    pub day_night: bool,
    /// Colors the floor by how warm the air is.
    pub heat: bool,
    /// The size of the interface in percent.
    pub ui_scale: Option<u16>,
    /// Windows open at the start.
    pub open: Vec<Screen>,
    /// The language of the interface, by code, for a picture.
    pub language: Option<String>,
    /// The tab of the Settings window to show.
    pub tab: Option<crate::hud::SettingsTab>,
    /// The tab of the Finance window to show.
    pub business_tab: Option<crate::hud::BusinessTab>,
    /// A menu to start in, for a picture of it.
    pub menu: Option<crate::hud::Menu>,
    /// The rack to show in the rack window.
    pub rack: Option<u32>,
    /// Equipment to open the "Why?" window about.
    pub why: Option<u32>,
    pub front: bool,
    /// An empty unit to pick in the rack window.
    pub unit: Option<u8>,
    /// Ports picked for a new cable.
    pub ports: Vec<End>,
    pub show_cable: Option<u32>,
    /// A plan of the site to show in planning mode.
    pub plan: Option<u32>,
    /// A ready-made server design to show in the builder.
    pub design: Option<String>,
    pub pointer: Option<(i32, i32)>,
    pub center: Option<(f32, f32)>,
    pub start: Option<String>,
    pub region: Option<String>,
    pub place: Option<String>,
    pub commands: Vec<PathBuf>,
    /// Game minutes to simulate after the commands.
    pub advance: u32,
    pub tool: Option<String>,
    pub remove: bool,
    pub facing: Option<Facing>,
    /// From and to, in tiles.
    pub drag: Option<[f32; 4]>,
    /// The browser demo, which saves nothing.
    pub demo: bool,
}

fn pair<T: std::str::FromStr>(text: &str, separator: char) -> Option<(T, T)> {
    let (a, b) = text.split_once(separator)?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// A size of the interface, as times or as a percentage.
fn scale(text: &str) -> Option<u16> {
    let percent = match text.strip_suffix('%') {
        Some(percent) => percent.parse().ok()?,
        None => text.parse::<u16>().ok()?.checked_mul(100)?,
    };
    (SCALE_RANGE.0..=SCALE_RANGE.1)
        .contains(&percent)
        .then_some(percent)
}

/// A port written as `net:7:0`, counting ports from zero.
fn port(text: &str) -> Option<End> {
    let (kind, rest) = text.split_once(':')?;
    let (gear, number) = pair::<u32>(rest, ':')?;
    match kind {
        "net" => Some(End::Net {
            gear,
            port: u16::try_from(number).ok()?,
        }),
        "inlet" => Some(End::Inlet {
            gear,
            inlet: u8::try_from(number).ok()?,
        }),
        "outlet" => Some(End::Outlet {
            pdu: gear,
            outlet: u16::try_from(number).ok()?,
        }),
        _ => None,
    }
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Options> {
    let mut options = Options {
        action: Action::Window,
        size: (1280, 800),
        zoom: None,
        rotation: Rotation::default(),
        hover: None,
        exit_after: None,
        mod_dirs: Vec::new(),
        enable_mods: Vec::new(),
        time: None,
        walls: WallMode::default(),
        day_night: true,
        heat: false,
        ui_scale: None,
        open: Vec::new(),
        language: None,
        tab: None,
        business_tab: None,
        menu: None,
        design: None,
        plan: None,
        rack: None,
        why: None,
        front: false,
        unit: None,
        ports: Vec::new(),
        show_cable: None,
        pointer: None,
        center: None,
        start: None,
        region: None,
        place: None,
        commands: Vec::new(),
        advance: 0,
        tool: None,
        remove: false,
        facing: None,
        drag: None,
        demo: false,
    };
    let mut check_mods = false;
    let mut updating = None;
    let mut headless = false;
    let mut screenshot = None;
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "-h" | "--help" => {
                options.action = Action::Help;
                return Ok(options);
            }
            "-V" | "--version" => {
                options.action = Action::Version;
                return Ok(options);
            }
            "--headless" => headless = true,
            "--demo" => options.demo = true,
            "--check-mods" => check_mods = true,
            "--check-update" => updating = Some(Action::CheckUpdate),
            "--update" => updating = Some(Action::Update),
            "--rollback" => updating = Some(Action::RollBack),
            "--update-manifest" => updating = Some(Action::UpdateManifest),
            "--export-music" => {
                updating = Some(Action::ExportMusic(PathBuf::from(value()?)));
            }
            "--mods-dir" => {
                let directory = PathBuf::from(value()?);
                options.mod_dirs.push(directory);
            }
            "--enable-mod" => options.enable_mods.push(value()?),
            "--screenshot" => screenshot = Some(PathBuf::from(value()?)),
            "--size" => {
                let (w, h) = pair::<u32>(&value()?, 'x').context("--size expects WxH")?;
                if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
                    bail!("--size sides must be between 1 and {MAX_SIDE}");
                }
                options.size = (w, h);
            }
            "--zoom" => {
                let zoom: u32 = value()?.parse().context("--zoom expects a number")?;
                if !(Camera::MIN_ZOOM..=Camera::MAX_ZOOM).contains(&zoom) {
                    bail!("--zoom must be between 1 and 8");
                }
                options.zoom = Some(zoom);
            }
            "--rotation" => {
                let turns: u8 = value()?.parse().context("--rotation expects 0-3")?;
                if turns > 3 {
                    bail!("--rotation expects 0-3");
                }
                options.rotation = Rotation::new(turns);
            }
            "--hover" => {
                options.hover = Some(pair(&value()?, ',').context("--hover expects X,Y")?);
            }
            "--time" => {
                let (hour, minute) = pair::<u32>(&value()?, ':').context("--time expects HH:MM")?;
                if hour > 23 || minute > 59 {
                    bail!("--time expects HH:MM");
                }
                options.time = Some(hour * 60 + minute);
            }
            "--walls" => {
                let name = value()?;
                options.walls = [WallMode::Cutaway, WallMode::Full, WallMode::Hidden]
                    .into_iter()
                    .find(|mode| mode.name() == name)
                    .context("--walls expects cutaway, full or hidden")?;
            }
            "--no-day-night" => options.day_night = false,
            "--heat" => options.heat = true,
            "--ui-scale" => {
                let scale =
                    scale(&value()?).context("--ui-scale expects 1 to 5, or 50% to 500%")?;
                options.ui_scale = Some(scale);
            }
            "--open" => {
                let name = value()?;
                // The tabs that left the Business window open where they went.
                let tab = crate::hud::BusinessTab::ALL
                    .into_iter()
                    .find(|tab| tab.name() == name && tab.screen() == Screen::Finance);
                let screen = match (name.as_str(), tab) {
                    ("messages", _) => Screen::Log,
                    (_, Some(tab)) => {
                        options.business_tab = Some(tab);
                        Screen::Finance
                    }
                    _ => Screen::ALL
                        .into_iter()
                        .find(|screen| screen.name() == name)
                        .context("--open expects the name of a window; see --help")?,
                };
                options.open.push(screen);
            }
            "--language" => options.language = Some(value()?),
            "--tab" => {
                let name = value()?;
                options.tab = Some(
                    crate::hud::SettingsTab::ALL
                        .into_iter()
                        .find(|t| t.key() == name)
                        .context("--tab expects a tab of the settings window; see --help")?,
                );
            }
            "--menu" => {
                options.menu = Some(match value()?.as_str() {
                    "main" => crate::hud::Menu::Main,
                    "pause" => crate::hud::Menu::Pause,
                    _ => bail!("--menu expects main or pause"),
                });
            }
            "--rack" => {
                options.rack = Some(value()?.parse().context("--rack expects a number")?);
            }
            "--why" => {
                options.why = Some(value()?.parse().context("--why expects a number")?);
            }
            "--front" => options.front = true,
            "--unit" => {
                options.unit = Some(value()?.parse().context("--unit expects a number")?);
            }
            "--port" => {
                let port = port(&value()?).context("--port expects KIND:GEAR:N")?;
                if options.ports.len() == 2 {
                    bail!("--port can be given twice at most");
                }
                options.ports.push(port);
            }
            "--show-cable" => {
                let number = value()?.parse().context("--show-cable expects a number")?;
                options.show_cable = Some(number);
            }
            "--plan" => {
                options.plan = Some(value()?.parse().context("--plan expects a number")?);
            }
            "--design" => options.design = Some(value()?),
            "--pointer" => {
                options.pointer = Some(pair(&value()?, ',').context("--pointer expects X,Y")?);
            }
            "--center" => {
                options.center = Some(pair(&value()?, ',').context("--center expects X,Y")?);
            }
            "--start" => options.start = Some(value()?),
            "--region" => options.region = Some(value()?),
            "--place" => options.place = Some(value()?),
            "--commands" => options.commands.push(PathBuf::from(value()?)),
            "--advance" => {
                let minutes: u32 = value()?.parse().context("--advance expects a number")?;
                if minutes > MAX_ADVANCE {
                    bail!("--advance can be at most {MAX_ADVANCE} minutes");
                }
                options.advance = minutes;
            }
            "--tool" => options.tool = Some(value()?),
            "--remove" => options.remove = true,
            "--facing" => {
                let turns: usize = value()?.parse().context("--facing expects 0-3")?;
                let facing = Facing::ALL.get(turns).context("--facing expects 0-3")?;
                options.facing = Some(*facing);
            }
            "--drag" => {
                let text = value()?;
                let numbers: Option<Vec<f32>> = text.split(',').map(|n| n.parse().ok()).collect();
                let four = numbers.and_then(|n| <[f32; 4]>::try_from(n).ok());
                options.drag = Some(four.context("--drag expects X,Y,X,Y")?);
            }
            "--exit-after" => {
                options.exit_after =
                    Some(value()?.parse().context("--exit-after expects a number")?);
            }
            other => bail!("unknown option {other}; try --help"),
        }
    }
    match (headless, screenshot) {
        (true, Some(path)) => options.action = Action::Screenshot(path),
        (false, None) => {}
        _ => bail!("--headless and --screenshot must be used together"),
    }
    if let Some(action) = updating {
        if check_mods || options.action != Action::Window {
            bail!("the update options go on their own");
        }
        options.action = action;
    }
    if check_mods {
        if options.action != Action::Window {
            bail!("--check-mods cannot be combined with --headless");
        }
        options.action = Action::CheckMods;
    } else if (!options.mod_dirs.is_empty() || !options.enable_mods.is_empty())
        && !matches!(options.action, Action::Screenshot(_))
    {
        bail!("--mods-dir and --enable-mod go with --check-mods or --screenshot");
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Result<Options> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn defaults_to_a_window() {
        assert_eq!(run("").unwrap().action, Action::Window);
    }

    #[test]
    fn parses_a_screenshot_request() {
        let o =
            run("--headless --screenshot a.png --size 640x480 --zoom 2 --rotation 3 --hover 1,2")
                .unwrap();
        assert_eq!(o.action, Action::Screenshot("a.png".into()));
        assert_eq!(o.size, (640, 480));
        assert_eq!((o.zoom, o.rotation), (Some(2), Rotation::new(3)));
        assert_eq!(o.hover, Some((1, 2)));
    }

    #[test]
    fn parses_view_settings() {
        let o = run("--time 21:30 --walls hidden --no-day-night").unwrap();
        assert_eq!(o.time, Some(21 * 60 + 30));
        assert_eq!((o.walls, o.day_night), (WallMode::Hidden, false));
    }

    #[test]
    fn parses_interface_options() {
        let line =
            "--ui-scale 2 --open mods --open servers --design a:server_design/b --pointer 30,10";
        let o = run(line).unwrap();
        assert_eq!(o.ui_scale, Some(200));
        assert_eq!(o.open, [Screen::Mods, Screen::Servers]);
        assert_eq!(o.design.as_deref(), Some("a:server_design/b"));
        assert_eq!(o.pointer, Some((30, 10)));
    }

    #[test]
    fn sizes_can_be_times_or_percent() {
        assert_eq!(run("--ui-scale 2").unwrap().ui_scale, Some(200));
        assert_eq!(run("--ui-scale 150%").unwrap().ui_scale, Some(150));
    }

    #[test]
    fn parses_rack_options() {
        let o = run("--rack 6 --front --port net:7:1 --port outlet:1:0 --show-cable 3").unwrap();
        assert_eq!((o.rack, o.front, o.show_cable), (Some(6), true, Some(3)));
        assert_eq!(
            o.ports,
            [
                End::Net { gear: 7, port: 1 },
                End::Outlet { pdu: 1, outlet: 0 }
            ]
        );
        assert!(run("--port net:7").is_err());
    }

    #[test]
    fn parses_building_options() {
        let o = run("--start a:start/b --commands c.toml --tool land --remove --drag 1,2,3.5,4 --center 5,6 --advance 90")
            .unwrap();
        assert_eq!(o.start.as_deref(), Some("a:start/b"));
        assert_eq!(o.commands, [PathBuf::from("c.toml")]);
        assert_eq!((o.tool.as_deref(), o.remove), (Some("land"), true));
        assert_eq!(o.drag, Some([1.0, 2.0, 3.5, 4.0]));
        assert_eq!(o.center, Some((5.0, 6.0)));
        assert_eq!(o.advance, 90);
    }

    #[test]
    fn parses_a_mod_check() {
        let o = run("--check-mods --mods-dir a --mods-dir b").unwrap();
        assert_eq!(o.action, Action::CheckMods);
        assert_eq!(o.mod_dirs, [PathBuf::from("a"), PathBuf::from("b")]);
    }

    #[test]
    fn rejects_bad_input() {
        for line in [
            "--headless",
            "--screenshot a.png",
            "--size 0x10",
            "--size 99999x10",
            "--zoom 0",
            "--rotation 4",
            "--hover 3",
            "--zoom",
            "--nope",
            "--time 24:00",
            "--time 9",
            "--walls low",
            "--ui-scale 6",
            "--ui-scale 40%",
            "--update --check-mods",
            "--open shop",
            "--design",
            "--pointer 3",
            "--drag 1,2,3",
            "--center 1",
            "--advance soon",
            "--advance 999999999",
            "--mods-dir a",
            "--check-mods --headless --screenshot a.png",
        ] {
            assert!(run(line).is_err(), "{line}");
        }
    }
}
