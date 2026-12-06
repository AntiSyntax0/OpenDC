//! What stands in the building: racks and the equipment in them, shelving, the
//! electrical panel, and the cables lying in trays.
//!
//! Everything here is in map terms. The scene turns it to face the viewer.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::{CoolingRole, SlotKind, TrayCarries, TrayMount, UnitRole};
use opendc_data::geom::{Edge, Tile};
use opendc_data::{Id, Registry};
use opendc_render::Rgba;
use opendc_sim::GameState;
use opendc_sim::plant::{DeviceState, Facing, Kind, LinkClass, Place, Plant};
use opendc_sim::server::Design;

use crate::gear::{cable_color, medium_of};
use crate::site_life::Heading;

/// Layers that the cables of one color pile up to in a tray, one to every few
/// cables.
const CABLES_PER_LAYER: usize = 4;
/// The most layers a tray is drawn with.
pub const MAX_LAYERS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Good,
    Bad,
    /// Starting up.
    Waiting,
}

/// A piece of equipment in a rack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The lowest unit it takes, counted from 1.
    pub unit: u8,
    /// The names of its sprites seen from the front and from the back, without
    /// the side they are drawn on.
    pub front: String,
    pub rear: String,
    pub light: Option<Light>,
    pub installed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rack {
    pub tile: Tile,
    pub facing: Facing,
    pub part: Id,
    pub installed: bool,
    /// The color the player tagged it with.
    pub color: Option<u8>,
    /// Lowest first.
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelving {
    pub kind: Id,
    pub done: bool,
    /// Whether it runs along the map's x axis.
    pub along_x: bool,
}

/// The cables lying in one tray.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bundle {
    /// From the bottom of the pile up.
    pub layers: Vec<Rgba>,
    /// The ways the cables lead on from here.
    pub joined: BTreeSet<Heading>,
}

/// A fan or an air conditioner, or a part of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cooler {
    pub role: CoolingRole,
    /// For one that stands, the way it faces.
    pub facing: Facing,
    pub installed: bool,
}

/// A transformer, switch, UPS, battery cabinet, generator or tank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub role: UnitRole,
    pub facing: Facing,
    pub installed: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fixtures {
    pub racks: BTreeMap<Tile, Rack>,
    pub shelves: BTreeMap<Tile, Shelving>,
    /// What stands on a floor or in the yard as part of the power chain.
    pub units: BTreeMap<Tile, Unit>,
    /// Panels, by the wall they hang on, and whether they are wired in.
    pub panels: BTreeMap<Edge, bool>,
    /// Fans and units on a floor, in the yard or on a roof.
    pub coolers: BTreeMap<(Tile, bool), Cooler>,
    /// Fans and units hung on walls, by the wall.
    pub hung: BTreeMap<Edge, Cooler>,
    /// By tile, whether the tray is overhead, and what it carries.
    pub bundles: BTreeMap<(Tile, bool, TrayCarries), Bundle>,
}

/// The sprite name for a front, going by the drives or cards that show.
fn server_front(registry: &Registry, design: &Design) -> &'static str {
    let accelerated = design
        .parts()
        .iter()
        .any(|f| f.slot.kind == SlotKind::Card && registry.accelerator.contains_key(&f.part));
    let Some(chassis) = registry.chassis.get(&design.chassis) else {
        return "front_sff";
    };
    let chassis = &chassis.spec.item;
    if accelerated {
        "front_gpu"
    } else if chassis.u2_bays > 0 && chassis.u2_bays >= chassis.sff_bays {
        "front_nvme"
    } else if chassis.lff_bays > 0 {
        "front_lff"
    } else {
        "front_sff"
    }
}

/// Servers are drawn one, two or four units tall.
pub fn drawn_height(units: u8) -> u8 {
    match units {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 4,
    }
}

/// Tower cases are drawn as tall as they are, on their shelf.
pub fn tower_drawn(units: u8) -> u8 {
    units.clamp(TOWER_HEIGHTS.0, TOWER_HEIGHTS.1)
}

/// The least and most units that tower cases are drawn at.
pub const TOWER_HEIGHTS: (u8, u8) = (2, 8);

