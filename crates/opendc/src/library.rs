//! Server designs shared by every game. They are kept in a file beside the
//! settings, and each game's own list is brought into step with it when the
//! game is begun or loaded. A game gets its designs by ordinary commands, so
//! the simulation knows nothing of the file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use opendc_sim::Command;
use opendc_sim::server::{Design, SavedDesign};
use serde::{Deserialize, Serialize};

/// Larger files than this are not a library of designs.
const MOST_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Kept {
    name: String,
    design: Design,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    /// Names that have been deleted, so that an older save does not bring
    /// them back.
    #[serde(default)]
    removed: BTreeSet<String>,
    #[serde(default, rename = "design")]
    designs: Vec<Kept>,
}

#[derive(Default)]
pub struct Library {
    /// By name, which is how a design is known from one game to another.
    designs: BTreeMap<String, Design>,
    removed: BTreeSet<String>,
    /// Nothing is written in the browser.
    file: Option<PathBuf>,
}

impl Library {
    /// The library in a file. A file that cannot be understood is set aside,
    /// so that it is not written over.
    pub fn open(file: Option<PathBuf>) -> Self {
        let mut library = Self::default();
        if let Some(file) = &file {
            let fits = fs::metadata(file).is_ok_and(|m| m.len() <= MOST_BYTES);
            let read = fits.then(|| fs::read_to_string(file));
            match read.map(|text| text.map(|text| toml::from_str::<File>(&text))) {
                Some(Ok(Ok(found))) => {
                    library.removed = found.removed;
                    let designs = found.designs.into_iter();
                    library.designs = designs.map(|k| (k.name, k.design)).collect();
                }
                None if !file.exists() => {}
                _ => {
                    log::warn!("the saved designs cannot be read; setting the file aside");
                    if let Err(error) = fs::rename(file, file.with_extension("damaged")) {
                        log::warn!("could not set it aside: {error}");
                        return library;
                    }
                }
            }
        }
        library.file = file;
        library
    }

    fn write(&self) -> io::Result<()> {
        let Some(path) = &self.file else {
            return Ok(());
        };
        let file = File {
            removed: self.removed.clone(),
            designs: self
                .designs
                .iter()
                .map(|(name, design)| Kept {
                    name: name.clone(),
                    design: design.clone(),
                })
                .collect(),
        };
        let text = toml::to_string(&file).map_err(io::Error::other)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = path.with_extension("new");
        fs::write(&new, text)?;
        fs::rename(&new, Path::new(path))
    }

    /// For a game that has just been begun or loaded: takes in the designs
    /// that only it has, and says how to bring it into step with the rest.
    pub fn adopt(&mut self, held: &[SavedDesign]) -> (Vec<Command>, io::Result<()>) {
        let mut taken_in = false;
        for saved in held {
            if !self.designs.contains_key(&saved.name) && !self.removed.contains(&saved.name) {
                self.designs
                    .insert(saved.name.clone(), saved.design.clone());
                taken_in = true;
            }
        }
        let mut commands = Vec::new();
        // Deletions go first, to make room.
        for saved in held {
            if !self.designs.contains_key(&saved.name) {
                commands.push(Command::DeleteDesign {
                    number: saved.number,
                });
            }
        }
        for (name, design) in &self.designs {
            let had = held.iter().find(|s| s.name == *name);
            if had.is_none_or(|s| s.design != *design) {
                commands.push(Command::SaveDesign {
                    number: had.map(|s| s.number),
                    name: name.clone(),
                    design: design.clone(),
                });
            }
        }
        let written = if taken_in { self.write() } else { Ok(()) };
        (commands, written)
    }

