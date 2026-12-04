//! Save slots: one file for each, in a folder of their own.
//!
//! The folder is the usual one for the system. A `saves` folder or a
//! `portable.txt` file beside the program keeps them there instead, for a copy
//! of the game that travels on its own.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opendc_sim::{SaveError, SaveHeader, read_header};

const EXTENSION: &str = "odc";
/// Larger files than this are not saves.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// The slot that is written by the game itself.
pub const AUTOSAVE: &str = "Autosave";
pub const QUICKSAVE: &str = "Quicksave";

/// A save on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The file's name without its extension.
    pub file: String,
    /// What it holds, or why it cannot be said.
    pub header: Result<SaveHeader, SaveError>,
}

impl Slot {
    pub fn name(&self) -> &str {
        self.header.as_ref().map_or(&self.file, |h| &h.name)
    }

    fn written(&self) -> u64 {
        self.header.as_ref().map_or(0, |h| h.written)
    }
}

/// The game's own folder, which holds its settings and, unless told
/// otherwise, its saves.
fn root_for(
    beside: Option<&Path>,
    system: &str,
    var: impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let portable = beside.filter(|d| d.join("saves").is_dir() || d.join("portable.txt").is_file());
    if let Some(program) = portable {
        return program.to_owned();
    }
    let usual = match system {
        "windows" => set("APPDATA").map(|d| d.join("OpenDC")),
        "macos" => set("HOME").map(|d| d.join("Library/Application Support/OpenDC")),
        _ => set("XDG_DATA_HOME")
            .filter(|d| d.is_absolute())
            .or_else(|| set("HOME").map(|d| d.join(".local/share")))
            .map(|d| d.join("opendc")),
    };
    usual
        .or_else(|| beside.map(Path::to_owned))
        .unwrap_or_default()
}

/// Where saves go, and what decided it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub folder: PathBuf,
    /// `OPENDC_SAVES` names the folder, so a choice in the game cannot.
    pub fixed: bool,
    /// The player's own folder, if it cannot be found. The usual one is used
    /// until it is back, so that nothing is saved to a folder that only looks
    /// like the one that is kept in step.
    pub missing: Option<PathBuf>,
}

/// Where saves go, given where the program is, what the system says and the
/// folder the player has chosen.
fn place_for(
    beside: Option<&Path>,
    system: &str,
    var: impl Fn(&str) -> Option<OsString>,
    chosen: Option<&Path>,
) -> Place {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(folder) = set("OPENDC_SAVES") {
        return Place {
            folder,
            fixed: true,
            missing: None,
        };
    }
    let (there, missing) = match chosen {
        Some(folder) if folder.is_dir() => (Some(folder.to_owned()), None),
        other => (None, other.map(Path::to_owned)),
    };
    Place {
        folder: there.unwrap_or_else(|| root_for(beside, system, var).join("saves")),
        fixed: false,
        missing,
    }
}

/// The AppImage file that a program is running from, if it is from one. The
/// variables are passed on to anything an AppImage starts, so they count only
/// for a program inside it.
pub fn appimage(program: &Path, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let inside = PathBuf::from(var("APPDIR").filter(|v| !v.is_empty())?);
    let file = PathBuf::from(var("APPIMAGE").filter(|v| !v.is_empty())?);
    program.starts_with(inside).then_some(file)
}

/// Works with the folder that the game was started from. An AppImage's
/// contents cannot be written to, so there it is the folder of the file.
fn here<T>(work: impl FnOnce(Option<&Path>) -> T) -> T {
    let program = std::env::current_exe()
        .ok()
        .map(|program| appimage(&program, |name| std::env::var_os(name)).unwrap_or(program));
    work(program.as_deref().and_then(Path::parent))
}

pub fn place() -> Place {
    let chosen = crate::settings::Settings::load(&settings_file()).saves_folder;
    here(|beside| {
        let var = |name: &str| std::env::var_os(name);
        let chosen = chosen.as_deref().map(Path::new);
        place_for(beside, std::env::consts::OS, var, chosen)
    })
}

pub fn folder() -> PathBuf {
    place().folder
}

/// Where a search for a folder begins: the player's own.
pub fn home() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    var("HOME")
        .or_else(|| var("USERPROFILE"))
        .map_or_else(folder, PathBuf::from)
}

