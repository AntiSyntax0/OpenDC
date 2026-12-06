//! Colocation: the racks whose space is for rent, private cages, and getting
//! clients' hardware racked and cabled when it arrives.

use std::collections::{BTreeSet, VecDeque};

use opendc_data::defs::{Medium, Sizing};
use opendc_data::geom::Tile;
use opendc_data::{Id, Registry};

use super::clients::{Span, Waiting};
use super::{Business, Ground, PlanTerms};
use crate::CommandError as E;
use crate::campus::Campus;
use crate::plant::{
    ClientGear, End, Facing, Gear, Kind, LinkSpec, Place, Placement, Plant, device_inlets,
    device_outlets, device_ports,
};

/// The most floor a cage may enclose.
const CAGE_TILES: usize = 100;
/// A rack of this many units or more is rented whole.
const FULL_RACK: u32 = 40;
/// How long clients take to send their gear, in minutes.
const SHIPPING_MINUTES: (u32, u32) = (24 * 60, 48 * 60);
const BOX_UNITS: u8 = 2;
const CAGE_BOXES: u8 = 4;

/// The rack units a colocation size takes. A cage counts its racks as whole.
pub fn units_of(size: &Sizing) -> u32 {
    if size.cage_racks > 0 {
        u32::from(size.cage_racks) * 42
    } else {
        size.units.into()
    }
}

fn rack_units(registry: &Registry, gear: &Gear) -> Option<u8> {
    match (&gear.kind, gear.place) {
        (Kind::Rack(part), Place::Floor { .. }) => {
            registry.rack.get(part).map(|r| r.spec.item.units)
        }
        _ => None,
    }
}

impl Business {
    /// Racks whose free space is for rent.
    pub fn colo_racks(&self) -> impl Iterator<Item = u32> {
        self.colo_racks.iter().copied()
    }

    pub fn rents_out(&self, rack: u32) -> bool {
        self.colo_racks.contains(&rack)
    }

    /// The space clients have in a rack, with who has it.
    pub fn spans_in(&self, rack: u32) -> impl Iterator<Item = (u32, Span)> {
        self.clients.values().flat_map(move |c| {
            c.spans
                .iter()
                .filter(move |s| s.rack == rack)
                .map(move |&s| (c.number, s))
        })
    }

    /// Keeps the machines of colocation clients whose service is suspended
    /// switched off, and those of everyone else on, as in a game saved before
    /// that was done.
    pub(crate) fn sync_colo_power(&self, plant: &mut Plant) {
        let suspended: BTreeSet<u32> = self
            .clients
            .values()
            .filter(|c| c.state == super::ClientState::Suspended)
            .map(|c| c.number)
            .collect();
        plant.switch_clients(&suspended);
    }

    pub(crate) fn set_colo_rack(&mut self, plant: &Plant, rack: u32, on: bool) -> Result<(), E> {
        let gear = plant.item(rack).ok_or(E::NoSuchGear)?;
        if !matches!(gear.kind, Kind::Rack(_)) || !matches!(gear.place, Place::Floor { .. }) {
            return Err(E::NeedsRack);
        }
        if !on && self.spans_in(rack).next().is_some() {
            return Err(E::RackRented);
        }
        let changed = if on {
            self.colo_racks.insert(rack)
        } else {
            self.colo_racks.remove(&rack)
        };
        if changed { Ok(()) } else { Err(E::NothingToDo) }
    }

    /// Forgets racks that have gone back to the store.
    /// Offers a rack's space or holds it back, without any checks. Returns
    /// whether that changed anything.
    pub(crate) fn set_offered(&mut self, rack: u32, offered: bool) -> bool {
        if offered {
            self.colo_racks.insert(rack)
        } else {
            self.colo_racks.remove(&rack)
        }
    }

    pub(crate) fn check_racks(&mut self, plant: &Plant) -> Result<(), E> {
        let standing = |rack: u32| {
            plant
                .item(rack)
                .is_some_and(|g| matches!(g.place, Place::Floor { .. }))
        };
        let rented = self
            .clients
            .values()
            .flat_map(|c| &c.spans)
            .any(|s| !standing(s.rack));
        if rented {
            return Err(E::RackRented);
        }
        self.colo_racks.retain(|&r| standing(r));
        self.members.retain(|&g, _| plant.item(g).is_some());
        Ok(())
    }