    /// Takes over what the player has just changed in a game's list.
    pub fn follow(&mut self, before: &[SavedDesign], after: &[SavedDesign]) -> io::Result<()> {
        let mut changed = false;
        for old in before {
            if !after.iter().any(|new| new.name == old.name) {
                self.designs.remove(&old.name);
                self.removed.insert(old.name.clone());
                changed = true;
            }
        }
        for new in after {
            if !before.contains(new) {
                self.removed.remove(&new.name);
                self.designs.insert(new.name.clone(), new.design.clone());
                changed = true;
            }
        }
        if changed { self.write() } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Clock;

    fn game(registry: &opendc_data::Registry) -> Clock {
        let region = crate::usual_region();
        let start = crate::starts(registry)[0].clone();
        Clock::new(registry, &start, &region, Default::default(), 8 * 60).unwrap()
    }

    /// Issues a command as the player would, with the library following.
    fn issue(
        library: &mut Library,
        registry: &opendc_data::Registry,
        clock: &mut Clock,
        command: Command,
    ) {
        let before = clock.game().shop().designs().to_vec();
        clock.apply(registry, &command).unwrap();
        library
            .follow(&before, clock.game().shop().designs())
            .unwrap();
    }

    fn join(library: &mut Library, registry: &opendc_data::Registry, clock: &mut Clock) {
        let (commands, written) = library.adopt(clock.game().shop().designs());
        written.unwrap();
        for command in commands {
            clock.apply(registry, &command).unwrap();
        }
    }

    fn names(clock: &Clock) -> Vec<String> {
        let designs = clock.game().shop().designs();
        let mut names: Vec<String> = designs.iter().map(|d| d.name.clone()).collect();
        names.sort();
        names
    }

    #[test]
    fn designs_pass_from_game_to_game_and_stay_deleted() {
        let registry = crate::mods::load_bundled().unwrap().0.registry;
        let folder = std::env::temp_dir().join(format!("opendc-library-{}", std::process::id()));
        let file = folder.join("designs.toml");
        let design = registry
            .server_design
            .keys()
            .map(|id| Design::from_preset(&registry, &registry.server_design[id].spec).unwrap())
            .next()
            .unwrap();
        let save = |number: Option<u32>, name: &str| Command::SaveDesign {
            number,
            name: name.into(),
            design: design.clone(),
        };

        let mut library = Library::open(Some(file.clone()));
        let mut first = game(&registry);
        issue(&mut library, &registry, &mut first, save(None, "Web"));
        issue(&mut library, &registry, &mut first, save(None, "Files"));
        // A copy of the game as it was, as a save file would be.
        let mut old = game(&registry);
        join(&mut library, &registry, &mut old);
        assert_eq!(names(&old), ["Files", "Web"]);

        // Read afresh, as on the next run: renamed and deleted.
        let mut library = Library::open(Some(file.clone()));
        let number = |clock: &Clock, name: &str| {
            let designs = clock.game().shop().designs();
            designs.iter().find(|d| d.name == name).unwrap().number
        };
        let web = number(&first, "Web");
        issue(&mut library, &registry, &mut first, save(Some(web), "Site"));
        let files = number(&first, "Files");
        issue(
            &mut library,
            &registry,
            &mut first,
            Command::DeleteDesign { number: files },
        );
        join(&mut library, &registry, &mut old);
        assert_eq!(names(&old), ["Site"]);

        // A design that only a save has is taken in.
        let mut other = game(&registry);
        other.apply(&registry, &save(None, "Mail")).unwrap();
        join(&mut library, &registry, &mut other);
        assert_eq!(names(&other), ["Mail", "Site"]);
        // Saving a deleted name again brings it back for good.
        issue(&mut library, &registry, &mut other, save(None, "Files"));
        join(&mut library, &registry, &mut first);
        assert_eq!(names(&first), ["Files", "Mail", "Site"]);

        fs::write(&file, "not = [ toml").unwrap();
        let library = Library::open(Some(file.clone()));
        assert!(library.designs.is_empty());
        assert!(file.with_extension("damaged").exists());
        fs::remove_file(file.with_extension("damaged")).unwrap();
        fs::remove_dir(&folder).unwrap();
    }
}
