//! Which ports can be joined, and with what.

use opendc_data::Registry;
use opendc_data::defs::{Medium, PortType, TrayCarries};
use opendc_data::geom::Tile;
use opendc_sim::plant::{
    DevicePort, End, Kind, Link, LinkClass, LinkSpec, RouteProblem, cage_fits, device_inlets,
    device_outlets,
};
use opendc_sim::{Command, CommandError, GameState, Money};

use crate::hud::words::fill;
use crate::strings::Strings;

/// One way to join two ends.
#[derive(Clone, Debug)]
pub struct CableOption {
    pub spec: LinkSpec,
    pub link: Link,
    /// What has to be paid for parts that are not among the spares.
    pub cost: Money,
    pub speed_mbps: Option<u32>,
}

/// The ways to join two ends, and for the cables that cannot, why not.
#[derive(Clone, Debug, Default)]
pub struct Choices {
    pub options: Vec<CableOption>,
    pub refused: Vec<(opendc_data::Id, CommandError)>,
}

/// What sort of cable two ends would take.
pub fn class_of(a: End, b: End) -> LinkClass {
    let has = |wanted: fn(End) -> bool| wanted(a) || wanted(b);
    if has(|e| matches!(e, End::Inlet { .. } | End::Outlet { .. })) {
        LinkClass::Cord
    } else if has(|e| matches!(e, End::PowerIn { .. })) {
        LinkClass::Feeder
    } else if has(|e| matches!(e, End::Input { .. } | End::Breaker { .. })) {
        LinkClass::Feed
    } else {
        LinkClass::Data
    }
}

/// Whether two ports could be joined by some cable, leaving aside how far
/// apart they are. It is quick enough to ask of every port on screen.
pub fn could_join(registry: &Registry, game: &GameState, a: End, b: End) -> bool {
    let plant = game.plant();
    if a == b || !plant.port_free(b) {
        return false;
    }
    match (a, b) {
        (End::Net { .. } | End::Uplink { .. }, End::Net { .. } | End::Uplink { .. }) => {
            if a.gear() == b.gear() {
                return false;
            }
            let port = |end| plant.port_at(registry, game.campus(), end);
            port(a)
                .zip(port(b))
                .is_some_and(|(a, b)| ports_could_join(registry, a, b))
        }
        (End::Outlet { pdu, outlet }, End::Inlet { gear, inlet })
        | (End::Inlet { gear, inlet }, End::Outlet { pdu, outlet }) => {
            if plant.rack_of(pdu) != plant.rack_of(gear) {
                return false;
            }
            let Some(Kind::Pdu(part)) = plant.item(pdu).map(|g| &g.kind) else {
                return false;
            };
            let outlet = device_outlets(registry, plant.region(), part)
                .get(usize::from(outlet))
                .copied();
            let socket = plant.item(gear).and_then(|g| {
                device_inlets(registry, &g.kind)
                    .get(usize::from(inlet))
                    .copied()
            });
            outlet
                .zip(socket)
                .is_some_and(|(o, s)| o.takes == s.inlet && o.volts >= s.min_volts)
        }
        _ => false,
    }
}

fn ports_could_join(registry: &Registry, a: DevicePort, b: DevicePort) -> bool {
    if a.port == PortType::Rj45 && b.port == PortType::Rj45 {
        return true;
    }
    if a.port == PortType::Rj45 || b.port == PortType::Rj45 {
        // The cage needs a module with a socket for the copper cable.
        let cage = if a.port == PortType::Rj45 { b } else { a };
        return registry.transceiver.values().any(|t| {
            let t = &t.spec.item;
            t.fiber == Medium::Copper && cage_fits(t.port, cage.port)
        });
    }
    let fits = |plug: PortType| cage_fits(plug, a.port) && cage_fits(plug, b.port);
    let dac = registry
        .cable
        .values()
        .any(|c| c.spec.item.port.is_some_and(fits));
    let fiber = || {
        let modules = || registry.transceiver.values().map(|t| &t.spec.item);
        modules().filter(|t| cage_fits(t.port, a.port)).any(|near| {
            modules().any(|far| {
                cage_fits(far.port, b.port)
                    && far.fiber == near.fiber
                    && far.speed_mbps == near.speed_mbps
            })
        })
    };
    dac || fiber()
}

