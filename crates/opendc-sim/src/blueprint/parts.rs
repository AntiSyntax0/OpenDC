//! Parts of a blueprint that cannot be had here, and what could be had
//! instead.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::SlotKind;
use opendc_data::{Id, Registry};

use super::{Blueprint, BlueprintEnd, BlueprintGear, Socket, Spot};
use crate::GameState;
use crate::plant::{Kind, Plant, device_ports};
use crate::server::{Design, SaleLock, lock_on, part_listing, report, unavailable};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartTrouble {
    /// No installed mod has it.
    Missing,
    /// Suppliers want this reputation first.
    Locked(u32),
    /// Suppliers want a project of the lab done first.
    NeedsResearch,
    /// Made for another part of the world's mains.
    WrongRegion,
    /// Not sold on the game's date.
    NotSold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Troubled {
    pub part: Id,
    pub trouble: PartTrouble,
    /// What could stand in for it, if anything can.
    pub suggestion: Option<Id>,
}

/// What a part is used as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Rack,
    Switch,
    Pdu,
    /// A panel or a piece of backup power.
    Fixture,
    // Breakers are chosen to suit the strips, so come after them.
    Breaker,
    Chassis,
    /// The case of a modular switch or router.
    NetChassis,
    NetModule,
    Board,
    Fitted(SlotKind),
    Cable,
    Module,
}

impl Design {
    /// Every part it names.
    pub(crate) fn named_parts(&self) -> impl Iterator<Item = &Id> {
        [&self.chassis, &self.board]
            .into_iter()
            .chain(self.parts().iter().map(|f| &f.part))
    }

    fn replace(&mut self, from: &Id, to: &Id) {
        if self.chassis == *from {
            self.chassis = to.clone();
        }
        if self.board == *from {
            self.board = to.clone();
        }
        let fitted: Vec<_> = self
            .parts()
            .iter()
            .filter(|f| f.part == *from)
            .map(|f| f.slot)
            .collect();
        for slot in fitted {
            self.set(slot, to.clone());
        }
    }
}

impl BlueprintGear {
    /// Every part it names.
    pub fn parts(&self) -> Vec<&Id> {
        match self {
            Self::Server { design, .. } => design.named_parts().collect(),
            Self::Switch(id) | Self::Pdu(id) => vec![id],
            Self::Chassis(design) => design.build.parts().collect(),
        }
    }
}

impl Blueprint {
    fn uses(&self) -> BTreeSet<(Use, Id)> {
        let mut uses = BTreeSet::new();
        for rack in &self.racks {
            uses.insert((Use::Rack, rack.part.clone()));
        }
        for fixture in &self.fixtures {
            uses.insert((Use::Fixture, fixture.part.clone()));
        }
        for (_, unit) in self.units() {
            match &unit.gear {
                BlueprintGear::Switch(id) => {
                    uses.insert((Use::Switch, id.clone()));
                }
                BlueprintGear::Pdu(id) => {
                    uses.insert((Use::Pdu, id.clone()));
                }
                BlueprintGear::Chassis(design) => {
                    uses.insert((Use::NetChassis, design.build.chassis.clone()));
                    for module in design.build.modules() {
                        uses.insert((Use::NetModule, module.clone()));
                    }
                }
                BlueprintGear::Server { design, .. } => {
                    uses.insert((Use::Chassis, design.chassis.clone()));
                    uses.insert((Use::Board, design.board.clone()));
                    for fit in design.parts() {
                        uses.insert((Use::Fitted(fit.slot.kind), fit.part.clone()));
                    }
                }
            }
        }
        for cable in &self.cables {
            uses.insert((Use::Cable, cable.cable.clone()));
            for module in &cable.modules {
                uses.insert((Use::Module, module.clone()));
            }
            if let Some(breaker) = &cable.breaker {
                uses.insert((Use::Breaker, breaker.clone()));
            }
        }
        uses
    }

    /// Every part it names, each once.
    pub fn parts(&self) -> BTreeSet<Id> {
        self.uses().into_iter().map(|(_, id)| id).collect()
    }

    /// Every kind of floor, wall, tray and shelving it names, each once.
    pub fn structure_kinds(&self) -> BTreeSet<Id> {
        let walls = self.walls.iter().map(|w| &w.kind);
        let tiles = self.floors.iter().chain(&self.trays).chain(&self.shelves);
        tiles.map(|t| &t.kind).chain(walls).cloned().collect()
    }

