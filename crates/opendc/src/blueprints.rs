//! The player's rack blueprints, one file each in a folder beside the saves,
//! and those that mods come with. They belong to no one game.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use opendc_data::Registry;
use opendc_sim::blueprint::{BlueprintFile, BlueprintFileError, MAX_BLUEPRINT_BYTES};

use crate::saves::file_name;

/// The folder they are kept in, inside the saves folder, so that they go
/// wherever the saves are kept in step.
pub const FOLDER: &str = "blueprints";
const EXTENSION: &str = "toml";
/// More files than this are not looked at.
const MOST_FILES: usize = 1000;

/// Which blueprint is meant.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// The player's own, by the file's name without its extension.
    Mine(String),
    Mod {
        id: String,
        file: String,
    },
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    pub file: BlueprintFile,
    /// When the file was last written, in seconds since 1970.
    pub written: u64,
}

impl Entry {
    pub fn is_mine(&self) -> bool {
        matches!(self.key, Key::Mine(_))
    }
}

#[derive(Debug, Default)]
pub struct Blueprints {
    /// None where nothing is kept, as in the browser.
    folder: Option<PathBuf>,
    entries: Vec<Entry>,
    /// Files that could not be read, with why.
    pub broken: Vec<(String, String)>,
    /// Grows whenever anything changes.
    pub changes: u64,
}

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}

/// The text of a file that may be anything.
fn read_limited(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    fs::File::open(path)?
        .take(MAX_BLUEPRINT_BYTES as u64 + 1)
        .read_to_string(&mut text)?;
    Ok(text)
}

fn parse(path: &Path) -> io::Result<Result<BlueprintFile, BlueprintFileError>> {
    Ok(BlueprintFile::parse(&read_limited(path)?))
}

/// Writes a file so that the old one is only replaced once the new one is
/// whole.
fn write(path: &Path, file: &BlueprintFile) -> io::Result<()> {
    let text = file.to_text().map_err(failed)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(part, path)
}

/// A path in a folder, for a name, that nothing is at yet.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    let stem = file_name(name);
    let at = |n: u32| {
        let stem = if n == 1 {
            stem.clone()
        } else {
            format!("{stem} {n}")
        };
        folder.join(format!("{stem}.{EXTENSION}"))
    };
    (1..).map(at).find(|p| !p.exists()).unwrap_or_else(|| at(1))
}

impl Blueprints {
    pub fn new(folder: Option<PathBuf>, registry: &Registry) -> Self {
        let mut all = Self {
            folder,
            ..Self::default()
        };
        all.reload(registry);
        all
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Looks in another folder, as when the saves are moved.
    pub fn set_folder(&mut self, folder: Option<PathBuf>, registry: &Registry) {
        self.folder = folder;
        self.reload(registry);
    }

    /// The player's own first, then those of mods, each by name.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, key: &Key) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == *key)
    }

    fn path(&self, stem: &str) -> io::Result<PathBuf> {
        let folder = self.folder.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        Ok(folder.join(format!("{stem}.{EXTENSION}")))
    }

    /// Reads everything afresh: files may have been put in or taken out.
    pub fn reload(&mut self, registry: &Registry) {
        let mut entries = Vec::new();
        let mut broken = Vec::new();
        let listing = self.folder.as_ref().and_then(|f| fs::read_dir(f).ok());
        let paths = listing
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == EXTENSION) && p.is_file())
            .take(MOST_FILES);
        for path in paths {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            match parse(&path) {
                Ok(Ok(file)) => {
                    let written = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    entries.push(Entry {
                        key: Key::Mine(stem.to_owned()),
                        file,
                        written,
                    });
                }
                Ok(Err(why)) => broken.push((stem.to_owned(), why.to_string())),
                Err(why) => broken.push((stem.to_owned(), why.to_string())),
            }
        }
        for found in &registry.blueprint_files {
            match BlueprintFile::parse(&found.text) {
                Ok(file) => entries.push(Entry {
                    key: Key::Mod {
                        id: found.mod_id.clone(),
                        file: found.file.clone(),
                    },
                    file,
                    written: 0,
                }),
                Err(why) => broken.push((found.file.clone(), why.to_string())),
            }
        }
        entries.sort_by_cached_key(|e| (!e.is_mine(), e.file.name.to_lowercase(), e.key.clone()));
        broken.sort();
        self.entries = entries;
        self.broken = broken;
        self.changes += 1;
    }

    /// Whether one of the player's own goes by a name.
    pub fn taken(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|e| e.is_mine() && e.file.name.eq_ignore_ascii_case(name))
    }

    /// A name like this one that none of the player's own has.
    pub fn free_name(&self, name: &str) -> String {
        if !self.taken(name) {
            return name.to_owned();
        }
        let short: String = name.chars().take(opendc_sim::MAX_NAME_CHARS - 4).collect();
        (2..)
            .map(|n| format!("{short} {n}"))
            .find(|n| !self.taken(n))
            .unwrap_or(short)
    }

    /// Keeps a blueprint as a new file.
    pub fn add(&mut self, registry: &Registry, file: &BlueprintFile) -> io::Result<Key> {
        let folder = self.folder.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        let path = free_path(folder, &file.name);
        write(&path, file)?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let key = Key::Mine(stem.to_owned());
        self.reload(registry);
        Ok(key)
    }

    /// Writes over one of the player's own. The file keeps its name, which
    /// others may know it by.
    pub fn replace(
        &mut self,
        registry: &Registry,
        key: &Key,
        file: &BlueprintFile,
    ) -> io::Result<()> {
        let Key::Mine(stem) = key else {
            return Err(io::ErrorKind::PermissionDenied.into());
        };
        write(&self.path(stem)?, file)?;
        self.reload(registry);
        Ok(())
    }

    pub fn delete(&mut self, registry: &Registry, key: &Key) -> io::Result<()> {
        let Key::Mine(stem) = key else {
            return Err(io::ErrorKind::PermissionDenied.into());
        };
        fs::remove_file(self.path(stem)?)?;
        self.reload(registry);
        Ok(())
    }

    /// Takes a copy of a file from anywhere into the library.
    pub fn import(&mut self, registry: &Registry, from: &Path) -> io::Result<Key> {
        let mut file = parse(from)?.map_err(failed)?;
        file.name = self.free_name(&file.name);
        self.add(registry, &file)
    }

    /// Puts a copy of a blueprint in a folder, writing over nothing. Returns
    /// where it went.
    pub fn export(&self, key: &Key, into: &Path) -> io::Result<PathBuf> {
        let entry = self.get(key).ok_or(io::ErrorKind::NotFound)?;
        let path = free_path(into, &entry.file.name);
        write(&path, &entry.file)?;
        Ok(path)
    }
}

