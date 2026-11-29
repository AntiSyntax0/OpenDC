//! Rack blueprints: one rack or several, with what is in them, how it is
//! cabled and how it is set up. A blueprint is read off the site, or off a
//! plan of it, and put down again as changes to a plan, which is then carried
//! out like any other.
//!
//! A blueprint names parts and nothing else of the game it came from, so it can
//! be kept in a file and used in any game.

mod bench;
mod edit;
mod file;
mod parts;
mod place;

use std::collections::BTreeMap;

use opendc_data::Id;
use opendc_data::geom::Tile;
use serde::{Deserialize, Serialize};

pub use bench::{BENCH_SIZE, Workbench};
pub use edit::{BlueprintNeeds, Needed};
pub use file::{
    BLUEPRINT_FORMAT, BlueprintFile, BlueprintFileError, MAX_BLUEPRINT_BYTES, MAX_TAGS,
};
pub use parts::{PartTrouble, Troubled};
pub use place::{BlueprintLook, BlueprintPreview, LeftOut, OutsideCable};

use crate::GameState;
use crate::plant::{End, Facing, Kind, Place};
use crate::server::Design;

/// Racks that one blueprint can hold.
pub const MAX_BLUEPRINT_RACKS: usize = 32;
/// Pieces of equipment in the racks of one blueprint.
pub const MAX_BLUEPRINT_UNITS: usize = 256;
pub const MAX_BLUEPRINT_CABLES: usize = 1024;
/// How far from the first rack another can be, in tiles.
pub const MAX_BLUEPRINT_SPAN: i32 = 64;

/// Where in a rack something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// Mounted with its lowest unit here, counted from 1.
    Unit(u8),
    /// Beside the rails.
    Side(u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintGear {
    Server { name: String, design: Box<Design> },
    Switch(Id),
    Pdu(Id),
}

/// The pool a server is in, which is known by name from one game to another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintPool {
    pub name: String,
    /// The operating system its servers run.
    pub system: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintUnit {
    pub spot: Spot,
    pub gear: BlueprintGear,
    #[serde(default)]
    pub pool: Option<BlueprintPool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintRack {
    /// Where it stands, in tiles from the first.
    pub x: i32,
    pub y: i32,
    pub facing: Facing,
    pub part: Id,
    /// Whether its free space is offered for colocation.
    #[serde(default)]
    pub rented: bool,
    #[serde(default)]
    pub units: Vec<BlueprintUnit>,
}

/// A socket or port of a piece of equipment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Socket {
    Net(u16),
    Inlet(u8),
    Outlet(u16),
    /// Where a power strip's circuit comes in.
    Input,
}

/// One end of a blueprint's cable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintEnd {
    /// On equipment in one of the racks.
    Here {
        rack: u16,
        spot: Spot,
        socket: Socket,
    },
    /// A port of a switch that is not in the blueprint.
    Switch { part: Id, port: u16 },
    /// An internet line.
    Uplink,
    /// A breaker in a panel.
    Panel { part: Id },
}

