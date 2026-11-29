//! Building from a file of commands, for screenshots and tests.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use opendc_data::{Id, Registry};
use opendc_sim::Command;
use opendc_sim::business::terms_from_template;
use opendc_sim::server::Design;
use serde::Deserialize;

use crate::clock::Clock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    command: Vec<Step>,
}

/// One entry of a script: a command, or one of a few conveniences.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Step {
    /// Lets this many game minutes pass.
    Wait {
        wait: u32,
    },
    /// Orders some of a ready-made server design.
    Order {
        order: Id,
        count: u8,
        name: String,
    },
    /// Offers a ready-made plan, sold from the pool with this number.
    Offer {
        offer: Id,
        #[serde(default)]
        pool: Option<u32>,
    },
    Command(Box<Command>),
}

pub fn parse(text: &str) -> Result<Vec<Step>> {
    Ok(toml::from_str::<Script>(text)?.command)
}

/// Carries out every step, stopping at the first command that is refused.
pub fn apply(registry: &Registry, clock: &mut Clock, steps: &[Step]) -> Result<()> {
    for (i, step) in steps.iter().enumerate() {
        let command = match step {
            Step::Wait { wait } => {
                clock.skip(registry, *wait);
                continue;
            }
            Step::Order { order, count, name } => {
                let preset = registry
                    .server_design
                    .get(order)
                    .with_context(|| format!("there is no ready-made design {order}"))?;
                let design = Design::from_preset(registry, &preset.spec)
                    .map_err(|e| anyhow::anyhow!("{order} cannot be built: {e:?}"))?;
                Command::OrderServers {
                    name: name.clone(),
                    design,
                    count: *count,
                }
            }
            Step::Offer { offer, pool } => {
                let mut terms = terms_from_template(registry, offer)
                    .with_context(|| format!("there is no ready-made plan {offer}"))?;
                terms.pool = *pool;
                Command::SavePlan {
                    number: None,
                    terms: Box::new(terms),
                    keep_old_prices: false,
                }
            }
            Step::Command(command) => (**command).clone(),
        };
        if let Err(error) = clock.apply(registry, &command) {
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
        let region = crate::usual_region();
        let mut clock =
            Clock::new(&registry, &start, &region, Default::default(), 12 * 60).unwrap();
        let commands = parse(include_str!("../../../docs/examples/campus.toml")).unwrap();
        apply(&registry, &mut clock, &commands).unwrap();
        let campus = clock.game().campus();
        assert!(campus.trays().count() > 10);
        assert!(campus.hookups().count() > 2);
    }

    /// The rack example ends with everything powered and online.
    #[test]
    fn the_example_racks_run() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let start = "base:start/starter_room".parse().unwrap();
        let region = crate::usual_region();
        let mut clock =
            Clock::new(&registry, &start, &region, Default::default(), 12 * 60).unwrap();
        let steps = parse(include_str!("../../../docs/examples/racks.toml")).unwrap();
        apply(&registry, &mut clock, &steps).unwrap();
        let game = clock.game();
        assert!(game.plant().jobs().next().is_none());
        assert!(game.plant().links().all(|(_, l)| l.installed));
        let power = game.power_flow(&registry);
        assert_eq!(power.devices.len(), 6);
        assert!(power.devices.keys().all(|&d| power.running(d)));
        assert_eq!(game.network(&registry).online.len(), 6);
    }

    /// The planning example leaves the site alone and can be carried out.
    #[test]
    fn the_example_plan_can_be_carried_out() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let start = "base:start/starter_room".parse().unwrap();
        let region = crate::usual_region();
        let mut clock =
            Clock::new(&registry, &start, &region, Default::default(), 12 * 60).unwrap();
        let racks = parse(include_str!("../../../docs/examples/racks.toml")).unwrap();
        apply(&registry, &mut clock, &racks).unwrap();
        let before = clock.game().plant().gear().count();
        let plan = parse(include_str!("../../../docs/examples/plan.toml")).unwrap();
        apply(&registry, &mut clock, &plan).unwrap();
        assert_eq!(clock.game().plant().gear().count(), before);
        let review = clock.game().review_plan(&registry, 1, &[], false).unwrap();
        assert_eq!(review.error, None);
        assert!(review.blocked.is_empty() && review.locked.is_empty());
        let carry = Command::CarryOut {
            plan: 1,
            items: Vec::new(),
            together: false,
        };
        clock.apply(&registry, &carry).unwrap();
        clock.skip(&registry, 30 * 24 * 60);
        assert!(clock.game().plan(1).is_none_or(|p| p.is_empty()));
        assert_eq!(clock.game().plant().gear().count(), before + 3);
    }
}