    /// Puts one part wherever another was.
    pub fn replace_part(&mut self, from: &Id, to: &Id) {
        let swap = |id: &mut Id| {
            if id == from {
                id.clone_from(to);
            }
        };
        for rack in &mut self.racks {
            swap(&mut rack.part);
            for unit in &mut rack.units {
                match &mut unit.gear {
                    BlueprintGear::Server { design, .. } => design.replace(from, to),
                    BlueprintGear::Switch(id) | BlueprintGear::Pdu(id) => swap(id),
                    BlueprintGear::Chassis(design) => {
                        let build = &mut design.build;
                        swap(&mut build.chassis);
                        let lists = [
                            &mut build.supervisors,
                            &mut build.fabrics,
                            &mut build.supplies,
                            &mut build.fans,
                        ];
                        for list in lists {
                            list.iter_mut().for_each(swap);
                        }
                        build.cards.iter_mut().flatten().for_each(swap);
                    }
                }
            }
        }
        for fixture in &mut self.fixtures {
            swap(&mut fixture.part);
        }
        for cable in &mut self.cables {
            swap(&mut cable.cable);
            cable.modules.iter_mut().for_each(swap);
            if let Some(breaker) = &mut cable.breaker {
                swap(breaker);
            }
            for end in [&mut cable.a, &mut cable.b] {
                if let BlueprintEnd::Switch { part, .. }
                | BlueprintEnd::Panel { part }
                | BlueprintEnd::Source { part }
                | BlueprintEnd::Feeds { part, .. } = end
                {
                    swap(part);
                }
            }
        }
    }

    /// The rack units something has before it would reach what is above it.
    pub fn room_for(&self, registry: &Registry, rack: usize, unit: u8) -> u16 {
        let Some(held) = self.racks.get(rack) else {
            return 0;
        };
        let top = registry
            .rack
            .get(&held.part)
            .map_or(u16::from(u8::MAX), |r| u16::from(r.spec.item.units) + 1);
        held.units
            .iter()
            .filter_map(|u| match u.spot {
                Spot::Unit(above) if above > unit => Some(u16::from(above)),
                _ => None,
            })
            .min()
            .unwrap_or(top)
            .saturating_sub(unit.into())
    }

    /// The highest socket of each kind that cables use on a piece of
    /// equipment.
    fn sockets_used(&self, rack: usize, spot: Spot) -> impl Iterator<Item = Socket> {
        self.cables
            .iter()
            .flat_map(|c| [&c.a, &c.b])
            .filter_map(move |end| match end {
                BlueprintEnd::Here {
                    rack: r,
                    spot: s,
                    socket,
                } if usize::from(*r) == rack && *s == spot => Some(*socket),
                _ => None,
            })
    }

    /// The units a rack has to have to hold what is in one of these.
    pub fn height_needed(&self, registry: &Registry, rack: usize) -> u16 {
        let Some(held) = self.racks.get(rack) else {
            return 0;
        };
        held.units
            .iter()
            .filter_map(|u| {
                let Spot::Unit(unit) = u.spot else {
                    return None;
                };
                let height = Plant::height_of_kind(registry, &u.gear.kind());
                Some(u16::from(unit) + u16::from(height.max(1)) - 1)
            })
            .max()
            .unwrap_or(0)
    }
}

impl BlueprintGear {
    /// The equipment it would be.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Server { design, .. } => Kind::Server {
                design: (**design).clone(),
                idle_w: 0,
                max_w: 0,
            },
            Self::Switch(id) => Kind::Switch(id.clone()),
            Self::Chassis(design) => Kind::Chassis(Box::new(design.build.clone())),
            Self::Pdu(id) => Kind::Pdu(id.clone()),
        }
    }
}

/// How far apart two prices are, to put the nearest first.
fn apart(a: Option<i64>, b: i64) -> u64 {
    a.map_or(b.unsigned_abs(), |a| a.abs_diff(b))
}

impl GameState {
    /// What keeps a part from being had here, if anything does.
    pub fn part_trouble(&self, registry: &Registry, part: &Id) -> Option<PartTrouble> {
        if registry.listing(part).is_none() {
            return Some(PartTrouble::Missing);
        }
        let region = self.plant().region();
        let elsewhere = [
            registry.pdu.get(part).map(|p| &p.spec.item.regions),
            registry.panel.get(part).map(|p| &p.spec.item.regions),
            registry.breaker.get(part).map(|p| &p.spec.item.regions),
        ]
        .into_iter()
        .flatten()
        .any(|regions| !regions.contains(region));
        if elsewhere {
            return Some(PartTrouble::WrongRegion);
        }
        if unavailable(registry, part, self.date()).is_some() {
            return Some(PartTrouble::NotSold);
        }
        match lock_on(registry, part, self.business().trust(registry)) {
            Some(SaleLock::Reputation(needed)) => return Some(PartTrouble::Locked(needed)),
            Some(SaleLock::Research(_)) => return Some(PartTrouble::NeedsResearch),
            None => {}
        }
        None
    }