impl BlueprintEnd {
    pub fn is_outside(&self) -> bool {
        !matches!(self, Self::Here { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintCable {
    pub a: BlueprintEnd,
    pub b: BlueprintEnd,
    pub cable: Id,
    #[serde(default)]
    pub modules: Vec<Id>,
    #[serde(default)]
    pub breaker: Option<Id>,
}

impl BlueprintCable {
    /// Whether it leaves the racks of the blueprint.
    pub fn leaves(&self) -> bool {
        self.a.is_outside() || self.b.is_outside()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blueprint {
    /// The first is where the others are measured from.
    #[serde(default, rename = "rack")]
    pub racks: Vec<BlueprintRack>,
    #[serde(default, rename = "cable")]
    pub cables: Vec<BlueprintCable>,
}

/// Where a blueprint is put down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlueprintTarget {
    /// As new racks, the first of them here and facing this way.
    Floor { tile: Tile, facing: Facing },
    /// Into a rack that stands empty. For a blueprint of one rack.
    Fill { rack: u32 },
}

/// What to do about a pool that a blueprint names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PoolChoice {
    Join(u32),
    /// Make a pool of that name and system.
    New,
    /// Leave its servers out of any pool.
    Leave,
}

/// A blueprint, and all that has been decided about putting it down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintPlacement {
    /// What a plan made for it is called.
    pub name: String,
    pub blueprint: Blueprint,
    pub target: BlueprintTarget,
    /// By pool name. A pool that is not mentioned is left unset.
    pub pools: BTreeMap<String, PoolChoice>,
    /// What cables that leave the racks are to lead to, by their number among
    /// those. One that is not mentioned is given what suits it best, and one
    /// with nothing is left out.
    pub outside: BTreeMap<u16, Option<End>>,
}

/// A quarter turn from one way of facing to another.
fn quarters(from: Facing, to: Facing) -> usize {
    let at = |f: Facing| Facing::ALL.iter().position(|&a| a == f).unwrap_or(0);
    (at(to) + 4 - at(from)) % 4
}

/// A way of facing, turned by quarters.
pub(crate) fn turned(facing: Facing, quarters: usize) -> Facing {
    (0..quarters).fold(facing, |f, _| f.next())
}

impl Blueprint {
    /// Where each rack stands and which way it faces, if the first is put at
    /// a tile facing a way.
    pub fn footprint(&self, tile: Tile, facing: Facing) -> Vec<(Tile, Facing)> {
        let Some(first) = self.racks.first() else {
            return Vec::new();
        };
        let turn = quarters(first.facing, facing);
        self.racks
            .iter()
            .map(|rack| {
                let (mut x, mut y) = (rack.x.saturating_sub(first.x), rack.y - first.y);
                for _ in 0..turn {
                    (x, y) = (-y, x);
                }
                (
                    (tile.0.saturating_add(x), tile.1.saturating_add(y)),
                    turned(rack.facing, turn),
                )
            })
            .collect()
    }

    /// The cables that leave the racks, in order.
    pub fn outside(&self) -> impl Iterator<Item = &BlueprintCable> {
        self.cables.iter().filter(|c| c.leaves())
    }

    /// The pools its servers are in, by name.
    pub fn pools(&self) -> BTreeMap<&str, &Id> {
        self.units()
            .filter_map(|(_, u)| u.pool.as_ref())
            .map(|p| (p.name.as_str(), &p.system))
            .collect()
    }

    /// Everything in its racks, with the number of the rack from zero.
    pub fn units(&self) -> impl Iterator<Item = (usize, &BlueprintUnit)> {
        self.racks
            .iter()
            .enumerate()
            .flat_map(|(i, r)| r.units.iter().map(move |u| (i, u)))
    }

    /// Whether it is within bounds and holds together. One from a file may not
    /// be.
    pub fn is_sound(&self) -> bool {
        let within = |n: i32| n.unsigned_abs() <= MAX_BLUEPRINT_SPAN.unsigned_abs() * 2;
        if self.racks.is_empty()
            || self.racks.len() > MAX_BLUEPRINT_RACKS
            || self.units().count() > MAX_BLUEPRINT_UNITS
            || self.cables.len() > MAX_BLUEPRINT_CABLES
            || !self.racks.iter().all(|r| within(r.x) && within(r.y))
        {
            return false;
        }
        let mut tiles: Vec<(i32, i32)> = self.racks.iter().map(|r| (r.x, r.y)).collect();
        tiles.sort_unstable();
        tiles.dedup();
        let apart = tiles.len() == self.racks.len();
        let tidy = self.units().all(|(_, u)| match &u.gear {
            BlueprintGear::Server { design, .. } => design.is_tidy() && design.parts().len() <= 512,
            _ => true,
        });
        let spots = self.racks.iter().all(|r| {
            let mut spots: Vec<Spot> = r.units.iter().map(|u| u.spot).collect();
            spots.sort_unstable();
            spots.dedup();
            spots.len() == r.units.len()
        });
        let there = |end: &BlueprintEnd| match end {
            BlueprintEnd::Here { rack, spot, .. } => self
                .racks
                .get(usize::from(*rack))
                .is_some_and(|r| r.units.iter().any(|u| u.spot == *spot)),
            _ => true,
        };
        apart
            && tidy
            && spots
            && self
                .cables
                .iter()
                .all(|c| there(&c.a) && there(&c.b) && !(c.a.is_outside() && c.b.is_outside()))
    }
}

/// A blueprint read off a site, with the numbers of its racks in order, and
/// where each piece of equipment went.
pub(crate) type Captured = (Blueprint, Vec<u32>, BTreeMap<u32, (u16, Spot)>);

impl GameState {
    /// Reads racks off the site into a blueprint, in the order given by where
    /// they stand. Clients' equipment and anything in the racks but servers,
    /// switches and power strips is left out. None if one of them is not a
    /// standing rack.
    pub fn capture_blueprint(&self, racks: &[u32]) -> Option<Blueprint> {
        self.capture_with_spots(racks).map(|c| c.0)
    }

    /// As [`GameState::capture_blueprint`], also saying where in the
    /// blueprint each rack and each piece of equipment is.
    pub(crate) fn capture_with_spots(&self, racks: &[u32]) -> Option<Captured> {
        let plant = self.plant();
        let mut standing = Vec::new();
        for &id in racks {
            let gear = plant.item(id)?;
            let (Kind::Rack(part), Place::Floor { tile, facing }) = (&gear.kind, gear.place) else {
                return None;
            };
            standing.push((tile, facing, id, part.clone()));
        }
        standing.sort_unstable_by_key(|&(tile, _, id, _)| (tile.1, tile.0, id));
        standing.dedup_by_key(|r| r.2);
        let origin = standing.first()?.0;
        let mut blueprint = Blueprint::default();
        // Where each piece of equipment is in the blueprint.
        let mut spots: BTreeMap<u32, (u16, Spot)> = BTreeMap::new();
        for (number, (tile, facing, rack, part)) in standing.iter().enumerate() {
            let number = u16::try_from(number).ok()?;
            let mut units = Vec::new();
            for (id, gear) in plant.mounted(*rack) {
                let spot = match gear.place {
                    Place::Rack { unit, .. } => Spot::Unit(unit),
                    Place::Side { slot, .. } => Spot::Side(slot),
                    _ => continue,
                };
                let held = match &gear.kind {
                    Kind::Server { design, .. } => BlueprintGear::Server {
                        name: gear.name.clone(),
                        design: Box::new(design.clone()),
                    },
                    Kind::Switch(part) => BlueprintGear::Switch(part.clone()),
                    Kind::Pdu(part) => BlueprintGear::Pdu(part.clone()),
                    _ => continue,
                };
                let pool = self.business().member(id).and_then(|m| {
                    let pool = self.business().pool(m.pool)?;
                    Some(BlueprintPool {
                        name: pool.name.clone(),
                        system: pool.system.clone(),
                    })
                });
                spots.insert(id, (number, spot));
                units.push(BlueprintUnit {
                    spot,
                    gear: held,
                    pool,
                });
            }
            units.sort_unstable_by_key(|u| u.spot);
            blueprint.racks.push(BlueprintRack {
                x: tile.0 - origin.0,
                y: tile.1 - origin.1,
                facing: *facing,
                part: part.clone(),
                rented: self.business().rents_out(*rack),
                units,
            });
        }
        for (_, link) in plant.links() {
            let ends = [link.a, link.b].map(|end| self.blueprint_end(&spots, end));
            let [Some(a), Some(b)] = ends else {
                continue;
            };
            if a.is_outside() && b.is_outside() {
                continue;
            }
            blueprint.cables.push(BlueprintCable {
                a,
                b,
                cable: link.cable.clone(),
                modules: link.modules.clone(),
                breaker: link.breaker.clone(),
            });
        }
        let racks = standing.iter().map(|r| r.2).collect();
        Some((blueprint, racks, spots))
    }

    /// An end of a cable as a blueprint would have it.
    fn blueprint_end(&self, spots: &BTreeMap<u32, (u16, Spot)>, end: End) -> Option<BlueprintEnd> {
        let here = |gear: u32, socket: Socket| {
            let &(rack, spot) = spots.get(&gear)?;
            Some(BlueprintEnd::Here { rack, spot, socket })
        };
        let part = |gear: u32| self.plant().item(gear)?.kind.part().cloned();
        match end {
            End::Net { gear, port } => here(gear, Socket::Net(port)).or_else(|| {
                // Only a switch is something another site could stand in for.
                let item = self.plant().item(gear)?;
                match &item.kind {
                    Kind::Switch(part) => Some(BlueprintEnd::Switch {
                        part: part.clone(),
                        port,
                    }),
                    _ => None,
                }
            }),
            End::Inlet { gear, inlet } => here(gear, Socket::Inlet(inlet)),
            End::Outlet { pdu, outlet } => here(pdu, Socket::Outlet(outlet)),
            End::Input { pdu } => here(pdu, Socket::Input),
            End::Breaker { panel, .. } => Some(BlueprintEnd::Panel { part: part(panel)? }),
            End::Uplink { .. } => Some(BlueprintEnd::Uplink),
            End::Utility { .. } | End::PowerOut { .. } | End::PowerIn { .. } => None,
        }
    }
}