/// The folders inside one, and the files that might be blueprints.
pub fn look_in(at: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let folders = crate::saves::folders_in(at);
    let mut files: Vec<PathBuf> = fs::read_dir(at)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            !hidden && p.extension().is_some_and(|x| x == EXTENSION) && p.is_file()
        })
        .take(MOST_FILES)
        .collect();
    files.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    (folders, files)
}

/// Shows a folder in the system's own file browser.
pub fn show_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program).arg(folder).spawn()?;
    // Waited for elsewhere, so that it leaves nothing behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use opendc_sim::blueprint::{Blueprint, BlueprintRack};
    use opendc_sim::plant::Facing;

    use super::*;

    fn file(name: &str) -> BlueprintFile {
        let rack = BlueprintRack {
            x: 0,
            y: 0,
            facing: Facing::PosY,
            part: "base:rack/open_42".parse().unwrap(),
            rented: false,
            units: Vec::new(),
        };
        BlueprintFile::new(
            name,
            Blueprint {
                racks: vec![rack],
                ..Blueprint::default()
            },
        )
    }

    #[test]
    fn blueprints_are_kept_passed_on_and_thrown_away() {
        let root = std::env::temp_dir().join(format!("opendc-blueprints-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (mine, elsewhere) = (root.join("mine"), root.join("elsewhere"));
        let registry = Registry::default();
        let mut library = Blueprints::new(Some(mine.clone()), &registry);
        assert!(library.entries().is_empty());
        let first = library.add(&registry, &file("Web")).unwrap();
        let name = library.free_name("Web");
        assert_eq!(name, "Web 2");
        let second = library.add(&registry, &file(&name)).unwrap();
        assert_ne!(first, second);

        let sent = library.export(&first, &elsewhere).unwrap();
        let again = library.export(&first, &elsewhere).unwrap();
        assert_ne!(sent, again, "nothing is written over");
        let imported = library.import(&registry, &sent).unwrap();
        assert_eq!(library.get(&imported).unwrap().file.name, "Web 3");

        let mut renamed = library.get(&first).unwrap().file.clone();
        renamed.name = "Front end".into();
        library.replace(&registry, &first, &renamed).unwrap();
        assert_eq!(library.get(&first).unwrap().file.name, "Front end");
        library.delete(&registry, &second).unwrap();
        assert_eq!(library.entries().len(), 2);

        // What cannot be read is named, and left where it is.
        fs::write(mine.join("junk.toml"), "not a blueprint").unwrap();
        library.reload(&registry);
        assert_eq!(library.broken.len(), 1);
        assert!(mine.join("junk.toml").exists());
        assert!(library.import(&registry, &mine.join("junk.toml")).is_err());
        let (_, files) = look_in(&elsewhere);
        assert_eq!(files.len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    /// Those of the base game: each can be had in one region and put down in
    /// a room that has the trays for it.
    #[test]
    fn the_ready_made_blueprints_can_all_be_had() {
        let registry = crate::mods::load_bundled().unwrap().0.registry;
        let library = Blueprints::new(None, &registry);
        assert!(library.broken.is_empty(), "{:?}", library.broken);
        assert_eq!(library.entries().len(), 4);
        let start = crate::hud::starts(&registry)[0].clone();
        for entry in library.entries() {
            assert!(!entry.is_mine());
            let mut fine = 0;
            for region in ["base:region/na", "base:region/eu"] {
                let region = region.parse().unwrap();
                let clock = crate::clock::Clock::new(
                    &registry,
                    &start,
                    &region,
                    Default::default(),
                    8 * 60,
                )
                .unwrap();
                let game = clock.game();
                let blueprint = &entry.file.blueprint;
                if !game.blueprint_troubles(&registry, blueprint).is_empty() {
                    continue;
                }
                fine += 1;
                let bench = game.workbench(&registry, blueprint).unwrap();
                assert!(bench.left_out.is_empty(), "{:?}", bench.left_out);
                // The same, though the cables may be listed in another
                // order.
                let sorted = |b: &Blueprint| {
                    let mut cables: Vec<String> =
                        b.cables.iter().map(|c| format!("{c:?}")).collect();
                    cables.sort();
                    (b.racks.clone(), cables)
                };
                let read = bench.read().expect("a rack stands there");
                assert_eq!(sorted(&read), sorted(blueprint), "{:?}", entry.key);
            }
            assert_eq!(fine, 1, "{:?} suits one mains", entry.key);
        }
    }
}
