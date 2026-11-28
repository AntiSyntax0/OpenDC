//! Finding the mods that ship with the game, and the mod check report.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use opendc_data::{
    BASE_MOD, Id, Limits, LoadOutcome, ModSource, Registry, SourceError, discover, load,
};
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

/// Loads the mods that ship with the game, for playing. Also returns the
/// reasons why any mod files could not be read.
pub fn load_bundled() -> Result<(LoadOutcome, Vec<String>)> {
    let (sources, errors) = bundled_sources()?;
    let unreadable: Vec<String> = errors.iter().map(ToString::to_string).collect();
    for error in &unreadable {
        log::warn!("{}", printable(&format!("cannot read {error}")));
    }
    let outcome = load(sources, None)?;
    for disabled in &outcome.report.disabled {
        let message = format!("mod {} not loaded: {}", disabled.id, disabled.reason);
        log::warn!("{}", printable(&message));
    }
    Ok((outcome, unreadable))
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
    let failed = unreadable.len() + outcome.report.disabled.len();
    if failed == 0 && !designs.is_empty() {
        bail!("{} server design(s) cannot be built", designs.len());
    }
    if failed > 0 {
        bail!("{failed} mod(s) could not be loaded");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
