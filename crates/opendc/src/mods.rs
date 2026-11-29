//! Finding the mods that ship with the game, and the mod check report.

use crate::audio;
use opendc_audio::Track;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use opendc_data::{
    BASE_MOD, Id, Limits, LoadOutcome, ModSource, Registry, SourceError, discover, load,
};
use opendc_sim::blueprint::BlueprintFile;
use opendc_sim::server::Design;

use crate::hud::words;
use crate::strings::Strings;

/// Places the bundled `mods` folder can be, relative to the executable. The
/// working directory is deliberately not searched.
fn bundled_candidates(executable_dir: &Path) -> Vec<PathBuf> {
    let mut candidates = vec![
        // Linux and Windows packages.
        executable_dir.join("mods"),
        // Inside a macOS app bundle.
        executable_dir.join("../Resources/mods"),
    ];
    // A Cargo build: `target/<profile>` or `target/<triple>/<profile>`.
    if let Some(target) = executable_dir
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "target"))
        && let Some(workspace) = target.parent()
    {
        candidates.push(workspace.join("mods"));
    }
    candidates
}

fn bundled_dir() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("cannot locate the game")?;
    let directory = executable
        .parent()
        .context("the game has no parent folder")?;
    bundled_candidates(directory)
        .into_iter()
        .find(|c| c.join(BASE_MOD).join("mod.toml").is_file())
        .context("the 'mods' folder that belongs next to the game is missing")
}

/// The mods that come with the game to show what mods can do. They are off
/// until the player turns them on.
pub const EXAMPLES: [&str; 2] = ["painted-walls", "town-fair"];

/// Which mods the player wants, and in what order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// Examples that have been turned on.
    pub on: BTreeSet<String>,
    /// Other mods that have been turned off. A mod that is new is on.
    pub off: BTreeSet<String>,
    /// The preferred load order. Mods that are not in it come after, by ID.
    pub order: Vec<String>,
}

impl Choice {
    pub fn is_on(&self, id: &str) -> bool {
        id == BASE_MOD
            || self.on.contains(id)
            || (!EXAMPLES.contains(&id) && !self.off.contains(id))
    }

    pub fn set(&mut self, id: &str, on: bool) {
        if id == BASE_MOD {
            return;
        }
        let example = EXAMPLES.contains(&id);
        if on {
            self.off.remove(id);
            if example {
                self.on.insert(id.to_owned());
            }
        } else {
            self.on.remove(id);
            if !example {
                self.off.insert(id.to_owned());
            }
        }
    }

    /// IDs in the order they are to load, the base game first. A mod's own
    /// needs can still move it later.
    pub fn arrange<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut rest: BTreeSet<&str> = ids.into_iter().collect();
        let mut arranged = Vec::new();
        let preferred = std::iter::once(BASE_MOD).chain(self.order.iter().map(String::as_str));
        for id in preferred {
            if rest.remove(id) {
                arranged.push(id.to_owned());
            }
        }
        arranged.extend(rest.into_iter().map(str::to_owned));
        arranged
    }
}

/// A mod that is there to be played with, whether or not it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: String,
}

fn installed(sources: &[ModSource]) -> Vec<Installed> {
    let mut found: Vec<Installed> = Vec::new();
    for source in sources {
        let Ok(manifest) = source.manifest() else {
            continue;
        };
        if found.iter().all(|m| m.id != manifest.id) {
            found.push(Installed {
                id: manifest.id,
                name: manifest.name,
                version: manifest.version.to_string(),
                description: manifest.description,
                authors: manifest.authors.join(", "),
            });
        }
    }
    found
}

/// The content to play with, and everything there is to choose it from.
pub struct Playing {
    pub outcome: LoadOutcome,
    /// Why any mod files could not be read.
    pub unreadable: Vec<String>,
    pub installed: Vec<Installed>,
    /// The music of the mods that were loaded.
    pub music: Vec<Track>,
}

/// Mod files come from strangers, so their text must not control the terminal.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\n' {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

fn describe(outcome: &LoadOutcome) -> String {
    let report = &outcome.report;
    let mut out = String::from("Loaded, in order:\n");
    for m in &report.loaded {
        let _ = writeln!(out, "  {} {}  {}", m.id, m.version, m.name);
    }
    if !report.disabled.is_empty() {
        out.push_str("Not loaded:\n");
        for d in &report.disabled {
            let _ = writeln!(out, "  {}: {}", d.id, d.reason);
        }
    }
    if !report.conflicts.is_empty() {
        out.push_str("Conflicts (the later mod wins):\n");
        for c in &report.conflicts {
            let field = if c.field.is_empty() {
                "the whole entry"
            } else {
                &c.field
            };
            let _ = writeln!(
                out,
                "  {}, {field}: {} overrides {}",
                c.target, c.winner, c.overridden
            );
        }
    }
    out.push_str("Content:\n");
    for (kind, count) in outcome.registry.counts() {
        let _ = writeln!(out, "  {kind}: {count}");
    }
    let _ = writeln!(out, "Parts for sale: {}", outcome.registry.part_count());
    let _ = writeln!(
        out,
        "Content fingerprint: {:016x}",
        outcome.registry.fingerprint()
    );
    printable(&out)
}