/// The folders inside one, by name, leaving out hidden ones. An empty path
/// stands for the list of drives that Windows has.
pub fn folders_in(at: &Path) -> Vec<PathBuf> {
    if at.as_os_str().is_empty() {
        return ('A'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .filter(|drive| drive.is_dir())
            .collect();
    }
    let Ok(entries) = fs::read_dir(at) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy());
            !name.is_some_and(|n| n.starts_with('.') || n.starts_with('$')) && p.is_dir()
        })
        .take(2000)
        .collect();
    found.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    found
}

/// The folder above one. Above a Windows drive is the list of drives.
pub fn above(at: &Path) -> Option<PathBuf> {
    match at.parent() {
        Some(parent) => Some(parent.to_owned()),
        None if cfg!(windows) && !at.as_os_str().is_empty() => Some(PathBuf::new()),
        None => None,
    }
}

/// The file that settings are kept in.
pub fn settings_file() -> PathBuf {
    here(|beside| {
        root_for(beside, std::env::consts::OS, |name| std::env::var_os(name)).join("settings.toml")
    })
}

/// Where the player puts mods of their own.
pub fn mods_folder() -> PathBuf {
    settings_file().with_file_name("mods")
}

/// Where the player puts music of their own.
pub fn music_folder() -> PathBuf {
    settings_file().with_file_name("music")
}

/// The file that server designs are shared through, beside the settings.
pub fn designs_file() -> PathBuf {
    settings_file().with_file_name("designs.toml")
}

/// Copies every save into a folder of its own beside the saves, before a build
/// that cannot load them comes in. Returns the folder, if there were any.
pub fn back_up(saves: &Path, label: &str) -> io::Result<Option<PathBuf>> {
    let into = saves
        .parent()
        .unwrap_or(saves)
        .join("save-backups")
        .join(label);
    let mut copied = false;
    let entries = match fs::read_dir(saves) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == EXTENSION)
            && let Some(name) = path.file_name()
        {
            fs::create_dir_all(&into)?;
            fs::copy(&path, into.join(name))?;
            copied = true;
        }
    }
    Ok(copied.then_some(into))
}

/// A file name that is safe on every system, made from what the player typed.
pub fn file_name(name: &str) -> String {
    let kept: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let kept = kept.trim().to_owned();
    // Names that Windows keeps for itself.
    let upper = kept.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.ends_with(|c: char| c.is_ascii_digit()));
    if kept.is_empty() || reserved {
        format!("save_{kept}")
    } else {
        kept
    }
}

fn path(folder: &Path, file: &str) -> PathBuf {
    folder.join(format!("{file}.{EXTENSION}"))
}

pub fn read(folder: &Path, file: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path(folder, file))?
        .take(MOST_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Writes a slot. The old one is only replaced once the new one is whole.
// A browser has no files to close; the demo never saves.
#[cfg_attr(target_arch = "wasm32", allow(clippy::drop_non_drop))]
pub fn write(folder: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let part = folder.join(format!("{file}.part"));
    let mut output = fs::File::create(&part)?;
    output.write_all(bytes)?;
    output.sync_all()?;
    drop(output);
    fs::rename(part, path(folder, file))
}

pub fn delete(folder: &Path, file: &str) -> io::Result<()> {
    fs::remove_file(path(folder, file))
}

/// The saves in a folder, the newest first.
pub fn list(folder: &Path) -> Vec<Slot> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut slots: Vec<Slot> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|p| {
            let file = p.file_stem()?.to_str()?.to_owned();
            let header = read(folder, &file)
                .map_err(|_| SaveError::Damaged)
                .and_then(|bytes| read_header(&bytes));
            Some(Slot { file, header })
        })
        .collect();
    slots.sort_by(|a, b| b.written().cmp(&a.written()).then(a.file.cmp(&b.file)));
    slots
}

/// Which of the game's own saves, as (file, time written), are older than the
/// newest `keep`. The one kept at exit is not among them.
fn stale_autosaves(mut found: Vec<(String, u64)>, keep: usize) -> Vec<String> {
    let prefix = format!("{AUTOSAVE} ");
    found.retain(|(file, _)| file.starts_with(&prefix));
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    found.into_iter().skip(keep).map(|(file, _)| file).collect()
}

/// Throws away the game's own saves but the newest `keep`.
pub fn prune_autosaves(folder: &Path, keep: usize) {
    let found = list(folder)
        .into_iter()
        .map(|s| {
            let written = s.written();
            (s.file, written)
        })
        .collect();
    for file in stale_autosaves(found, keep) {
        if let Err(error) = delete(folder, &file) {
            log::warn!("could not delete the old autosave {file}: {error}");
        }
    }
}