    /// Whether anything newly placed sits in space that is rented to someone
    /// else.
    pub(crate) fn check_spaces(
        &self,
        registry: &Registry,
        plant: &Plant,
        placed: &[Placement],
    ) -> Result<(), E> {
        for &Placement { gear, place } in placed {
            let Place::Rack { rack, unit } = place else {
                continue;
            };
            let Some(item) = plant.item(gear) else {
                continue;
            };
            let top = u16::from(unit) + u16::from(plant.height_of(registry, item));
            let owner = match item.kind {
                Kind::Client(theirs) => Some(theirs.client),
                _ => None,
            };
            let mut within = owner.is_none();
            for (client, span) in self.spans_in(rack) {
                let end = u16::from(span.unit) + u16::from(span.units);
                let overlaps = u16::from(unit) < end && u16::from(span.unit) < top;
                if overlaps && owner != Some(client) {
                    return Err(E::SpaceRented);
                }
                within |= owner == Some(client) && unit >= span.unit && top <= end;
            }
            if !within {
                return Err(E::SpaceRented);
            }
        }
        Ok(())
    }

    /// Which units of a rack are used or rented, counting from unit 1 at index
    /// zero.
    fn used_units(&self, registry: &Registry, plant: &Plant, rack: u32, units: u8) -> Vec<bool> {
        let mut used = vec![false; usize::from(units)];
        let mut mark = |from: u8, height: u8| {
            let from = usize::from(from.saturating_sub(1));
            for slot in used.iter_mut().skip(from).take(height.into()) {
                *slot = true;
            }
        };
        for (_, gear) in plant.mounted(rack) {
            if let Place::Rack { unit, .. } = gear.place
                && !matches!(gear.kind, Kind::Client(_))
            {
                mark(unit, plant.height_of(registry, gear));
            }
        }
        for (_, span) in self.spans_in(rack) {
            mark(span.unit, span.units);
        }
        used
    }

    /// The floor a cage around a tile encloses, if there is a cage around it.
    pub fn cage_around(
        registry: &Registry,
        campus: &Campus,
        start: Tile,
    ) -> Option<BTreeSet<Tile>> {
        campus.floor(start)?;
        let mut inside = BTreeSet::from([start]);
        let mut queue = VecDeque::from([start]);
        let mut mesh = false;
        while let Some(tile) = queue.pop_front() {
            for side in Facing::ALL {
                let step = side.step();
                let next = (tile.0 + step.0, tile.1 + step.1);
                if let Some(wall) = campus.wall(side.edge_of(tile)) {
                    mesh |= registry.wall.get(&wall.kind).is_some_and(|w| w.spec.cage);
                } else if campus.floor(next).is_none() {
                    // Open to the weather is no cage.
                    return None;
                } else if inside.insert(next) {
                    if inside.len() > CAGE_TILES {
                        return None;
                    }
                    queue.push_back(next);
                }
            }
        }
        mesh.then_some(inside)
    }

    /// Whole racks for a cage client: that many empty racks in one cage that
    /// holds no other client and no rack that is not for rent.
    fn find_cage(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        wanted: u8,
    ) -> Option<Vec<Span>> {
        let racks: Vec<(u32, Tile, u8)> = plant
            .gear()
            .filter_map(|(id, g)| match g.place {
                Place::Floor { tile, .. } => Some((id, tile, rack_units(registry, g)?)),
                _ => None,
            })
            .collect();
        let mut seen = BTreeSet::new();
        for &(_, tile, _) in &racks {
            if seen.contains(&tile) {
                continue;
            }
            let Some(cage) = Self::cage_around(registry, campus, tile) else {
                continue;
            };
            seen.extend(cage.iter().copied());
            let within: Vec<_> = racks.iter().filter(|r| cage.contains(&r.1)).collect();
            let private = within
                .iter()
                .all(|r| self.rents_out(r.0) && self.spans_in(r.0).next().is_none());
            if !private {
                continue;
            }
            let spans: Vec<Span> = within
                .iter()
                .filter(|&&&(id, _, units)| {
                    !self.used_units(registry, plant, id, units).contains(&true)
                })
                .take(wanted.into())
                .map(|&&(rack, _, units)| Span {
                    rack,
                    unit: 1,
                    units,
                })
                .collect();
            if spans.len() == usize::from(wanted) {
                return Some(spans);
            }
        }
        None
    }