/// The ready-made server designs that break a fitting rule, and so are not
/// offered in the game, with the reason for each.
fn broken_designs(registry: &Registry, strings: &Strings) -> Vec<(Id, String)> {
    registry
        .server_design
        .iter()
        .filter_map(|(id, entry)| {
            let reason = Design::from_preset(registry, &entry.spec).err()?;
            Some((id.clone(), words::say(strings, &reason)))
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn bundled_sources() -> Result<(Vec<ModSource>, Vec<SourceError>)> {
    Ok(discover(&bundled_dir()?, Limits::default()))
}

/// A browser has no folders, so the base game is built into the demo.
#[cfg(target_arch = "wasm32")]
fn bundled_sources() -> Result<(Vec<ModSource>, Vec<SourceError>)> {
    Ok((vec![crate::bundled::base()], Vec::new()))
}

/// Loads the chosen mods from those that ship with the game and any in
/// `folders`.
pub fn load_chosen(choice: &Choice, folders: &[PathBuf]) -> Result<Playing> {
    let (mut sources, mut errors) = bundled_sources()?;
    let mut read = vec![bundled_dir_if_any()];
    for folder in folders {
        // A copy that travels keeps both in one folder.
        let real = folder.canonicalize().ok();
        if real.is_none() || read.contains(&real) {
            continue;
        }
        read.push(real);
        let (found, failed) = discover(folder, Limits::default());
        sources.extend(found);
        errors.extend(failed);
    }
    let unreadable: Vec<String> = errors.iter().map(ToString::to_string).collect();
    for error in &unreadable {
        log::warn!("{}", printable(&format!("cannot read {error}")));
    }
    let installed = installed(&sources);
    // A source without a readable manifest stays, to be reported.
    let ids: Vec<String> = sources.iter().filter_map(ModSource::id).collect();
    let mut wanted = choice.arrange(ids.iter().map(String::as_str));
    wanted.retain(|id| choice.is_on(id));
    // Music is read from folder mods only, and as it is played.
    let places: Vec<(String, PathBuf)> = sources
        .iter()
        .filter_map(|s| Some((s.id()?, PathBuf::from(&s.origin).join("music"))))
        .collect();
    let outcome = load(sources, Some(&wanted))?;
    let music = outcome
        .report
        .loaded
        .iter()
        .filter_map(|m| places.iter().find(|(id, _)| *id == m.id))
        .flat_map(|(id, folder)| audio::tracks_in(folder, id))
        .collect();
    for disabled in &outcome.report.disabled {
        let message = format!("mod {} not loaded: {}", disabled.id, disabled.reason);
        log::warn!("{}", printable(&message));
    }
    Ok(Playing {
        outcome,
        unreadable,
        installed,
        music,
    })
}

/// Loads the game as it comes: the base game, and no example mods.
pub fn load_bundled() -> Result<(LoadOutcome, Vec<String>)> {
    let playing = load_chosen(&Choice::default(), &[])?;
    Ok((playing.outcome, playing.unreadable))
}

#[cfg(not(target_arch = "wasm32"))]
fn bundled_dir_if_any() -> Option<PathBuf> {
    bundled_dir().ok()?.canonicalize().ok()
}

#[cfg(target_arch = "wasm32")]
fn bundled_dir_if_any() -> Option<PathBuf> {
    None
}

/// The fingerprint of the game's own content, without any other mods. A save
/// made with it loads in a build that has the same.
pub fn base_fingerprint() -> Result<u64> {
    let (sources, _) = bundled_sources()?;
    let base = sources
        .into_iter()
        .filter(|s| s.id().as_deref() == Some(BASE_MOD))
        .collect();
    Ok(load(base, None)?.registry.fingerprint())
}

/// The blueprints of mods that cannot be read, or that name parts no mod
/// offers.
fn broken_blueprints(registry: &Registry) -> Vec<(String, String)> {
    let mut broken = Vec::new();
    for found in &registry.blueprint_files {
        let file = format!("{}/{}", found.mod_id, found.file);
        match BlueprintFile::parse(&found.text) {
            Ok(blueprint) => {
                let unknown = blueprint
                    .blueprint
                    .parts()
                    .into_iter()
                    .chain(blueprint.blueprint.structure_kinds())
                    .find(|id| registry.name_of(id).is_none());
                if let Some(id) = unknown {
                    broken.push((file, format!("nothing offers {id}")));
                }
            }
            Err(why) => broken.push((file, why.to_string())),
        }
    }
    broken
}

/// Loads the bundled mods and any in `extra`, and prints what happened.
pub fn check(extra: &[PathBuf]) -> Result<()> {
    let bundled = bundled_dir()?;
    let mut sources = Vec::new();
    let mut unreadable = Vec::new();
    for directory in std::iter::once(&bundled).chain(extra) {
        if !directory.is_dir() {
            bail!("{} is not a folder", directory.display());
        }
        let (found, errors) = discover(directory, Limits::default());
        sources.extend(found);
        unreadable.extend(errors);
    }
    for error in &unreadable {
        println!("{}", printable(&format!("Cannot read {error}")));
    }
    let outcome = load(sources, None)?;
    print!("{}", describe(&outcome));
    let strings = Strings::new(&outcome.registry, "en");
    let designs = broken_designs(&outcome.registry, &strings);
    for (id, reason) in &designs {
        println!(
            "{}",
            printable(&format!("Server design {id} cannot be built: {reason}"))
        );
    }
    let blueprints = broken_blueprints(&outcome.registry);
    for (file, why) in &blueprints {
        println!(
            "{}",
            printable(&format!("Blueprint {file} cannot be used: {why}"))
        );
    }
    let scripts = crate::scripting::try_out(&outcome);
    for (id, why) in &scripts {
        println!("{}", printable(&format!("Script of {id} failed: {why}")));
    }
    if !scripts.is_empty() {
        bail!("{} mod script(s) failed", scripts.len());
    }
    let failed = unreadable.len() + outcome.report.disabled.len();
    if failed == 0 && !designs.is_empty() {
        bail!("{} server design(s) cannot be built", designs.len());
    }
    if failed > 0 {
        bail!("{failed} mod(s) could not be loaded");
    }
    if !blueprints.is_empty() {
        bail!("{} blueprint(s) cannot be used", blueprints.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_chosen_and_arranged() {
        let mut choice = Choice::default();
        assert!(choice.is_on("base") && choice.is_on("mine"));
        assert!(!choice.is_on("painted-walls"));
        choice.set("painted-walls", true);
        choice.set("mine", false);
        choice.set("base", false);
        assert!(choice.is_on("base") && choice.is_on("painted-walls"));
        assert!(!choice.is_on("mine"));
        choice.set("mine", true);
        choice.set("painted-walls", false);
        assert_eq!(choice, Choice::default());
        choice.order = vec!["zeta".into(), "gone".into(), "base".into()];
        let arranged = choice.arrange(["alpha", "base", "beta", "zeta"]);
        assert_eq!(arranged, ["base", "zeta", "alpha", "beta"]);
    }

    #[test]
    fn the_examples_load_and_their_scripts_run() {
        let mut choice = Choice::default();
        for id in EXAMPLES {
            choice.set(id, true);
        }
        let playing = load_chosen(&choice, &[]).unwrap();
        assert!(playing.unreadable.is_empty(), "{:?}", playing.unreadable);
        let report = &playing.outcome.report;
        assert!(report.disabled.is_empty(), "{:?}", report.disabled);
        assert_eq!(report.loaded.len(), 1 + EXAMPLES.len());
        assert_eq!(crate::scripting::try_out(&playing.outcome), []);
        assert!(
            crate::art::build(&playing.outcome.registry)
                .unwrap()
                .missing
                .is_empty()
        );
    }

    #[test]
    fn finds_the_mods_of_a_cargo_build() {
        let dir = Path::new("/w/target/x86_64-unknown-linux-gnu/release");
        assert!(bundled_candidates(dir).contains(&PathBuf::from("/w/mods")));
    }

    #[test]
    fn a_design_that_breaks_a_rule_is_reported() {
        let mut registry = load_bundled().unwrap().0.registry;
        let strings = Strings::new(&registry, "en");
        assert!(broken_designs(&registry, &strings).is_empty());
        let id: Id = "base:server_design/web".parse().unwrap();
        let other = "base:motherboard/tern_m36s".parse().unwrap();
        registry.server_design.get_mut(&id).unwrap().spec.board = other;
        let found = broken_designs(&registry, &strings);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, id);
    }

    #[test]
    fn the_built_in_base_game_is_the_one_on_disk() {
        let built_in = load(vec![crate::bundled::base()], None).unwrap();
        let on_disk = load_bundled().unwrap().0;
        assert!(built_in.report.disabled.is_empty());
        assert_eq!(
            built_in.registry.fingerprint(),
            on_disk.registry.fingerprint()
        );
        assert_eq!(built_in.registry.counts(), on_disk.registry.counts());
        assert!(
            crate::art::build(&built_in.registry)
                .unwrap()
                .missing
                .is_empty()
        );
    }

    #[test]
    fn strips_terminal_control_characters() {
        assert_eq!(printable("a\x1b[2J\nb"), "a\u{fffd}[2J\nb");
    }
}