pub fn observe(registry: &Registry, game: &GameState) -> Fixtures {
    let (plant, campus) = (game.plant(), game.campus());
    let mut found = Fixtures::default();
    let power = game.power_flow(registry);
    for (id, gear) in plant.gear() {
        match (&gear.kind, gear.place) {
            (Kind::Rack(part), Place::Floor { tile, facing }) => {
                let mut devices: Vec<Device> = plant
                    .mounted(id)
                    .filter_map(|(inside, g)| {
                        let Place::Rack { unit, .. } = g.place else {
                            return None;
                        };
                        let height = drawn_height(plant.height_of(registry, g));
                        let tower = Plant::tower_units(registry, &g.kind);
                        let (front, rear) = match &g.kind {
                            // Lying on its shelf, as tall as it is.
                            Kind::Server { .. } if tower.is_some() => {
                                let units = tower_drawn(tower.unwrap_or(4));
                                (
                                    format!("front_tower_{units}u"),
                                    format!("rear_tower_{units}u"),
                                )
                            }
                            Kind::Server { design, .. } => (
                                format!("{}_{height}u", server_front(registry, design)),
                                format!("rear_server_{height}u"),
                            ),
                            Kind::Client(_) => (
                                format!("front_blank_{height}u"),
                                format!("rear_server_{height}u"),
                            ),
                            // A model may have a front of its own.
                            Kind::Switch(model) => (
                                crate::art::net_front(model, height),
                                "rear_switch_1u".to_owned(),
                            ),
                            // A power strip shows only from behind.
                            _ => ("front_blank_1u".to_owned(), "rear_switch_1u".to_owned()),
                        };
                        let light = power.devices.get(&inside).and_then(|d| match d.state {
                            DeviceState::Running => Some(Light::Good),
                            DeviceState::SupplyOverload | DeviceState::Overheated => {
                                Some(Light::Bad)
                            }
                            DeviceState::Booting => Some(Light::Waiting),
                            DeviceState::NoPower | DeviceState::Shed | DeviceState::SwitchedOff => {
                                None
                            }
                        });
                        Some(Device {
                            unit,
                            front,
                            rear,
                            light,
                            installed: g.installed,
                        })
                    })
                    .collect();
                devices.sort_by_key(|d| d.unit);
                found.racks.insert(
                    tile,
                    Rack {
                        tile,
                        facing,
                        part: part.clone(),
                        installed: gear.installed,
                        color: game.style().tag(id).and_then(|t| t.color),
                        devices,
                    },
                );
            }
            (Kind::Unit(_), Place::Floor { tile, facing } | Place::Yard { tile, facing }) => {
                if let Some(unit) = Plant::unit_of(registry, gear) {
                    let unit = Unit {
                        role: unit.role,
                        facing,
                        installed: gear.installed,
                    };
                    found.units.insert(tile, unit);
                }
            }
            (Kind::Panel(_), Place::Wall { tile, side }) => {
                found.panels.insert(side.edge_of(tile), gear.installed);
            }
            (Kind::Cooler(_), place) => {
                let Some(unit) = Plant::cooler_of(registry, gear) else {
                    continue;
                };
                let cooler = |facing| Cooler {
                    role: unit.role,
                    facing,
                    installed: gear.installed,
                };
                match place {
                    Place::Wall { tile, side } => {
                        found.hung.insert(side.edge_of(tile), cooler(side));
                    }
                    Place::Floor { tile, facing } | Place::Yard { tile, facing } => {
                        found.coolers.insert((tile, false), cooler(facing));
                    }
                    Place::Roof { tile, facing } => {
                        found.coolers.insert((tile, true), cooler(facing));
                    }
                    Place::Store | Place::Rack { .. } | Place::Side { .. } => {}
                }
            }
            _ => {}
        }
    }

    for (tile, shelf) in campus.shelves() {
        found.shelves.insert(
            tile,
            Shelving {
                kind: shelf.kind.clone(),
                done: shelf.todo == 0,
                along_x: !shelf.along_y,
            },
        );
    }

    // Count the cables of each color in each tray before piling them up.
    type Counted = (BTreeMap<Rgba, usize>, BTreeSet<Heading>);
    let mut trays: BTreeMap<(Tile, bool, TrayCarries), Counted> = BTreeMap::new();
    for (number, link) in plant.links().filter(|(_, l)| l.installed) {
        let Some(mount) = link.mount else {
            continue;
        };
        let medium = medium_of(registry, &link.cable);
        let carries = match LinkClass::of(medium) {
            LinkClass::Data => TrayCarries::Data,
            LinkClass::Lines | LinkClass::Pipe => TrayCarries::Pipe,
            LinkClass::Cord | LinkClass::Feed | LinkClass::Feeder => TrayCarries::Power,
        };
        for (i, &tile) in link.route.iter().enumerate() {
            let slot = (tile, mount == TrayMount::Overhead, carries);
            let (colors, joined) = trays.entry(slot).or_default();
            let color = match game.style().link_color(number, &link.cable) {
                Some(c) => crate::palette::color(c),
                None => cable_color(medium),
            };
            *colors.entry(color).or_default() += 1;
            let before = i.checked_sub(1).and_then(|j| link.route.get(j));
            for &(x, y) in before.into_iter().chain(link.route.get(i + 1)) {
                joined.insert((x - tile.0, y - tile.1));
            }
        }
    }
    for (slot, (colors, joined)) in trays {
        let layers = colors
            .into_iter()
            .flat_map(|(color, cables)| {
                std::iter::repeat_n(color, cables.div_ceil(CABLES_PER_LAYER))
            })
            .take(MAX_LAYERS)
            .collect();
        found.bundles.insert(slot, Bundle { layers, joined });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_of_odd_heights_are_drawn_with_the_height_below() {
        assert_eq!([1, 2, 3, 4, 5, 10].map(drawn_height), [1, 2, 2, 4, 4, 4]);
    }
}