    /// The parts of a blueprint that cannot be had here, each with what could
    /// stand in for it if all the suggestions are taken.
    pub fn blueprint_troubles(&self, registry: &Registry, blueprint: &Blueprint) -> Vec<Troubled> {
        let mut swapped = blueprint.clone();
        let mut found: BTreeMap<Id, Troubled> = BTreeMap::new();
        for (as_what, part) in blueprint.uses() {
            if found.contains_key(&part) {
                continue;
            }
            let Some(trouble) = self.part_trouble(registry, &part) else {
                continue;
            };
            let suggestion = self.stand_in(registry, &swapped, as_what, &part);
            if let Some(to) = &suggestion {
                swapped.replace_part(&part, to);
            }
            found.insert(
                part.clone(),
                Troubled {
                    part,
                    trouble,
                    suggestion,
                },
            );
        }
        found.into_values().collect()
    }

    /// The part that could best take another's place.
    fn stand_in(
        &self,
        registry: &Registry,
        blueprint: &Blueprint,
        as_what: Use,
        part: &Id,
    ) -> Option<Id> {
        let price = registry.listing(part).map(|l| l.price);
        let region = self.plant().region();
        // What can be had, nearest in price first.
        macro_rules! best {
            ($table:ident, |$id:ident, $item:ident| $fits:expr) => {{
                registry
                    .$table
                    .iter()
                    .filter(|($id, entry)| {
                        let $item = &entry.spec.item;
                        let _ = &$item;
                        *$id != part && self.part_trouble(registry, $id).is_none() && $fits
                    })
                    .min_by_key(|(id, entry)| {
                        (apart(price, entry.spec.listing.price), (*id).clone())
                    })
                    .map(|(id, _)| id.clone())
            }};
        }
        match as_what {
            // Another panel can do for a panel. Nothing is suggested for
            // backup power.
            Use::Fixture => {
                registry.panel.get(part)?;
                best!(panel, |id, panel| true)
            }
            Use::Rack => {
                let held: Vec<usize> = (0..blueprint.racks.len())
                    .filter(|&i| blueprint.racks[i].part == *part)
                    .collect();
                let units = held
                    .iter()
                    .map(|&i| blueprint.height_needed(registry, i))
                    .max()
                    .unwrap_or(0);
                let sides = held
                    .iter()
                    .flat_map(|&i| &blueprint.racks[i].units)
                    .filter_map(|u| match u.spot {
                        Spot::Side(slot) => Some(u16::from(slot) + 1),
                        Spot::Unit(_) => None,
                    })
                    .max()
                    .unwrap_or(0);
                best!(rack, |id, rack| u16::from(rack.units) >= units
                    && u16::from(rack.side_slots) >= sides)
            }
            Use::Switch | Use::Pdu => {
                // Where it is used: the room there is and the sockets used.
                let places: Vec<(usize, Spot)> = blueprint
                    .units()
                    .filter(|(_, u)| u.gear.parts().first() == Some(&part))
                    .map(|(rack, u)| (rack, u.spot))
                    .collect();
                let room = places
                    .iter()
                    .filter_map(|&(rack, spot)| match spot {
                        Spot::Unit(unit) => Some(blueprint.room_for(registry, rack, unit)),
                        Spot::Side(_) => None,
                    })
                    .min()
                    .unwrap_or(u16::MAX);
                let beside = places.iter().any(|(_, s)| matches!(s, Spot::Side(_)));
                let railed = places.iter().any(|(_, s)| matches!(s, Spot::Unit(_)));
                let used = places
                    .iter()
                    .map(|&(rack, spot)| {
                        let count = |want: fn(Socket) -> bool| {
                            blueprint
                                .sockets_used(rack, spot)
                                .filter(|&s| want(s))
                                .count()
                        };
                        (
                            count(|s| matches!(s, Socket::Net(_))),
                            count(|s| matches!(s, Socket::Outlet(_))),
                        )
                    })
                    .fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
                if as_what == Use::Switch {
                    best!(switch, |id, switch| u16::from(switch.rack_units) <= room
                        && device_ports(registry, &Kind::Switch((*id).clone())).len()
                            >= used.0)
                } else {
                    best!(pdu, |id, pdu| u16::from(pdu.rack_units) <= room
                        && (!beside || pdu.rack_units == 0)
                        && (!railed || pdu.rack_units > 0)
                        && usize::from(pdu.c13_outlets) + usize::from(pdu.c19_outlets)
                            >= used.1)
                }
            }
            Use::Breaker => {
                // It has to suit the strips it feeds.
                let strips: Vec<_> = blueprint
                    .cables
                    .iter()
                    .filter(|c| c.breaker.as_ref() == Some(part))
                    .flat_map(|c| [&c.a, &c.b])
                    .filter_map(|end| {
                        let BlueprintEnd::Here { rack, spot, .. } = end else {
                            return None;
                        };
                        let held = blueprint.racks.get(usize::from(*rack))?;
                        let unit = held.units.iter().find(|u| u.spot == *spot)?;
                        let BlueprintGear::Pdu(id) = &unit.gear else {
                            return None;
                        };
                        let strip = &registry.pdu.get(id)?.spec.item;
                        Some((strip.poles, strip.amps))
                    })
                    .collect();
                let (poles, amps) = *strips.iter().min_by_key(|s| s.1)?;
                registry
                    .breaker
                    .iter()
                    .filter(|(id, b)| {
                        let b = &b.spec.item;
                        b.poles == poles
                            && b.amps <= amps
                            && b.regions.contains(region)
                            && self.part_trouble(registry, id).is_none()
                    })
                    // The largest the strips allow.
                    .max_by_key(|(id, b)| (b.spec.item.amps, (*id).clone()))
                    .map(|(id, _)| id.clone())
            }
            Use::Cable => {
                // Like for like if it is known, and otherwise by what it did.
                let wanted = registry.cable.get(part).map(|c| {
                    let c = &c.spec.item;
                    (c.medium, c.inlet, c.port, c.speed_mbps)
                });
                let (medium, inlet, port, speed) = wanted?;
                best!(cable, |id, cable| (
                    cable.medium,
                    cable.inlet,
                    cable.port,
                    cable.speed_mbps
                ) == (medium, inlet, port, speed))
            }
            Use::Module => {
                let was = &registry.transceiver.get(part)?.spec.item;
                best!(transceiver, |id, module| (
                    module.port,
                    module.speed_mbps,
                    module.fiber
                ) == (
                    was.port,
                    was.speed_mbps,
                    was.fiber
                ))
            }
            // Another case would take other modules, so none stands in.
            Use::NetChassis => None,
            Use::NetModule => {
                let was = registry.net_module.get(part).map(|m| &m.spec.item);
                best!(net_module, |id, other| was.is_none_or(|was| {
                    other.role == was.role
                        && other.families == was.families
                        && other.inlet == was.inlet
                        && other.ports == was.ports
                }) && was.is_some())
            }
            Use::Chassis | Use::Board | Use::Fitted(_) => {
                self.server_stand_in(registry, blueprint, as_what, part)
            }
        }
    }