/// Seconds since 1970, by the computer's clock.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_oldest_autosaves_are_stale() {
        let found = vec![
            ("Autosave 2027-01-01 10_00".to_owned(), 10),
            ("Autosave 2027-01-01 11_00".to_owned(), 30),
            ("Autosave 2027-01-01 12_00".to_owned(), 20),
            ("Autosave".to_owned(), 1),
            ("Mine".to_owned(), 2),
        ];
        let stale = super::stale_autosaves(found, 2);
        assert_eq!(stale, ["Autosave 2027-01-01 10_00"]);
    }

    use super::*;

    fn place_for_test(
        beside: Option<&Path>,
        system: &str,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> PathBuf {
        place_for(beside, system, var, None).folder
    }

    #[test]
    fn looking_for_a_folder_shows_folders_that_are_not_hidden() {
        let root = std::env::temp_dir().join(format!("opendc-browse-{}", std::process::id()));
        for name in ["b", "A", ".hidden", "$bin"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::write(root.join("file"), "").unwrap();
        assert_eq!(folders_in(&root), [root.join("A"), root.join("b")]);
        assert_eq!(above(&root.join("A")), Some(root.clone()));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_chosen_folder_is_used_only_while_it_is_there() {
        let there = std::env::temp_dir();
        let gone = there.join("opendc-no-such-folder");
        let none = |_: &str| None;
        let place = place_for(None, "linux", none, Some(&there));
        assert_eq!((place.folder, place.missing), (there.clone(), None));
        let place = place_for(None, "linux", none, Some(&gone));
        assert_eq!(place.folder, Path::new("saves"));
        assert_eq!(place.missing, Some(gone));
        // What the system is told comes first.
        let told = |name: &str| (name == "OPENDC_SAVES").then(|| "/mine".into());
        let place = place_for(None, "linux", told, Some(&there));
        assert_eq!(place.folder, Path::new("/mine"));
        assert!(place.fixed);
    }

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn each_system_has_its_usual_folder() {
        let at = |system, pairs| place_for_test(None, system, env(pairs));
        assert_eq!(
            at("windows", &[("APPDATA", "/roaming")]),
            Path::new("/roaming/OpenDC/saves")
        );
        assert_eq!(
            at("macos", &[("HOME", "/h")]),
            Path::new("/h/Library/Application Support/OpenDC/saves")
        );
        assert_eq!(
            at("linux", &[("HOME", "/h")]),
            Path::new("/h/.local/share/opendc/saves")
        );
        // Only an absolute path counts, and what is one depends on the system
        // the test runs on.
        let (data, under) = if cfg!(windows) {
            (r"C:\d", r"C:\d\opendc\saves")
        } else {
            ("/d", "/d/opendc/saves")
        };
        let moved = move |name: &str| match name {
            "HOME" => Some(OsString::from("/h")),
            "XDG_DATA_HOME" => Some(OsString::from(data)),
            _ => None,
        };
        assert_eq!(place_for_test(None, "linux", moved), Path::new(under));
        assert_eq!(
            at("linux", &[("HOME", "/h"), ("OPENDC_SAVES", "/mine")]),
            Path::new("/mine")
        );
        assert_eq!(at("linux", &[]), Path::new("saves"));
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name(" My game 2 "), "My game 2");
        assert_eq!(file_name("../../etc/passwd"), "______etc_passwd");
        assert_eq!(file_name("con"), "save_con");
        assert_eq!(file_name("LPT1"), "save_LPT1");
        assert_eq!(file_name("   "), "save_");
    }

    #[test]
    fn slots_are_written_listed_and_deleted() {
        let folder = std::env::temp_dir().join(format!("opendc-saves-{}", std::process::id()));
        write(&folder, "one", b"not a save").unwrap();
        write(&folder, "one", b"still not").unwrap();
        assert_eq!(read(&folder, "one").unwrap(), b"still not");
        let listed = list(&folder);
        assert_eq!(listed.len(), 1, "no part files are left");
        assert_eq!(listed[0].header, Err(SaveError::NotASave));
        delete(&folder, "one").unwrap();
        assert!(list(&folder).is_empty());
        fs::remove_dir_all(folder).unwrap();
    }
}