    /// Rack space for a colocation client, if there is any.
    pub(super) fn find_space(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        terms: &PlanTerms,
    ) -> Option<Vec<Span>> {
        if terms.size.cage_racks > 0 {
            return self.find_cage(registry, plant, campus, terms.size.cage_racks);
        }
        let wanted = terms.size.units;
        let full = u32::from(wanted) >= FULL_RACK;
        // The fullest rack that still has room, to leave whole racks free.
        let mut best: Option<(usize, u32, Span)> = None;
        for &rack in &self.colo_racks {
            let Some(units) = plant.item(rack).and_then(|g| rack_units(registry, g)) else {
                continue;
            };
            let used = self.used_units(registry, plant, rack, units);
            let free = used.iter().filter(|&&u| !u).count();
            let span = if full {
                (free == used.len() && units >= wanted).then_some(Span {
                    rack,
                    unit: 1,
                    units,
                })
            } else {
                used.windows(wanted.into())
                    .position(|w| !w.contains(&true))
                    .map(|at| Span {
                        rack,
                        unit: at as u8 + 1,
                        units: wanted,
                    })
            };
            if let Some(span) = span
                && best.is_none_or(|(f, ..)| free < f)
            {
                best = Some((free, rack, span));
            }
        }
        best.map(|(_, _, span)| vec![span])
    }

    /// Reserves a client's space and has them send their gear.
    pub(super) fn ship(&mut self, ground: &mut Ground<'_>, number: u32, spans: Vec<Span>) {
        let Some(client) = self.clients.get_mut(&number) else {
            return;
        };
        let size = client.terms.size;
        let units = units_of(&size);
        let (count, height) = if size.cage_racks > 0 {
            (size.cage_racks.saturating_mul(CAGE_BOXES), BOX_UNITS)
        } else if units <= u32::from(BOX_UNITS) {
            (1, units.max(1) as u8)
        } else {
            ((units / 5).clamp(1, 8) as u8, BOX_UNITS)
        };
        // They draw most of what they said they would.
        let share = 65 + ground.rng.below(36);
        let watts = (client.need.watts * share / 100 / u32::from(count)).max(20);
        let gear = ClientGear {
            client: number,
            units: height,
            watts,
            port_mbps: client.terms.size.port_mbps.max(100),
        };
        client.spans = spans;
        client.boxes = count;
        let wait = SHIPPING_MINUTES.0 + ground.rng.below(SHIPPING_MINUTES.1);
        let boxes = vec![gear; count.into()];
        ground
            .shop
            .ship_client(ground.now, wait.into(), &client.name, &boxes);
    }

    /// Racks, powers and connects whatever of the clients' gear has arrived.
    pub(super) fn arrange_colo(&mut self, ground: &mut Ground<'_>) {
        let numbers: Vec<u32> = self
            .clients
            .values()
            .filter(|c| !c.spans.is_empty())
            .map(|c| c.number)
            .collect();
        for number in numbers {
            self.rack_gear(ground, number);
            let theirs: Vec<u32> = ground
                .plant
                .client_gear(number)
                .filter(|(_, g)| g.place != Place::Store)
                .map(|(id, _)| id)
                .collect();
            let mut waiting = None;
            for gear in theirs {
                if let Err(why) = power_up(ground, gear).and_then(|()| plug_in(ground, gear)) {
                    waiting = Some(why);
                }
            }
            if let Some(client) = self.clients.get_mut(&number) {
                client.waiting = waiting;
            }
        }
    }

    /// Has the technician mount a client's gear in their space.
    fn rack_gear(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(spans) = self.clients.get(&number).map(|c| c.spans.clone()) else {
            return;
        };
        let stored: Vec<u32> = ground
            .plant
            .client_gear(number)
            .filter(|(_, g)| g.place == Place::Store)
            .map(|(id, _)| id)
            .collect();
        for gear in stored {
            let free = spans.iter().find_map(|span| {
                (span.unit..span.unit.saturating_add(span.units)).find_map(|unit| {
                    let placement = Placement {
                        gear,
                        place: Place::Rack {
                            rack: span.rack,
                            unit,
                        },
                    };
                    let fits = ground
                        .plant
                        .check_place(ground.registry, ground.campus, placement)
                        .is_ok()
                        && self
                            .check_spaces(ground.registry, ground.plant, &[placement])
                            .is_ok();
                    fits.then_some(placement)
                })
            });
            if let Some(placement) = free {
                // Checked just above.
                let _ = ground
                    .plant
                    .install(ground.registry, ground.campus, &[placement]);
            }
        }
    }
}