/// Everything the simulation would allow between two ends, the fastest first
/// and then the cheapest.
pub fn choices(registry: &Registry, game: &GameState, a: End, b: End, via: &[Tile]) -> Choices {
    let mut found = Choices::default();
    let class = class_of(a, b);
    let plant = game.plant();
    for (id, entry) in &registry.cable {
        let cable = &entry.spec.item;
        if LinkClass::of(cable.medium) != class {
            continue;
        }
        // Fiber is tried with every pair of transceivers for it, and copper
        // with a module for each end that is a cage.
        let suited = |end: End| -> Vec<&opendc_data::Id> {
            let port = plant.port_at(registry, game.campus(), end);
            registry
                .transceiver
                .iter()
                .filter(|(_, t)| {
                    t.spec.item.fiber == cable.medium
                        && port.is_some_and(|p| cage_fits(t.spec.item.port, p.port))
                })
                .map(|(id, _)| id)
                .collect()
        };
        let caged = |end: End| {
            plant
                .port_at(registry, game.campus(), end)
                .is_some_and(|p| p.port != PortType::Rj45)
        };
        let ends: Vec<End> = match cable.medium {
            Medium::Multimode | Medium::Singlemode => vec![a, b],
            Medium::Copper => [a, b].into_iter().filter(|&e| caged(e)).collect(),
            _ => Vec::new(),
        };
        let modules = ends.into_iter().fold(vec![Vec::new()], |sets, end| {
            let choices = suited(end);
            sets.iter()
                .flat_map(|set: &Vec<opendc_data::Id>| {
                    choices.iter().map(|&m| {
                        let mut set = set.clone();
                        set.push(m.clone());
                        set
                    })
                })
                .collect()
        });
        let mut here: Vec<CableOption> = Vec::new();
        let mut why = None;
        for modules in modules {
            let mut spec = LinkSpec::new(a, b, id.clone());
            spec.modules = modules;
            via.clone_into(&mut spec.via);
            let command = Command::Connect {
                links: vec![spec.clone()],
            };
            let quote = game.quote(registry, &command);
            let result = match quote.error {
                Some(error) => Err(error),
                None => plant.draft(registry, game.campus(), &spec),
            };
            match result {
                Ok(link) => {
                    let speed_mbps = plant.link_speed(registry, game.campus(), &link);
                    let option = CableOption {
                        spec,
                        link,
                        cost: quote.cost,
                        speed_mbps,
                    };
                    // The cheapest of each speed is enough to choose from.
                    match here.iter_mut().find(|o| o.speed_mbps == speed_mbps) {
                        Some(same) if option.cost < same.cost => *same = option,
                        Some(_) => {}
                        None => here.push(option),
                    }
                }
                // A mismatched pair says less than any other reason.
                Err(error) => {
                    let vague = |e| {
                        matches!(
                            e,
                            CommandError::ModuleMismatch | CommandError::ModuleDoesNotFit
                        )
                    };
                    if why.is_none_or(|old| vague(old) && !vague(error)) {
                        why = Some(error);
                    }
                }
            }
        }
        if here.is_empty() {
            found
                .refused
                .push((id.clone(), why.unwrap_or(CommandError::ModuleDoesNotFit)));
        }
        found.options.append(&mut here);
    }
    found.options.sort_by(|a, b| {
        (b.speed_mbps, a.cost, a.link.length_m).cmp(&(a.speed_mbps, b.cost, b.link.length_m))
    });
    found
}

/// Where a cable between two ends would find its way blocked, in words.
pub fn route_trouble(
    registry: &Registry,
    strings: &Strings,
    game: &GameState,
    a: End,
    b: End,
    via: &[Tile],
) -> Option<(String, Tile)> {
    let plant = game.plant();
    let carries = match class_of(a, b) {
        LinkClass::Data => TrayCarries::Data,
        LinkClass::Feed => TrayCarries::Power,
        LinkClass::Feeder => {
            // Only a run from one indoor place to another uses trays.
            let indoors = [a, b].into_iter().all(|e| match e {
                End::Utility { .. } => true,
                _ => e
                    .gear()
                    .and_then(|g| plant.tile_of(g))
                    .is_some_and(|t| game.campus().floor(t).is_some()),
            });
            if !indoors || game.level_of(opendc_sim::Skill::Power) != opendc_sim::Complexity::Expert
            {
                return None;
            }
            TrayCarries::Power
        }
        LinkClass::Cord => return None,
        LinkClass::Lines | LinkClass::Pipe => {
            if game.level_of(opendc_sim::Skill::Cooling) == opendc_sim::Complexity::Technician {
                return None;
            }
            TrayCarries::Pipe
        }
    };
    let tile = |end: End| match end {
        End::Uplink { hookup, .. } | End::Utility { hookup } => game.campus().indoor_end(hookup),
        _ => end.gear().and_then(|g| plant.tile_of(g)),
    };
    let (from, to) = (tile(a)?, tile(b)?);
    // Nothing runs through trays within one rack.
    if from == to && via.is_empty() {
        return None;
    }
    let problem = plant
        .route(registry, game.campus(), carries, from, to, via)
        .err()?;
    let key = match (carries, problem) {
        (TrayCarries::Data, RouteProblem::NoTray(_)) => "ui.route.no_data_tray",
        (TrayCarries::Power, RouteProblem::NoTray(_)) => "ui.route.no_power_tray",
        // No cable is routed through a duct.
        (
            TrayCarries::Pipe | TrayCarries::ColdDuct | TrayCarries::HotDuct,
            RouteProblem::NoTray(_),
        ) => "ui.route.no_pipe_tray",
        (_, RouteProblem::Gap(_)) => "ui.route.gap",
        (_, RouteProblem::Full(_)) => "ui.route.full",
    };
    let (x, y) = problem.tile();
    Some((
        fill(strings, key, &[&x.to_string(), &y.to_string()]),
        problem.tile(),
    ))
}
