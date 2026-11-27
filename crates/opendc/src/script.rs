//! Building from a file of commands, for screenshots and tests.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use opendc_data::Registry;
use opendc_sim::Command;
use serde::Deserialize;

use crate::clock::Clock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    command: Vec<Command>,
}

pub fn parse(text: &str) -> Result<Vec<Command>> {
    Ok(toml::from_str::<Script>(text)?.command)
}

/// Carries out every command, stopping at the first that is refused.
fn apply(registry: &Registry, clock: &mut Clock, commands: &[Command]) -> Result<()> {
    for (i, command) in commands.iter().enumerate() {
        if let Err(error) = clock.apply(registry, command) {
            bail!("command {} was refused ({error}): {command:?}", i + 1);
        }
    }
    Ok(())
}

pub fn run(registry: &Registry, clock: &mut Clock, path: &Path) -> Result<()> {
    let name = path.display();
    let text = fs::read_to_string(path).with_context(|| format!("cannot read {name}"))?;
    let commands = parse(&text).with_context(|| format!("cannot understand {name}"))?;
    apply(registry, clock, &commands).with_context(|| format!("in {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods;

    /// The example that CI draws has to keep working.
    #[test]
    fn the_example_campus_can_be_built() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let start = "base:start/starter_room".parse().unwrap();
        let mut clock = Clock::new(&registry, &start, 12 * 60).unwrap();
        let commands = parse(include_str!("../../../docs/examples/campus.toml")).unwrap();
        apply(&registry, &mut clock, &commands).unwrap();
        let campus = clock.game().campus();
        assert!(campus.trays().count() > 10);
        assert!(campus.hookups().count() > 2);
    }
}