/// Parts for sale of a cable medium, cheapest first.
fn cables(registry: &Registry, wanted: &[Medium]) -> Vec<Id> {
    let mut found: Vec<(i64, Id)> = registry
        .cable
        .iter()
        .filter(|(_, c)| wanted.contains(&c.spec.item.medium))
        .map(|(id, _)| (registry.listing(id).map_or(0, |l| l.price), id.clone()))
        .collect();
    found.sort();
    found.into_iter().map(|(_, id)| id).collect()
}

/// Runs the first of some cables that will work, if its parts can be paid for.
fn run_first(
    ground: &mut Ground<'_>,
    tries: &[(End, End)],
    medium: &[Medium],
    none: Waiting,
) -> Result<(), Waiting> {
    let kinds = cables(ground.registry, medium);
    let found = tries.iter().find_map(|&(a, b)| {
        kinds.iter().find_map(|cable| {
            let spec = LinkSpec::new(a, b, cable.clone());
            ground
                .plant
                .draft(ground.registry, ground.campus, &spec)
                .is_ok()
                .then_some(spec)
        })
    });
    let spec = found.ok_or(none)?;
    let mut plant = ground.plant.clone();
    let mut shop = ground.shop.clone();
    let when = (ground.date, ground.now);
    let cost = plant
        .connect(ground.registry, ground.campus, &mut shop, when, &[spec])
        .map_err(|_| none)?;
    if !ground.company.can_pay(cost) {
        return Err(Waiting::Funds);
    }
    (*ground.plant, *ground.shop) = (plant, shop);
    ground.company.cash = ground.company.cash.minus(cost);
    Ok(())
}

/// Plugs a piece of gear into a strip in its rack.
fn power_up(ground: &mut Ground<'_>, gear: u32) -> Result<(), Waiting> {
    let plant = &*ground.plant;
    let Some(item) = plant.item(gear) else {
        return Ok(());
    };
    let inlets = device_inlets(ground.registry, &item.kind).len() as u8;
    let end = End::Inlet { gear, inlet: 0 };
    if inlets == 0 || !plant.port_free(end) {
        return Ok(());
    }
    let rack = plant.rack_of(gear);
    let strips: Vec<(u32, Id)> = plant
        .gear()
        .filter(|&(id, _)| plant.rack_of(id) == rack)
        .filter_map(|(id, g)| match &g.kind {
            Kind::Pdu(part) if g.place != Place::Store => Some((id, part.clone())),
            _ => None,
        })
        .collect();
    let mut tries = Vec::new();
    for (pdu, part) in strips {
        let count = device_outlets(ground.registry, plant.region(), &part).len();
        for outlet in 0..count as u16 {
            let from = End::Outlet { pdu, outlet };
            if plant.port_free(from) {
                tries.push((from, end));
            }
        }
    }
    run_first(ground, &tries, &[Medium::Cord], Waiting::Outlet)
}

/// Connects a piece of gear to a switch, one in its own rack for preference.
fn plug_in(ground: &mut Ground<'_>, gear: u32) -> Result<(), Waiting> {
    let plant = &*ground.plant;
    let Some(item) = plant.item(gear) else {
        return Ok(());
    };
    let ports = device_ports(ground.registry, &item.kind).len() as u16;
    let cabled = (0..ports).any(|port| !plant.port_free(End::Net { gear, port }));
    if ports == 0 || cabled {
        return Ok(());
    }
    let rack = plant.rack_of(gear);
    let mut switches: Vec<(bool, u32)> = plant
        .gear()
        .filter(|(_, g)| g.kind.is_switch() && g.place != Place::Store)
        .map(|(id, _)| (plant.rack_of(id) != rack, id))
        .collect();
    switches.sort_unstable();
    let mut tries = Vec::new();
    for (_, switch) in switches {
        let Some(item) = plant.item(switch) else {
            continue;
        };
        let free = device_ports(ground.registry, &item.kind).len() as u16;
        let open = (0..free).filter(|&port| plant.port_free(End::Net { gear: switch, port }));
        for far in open {
            for port in 0..ports {
                tries.push((
                    End::Net { gear, port },
                    End::Net {
                        gear: switch,
                        port: far,
                    },
                ));
            }
        }
    }
    run_first(
        ground,
        &tries,
        &[Medium::Copper, Medium::Dac],
        Waiting::SwitchPort,
    )
}
