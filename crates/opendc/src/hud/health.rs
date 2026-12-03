//! What is told of a server's management controller and of the parts in it
//! that hang or die.

use opendc_sim::plant::{Component, End, Gear, Kind, management_port, psus_of};

use super::column::Column;
use super::servers::words::{fill, name_of};
use super::{Action, Pass, World, theme};
use crate::strings::Strings;

/// Whether a machine's temperature can be read. A server's takes a
/// management controller that can be reached.
pub(super) fn readable(gear: &Gear) -> bool {
    !matches!(gear.kind, Kind::Server { .. }) || gear.health.managed
}

/// What is known to be wrong with the parts of a server, a line each.
pub(super) fn troubles(strings: &Strings, world: &World<'_>, id: u32, gear: &Gear) -> Vec<String> {
    let plant = world.game.plant();
    let health = gear.health;
    let mut lines = Vec::new();
    for part in health.wanting() {
        let days = health
            .failing
            .filter(|f| f.part == part)
            .map(|f| f.days_left.to_string());
        let mut line = match (part, days) {
            (Component::Psu(n), Some(days)) => {
                let number = (u32::from(n) + 1).to_string();
                fill(strings, "ui.health.supply_failing", &[&number, &days])
            }
            (Component::Psu(n), None) => {
                let number = (u32::from(n) + 1).to_string();
                strings.with("ui.health.supply_dead", &number)
            }
            (Component::Fan, Some(days)) => strings.with("ui.health.fan_failing", &days),
            (Component::Fan, None) => strings.get("ui.health.fan_dead"),
            (Component::Dust, _) => strings.get("ui.health.dusty"),
            (Component::Memory, _) => strings.get("ui.health.memory_errors"),
            (Component::Cpu, _) => strings.get("ui.health.cpu_errors"),
            (Component::Sag, _) => strings.get("ui.health.supply_sags"),
        };
        if let Component::Psu(n) = part
            && !plant.has_repair_work(id, part)
            && let Some(psu) = psus_of(world.registry, &gear.kind).get(usize::from(n))
        {
            let name = name_of(world.registry, psu);
            line = format!("{line} {}", strings.with("ui.health.waits_spare", name));
        }
        lines.push(line);
    }
    lines
}

/// The lines about a server in its panel.
pub(super) fn about(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    (id, gear): (u32, &Gear),
    actions: &mut Vec<Action>,
) {
    let plant = world.game.plant();
    let (key, color) = match management_port(world.registry, &gear.kind) {
        None => ("ui.health.none", theme::TEXT_SOFT),
        Some(_) if gear.health.managed => ("ui.health.connected", theme::TEXT_SOFT),
        Some(_) if !gear.installed => ("ui.health.none_yet", theme::TEXT_SOFT),
        Some(port) => {
            let own = plant.management_only(world.registry, End::Net { gear: id, port });
            let key = if own {
                "ui.health.unreached_own"
            } else {
                "ui.health.unreached_shared"
            };
            (key, theme::HEADING)
        }
    };
    column.text(pass, &strings.get(key), color);
    if gear.health.hung {
        column.text(pass, &strings.get("ui.health.hung"), theme::WARNING);
    }
    for line in troubles(strings, world, id, gear) {
        column.text(pass, &line, theme::WARNING);
    }
    // One button for the first supply there is nothing to put in place of.
    let wanted = gear.health.wanting().find_map(|part| match part {
        Component::Psu(n) if !plant.has_repair_work(id, part) => {
            psus_of(world.registry, &gear.kind)
                .get(usize::from(n))
                .cloned()
        }
        _ => None,
    });
    if let Some(psu) = wanted {
        super::drives::order_button(pass, strings, world, column, &psu, actions);
    }
}
