//! Command-line options.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use opendc_render::iso::{Camera, Rotation};

pub const HELP: &str = "\
OpenDC - an open source data center building game

Usage: opendc [OPTIONS]

  --headless              render without opening a window
  --screenshot <FILE>     write a PNG (requires --headless)
  --size <WxH>            screenshot size in pixels [default: 1280x800]
  --zoom <1-8>            starting zoom
  --rotation <0-3>        starting view rotation in quarter turns
  --hover <X,Y>           highlight a tile in the screenshot
  --exit-after <FRAMES>   close the window after this many frames (smoke tests)
  --check-mods            load all mods, print a report and exit; fails if any
                          mod could not be loaded
  --mods-dir <DIR>        also load mods from this folder (with --check-mods;
                          may be repeated)
  -h, --help              show this help
  -V, --version           show the version";

const MAX_SIDE: u32 = 8192;

#[derive(Debug, PartialEq)]
pub enum Action {
    Help,
    Version,
    Window,
    Screenshot(PathBuf),
    CheckMods,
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
}

fn pair<T: std::str::FromStr>(text: &str, separator: char) -> Option<(T, T)> {
    let (a, b) = text.split_once(separator)?;
    Some((a.parse().ok()?, b.parse().ok()?))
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
    };
    let mut check_mods = false;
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
            "--check-mods" => check_mods = true,
            "--mods-dir" => {
                let directory = PathBuf::from(value()?);
                options.mod_dirs.push(directory);
            }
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
    if check_mods {
        if options.action != Action::Window {
            bail!("--check-mods cannot be combined with --headless");
        }
        options.action = Action::CheckMods;
    } else if !options.mod_dirs.is_empty() {
        bail!("--mods-dir is only used with --check-mods so far");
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
            "--mods-dir a",
            "--check-mods --headless --screenshot a.png",
        ] {
            assert!(run(line).is_err(), "{line}");
        }
    }
}
