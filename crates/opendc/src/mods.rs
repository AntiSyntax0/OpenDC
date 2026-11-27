//! Finding the mods that ship with the game, and the mod check report.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use opendc_data::{BASE_MOD, Limits, LoadOutcome, discover, load};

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

/// Loads the mods that ship with the game, for playing. Also returns the
/// reasons why any mod files could not be read.
pub fn load_bundled() -> Result<(LoadOutcome, Vec<String>)> {
    let (sources, errors) = discover(&bundled_dir()?, Limits::default());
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
    let failed = unreadable.len() + outcome.report.disabled.len();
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
    fn strips_terminal_control_characters() {
        assert_eq!(printable("a\x1b[2J\nb"), "a\u{fffd}[2J\nb");
    }
}