    /// A part of a server that leaves every design using it as sound as it
    /// was meant to be.
    fn server_stand_in(
        &self,
        registry: &Registry,
        blueprint: &Blueprint,
        as_what: Use,
        part: &Id,
    ) -> Option<Id> {
        let price = registry.listing(part).map(|l| l.price);
        macro_rules! ids {
            ($table:ident) => {
                registry.$table.keys().collect::<Vec<_>>()
            };
        }
        let mut candidates = match as_what {
            Use::Chassis => ids!(chassis),
            Use::Board => ids!(motherboard),
            Use::Fitted(kind) => match kind {
                SlotKind::Cpu => ids!(cpu),
                SlotKind::Cooler => ids!(cooler),
                SlotKind::Memory => ids!(memory),
                SlotKind::Psu => ids!(psu),
                // The others take whatever goes in a bay or a card slot.
                _ => [ids!(drive), ids!(controller), ids!(nic), ids!(accelerator)]
                    .into_iter()
                    .find(|table| table.contains(&part))
                    .unwrap_or_else(|| ids!(drive)),
            },
            _ => return None,
        };
        candidates.retain(|id| *id != part && self.part_trouble(registry, id).is_none());
        candidates.sort_by_key(|id| {
            let theirs = part_listing(registry, id).map_or(0, |l| l.price);
            (apart(price, theirs), (*id).clone())
        });
        let designs: Vec<&Design> = blueprint
            .units()
            .filter_map(|(_, u)| match &u.gear {
                BlueprintGear::Server { design, .. } if design.named_parts().any(|p| p == part) => {
                    Some(&**design)
                }
                _ => None,
            })
            .collect();
        // Other parts may be in trouble too, in which case no one change makes
        // a design whole. Then it is enough that this part finds no fault.
        let lone = |design: &Design| {
            design
                .named_parts()
                .all(|p| p == part || registry.listing(p).is_some())
        };
        candidates
            .into_iter()
            .find(|candidate| {
                designs.iter().all(|&design| {
                    let mut tried = design.clone();
                    tried.replace(part, candidate);
                    !lone(design) || report(registry, &tried).complete()
                })
            })
            .cloned()
    }
}
