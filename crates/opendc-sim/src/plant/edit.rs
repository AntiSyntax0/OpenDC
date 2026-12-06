//! The orders the player gives about equipment and cables.

use std::collections::BTreeMap;

use opendc_data::defs::{Medium, PortType, Service, Transceiver, TrayCarries, UnitRole};
use opendc_data::geom::{Edge, Tile};
use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::replacement;
use super::route::MAX_VIA;
use super::{
    End, Energy, Gear, Kind, Link, LinkClass, MAX_LINKS, MAX_RUN, Place, Plant, Stock, Task, Trip,
    cage_fits, device_inlets, device_outlets,
};
use crate::campus::{Campus, TraySlot};
use crate::command::valid_name;
use crate::server::{ArraySetup, Goods, Shop};
use crate::{CommandError as E, Money};

/// Cable used for each rack unit of height inside a rack, in millimetres, and
/// what is left over at the ends.
const UNIT_MM: u32 = 45;
const RACK_SLACK_MM: u32 = 600;
/// What a feeder needs beyond the distance, in tenths of a metre.
pub(super) const FEEDER_SLACK_DM: u32 = 25;

/// Where to put one piece of equipment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub gear: u32,
    pub place: Place,
}

/// A cable the player asks for. The game chooses the length.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkSpec {
    pub a: End,
    pub b: End,
    pub cable: Id,
    /// For fiber, the transceiver at `a` and then the one at `b`.
    pub modules: Vec<Id>,
    /// For a circuit feed, the breaker to fit.
    pub breaker: Option<Id>,
    /// Tiles of tray the cable must pass through, in order.
    pub via: Vec<Tile>,
}

impl LinkSpec {
    pub fn new(a: End, b: End, cable: Id) -> Self {
        Self {
            a,
            b,
            cable,
            modules: Vec::new(),
            breaker: None,
            via: Vec::new(),
        }
    }
}

/// The parts a cable is made of, as they are kept in the store.
pub fn link_goods(link: &Link) -> Vec<Stock> {
    let loose = |part: &Id| Stock {
        part: part.clone(),
        length_m: 0,
    };
    let mut goods = vec![Stock {
        part: link.cable.clone(),
        length_m: link.length_m,
    }];
    goods.extend(link.modules.iter().map(loose));
    goods.extend(link.breaker.iter().map(loose));
    goods
}

fn module_of<'a>(registry: &'a Registry, id: &Id) -> Result<&'a Transceiver, E> {
    let entry = registry.transceiver.get(id).ok_or(E::UnknownItem)?;
    Ok(&entry.spec.item)
}

/// Whether a module goes in a cage and the cage can run it.
fn module_fits(module: &Transceiver, port: super::DevicePort) -> bool {
    cage_fits(module.port, port.port) && module.speed_mbps <= port.speed_mbps
}

/// Whether there is a wall that things can hang on: one that is neither a door
/// nor a curtain or panel around an aisle.
pub(super) fn solid_wall(registry: &Registry, campus: &Campus, edge: Edge) -> bool {
    campus.wall(edge).is_some_and(|w| {
        !w.door
            && !registry
                .wall
                .get(&w.kind)
                .is_some_and(|k| k.spec.containment)
    })
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}

impl Plant {
    /// Whether something could be put somewhere from the store.
    pub fn check_place(
        &self,
        registry: &Registry,
        campus: &Campus,
        placement: Placement,
    ) -> Result<(), E> {
        let gear = self.item(placement.gear).ok_or(E::NoSuchGear)?;
        require(gear.place == Place::Store, E::NotInStore)?;
        self.check_spot(registry, campus, placement)
    }

    /// Whether there is room for a piece of gear somewhere, not counting what
    /// it takes up itself.
    pub(super) fn check_spot(
        &self,
        registry: &Registry,
        campus: &Campus,
        Placement { gear: id, place }: Placement,
    ) -> Result<(), E> {
        let gear = self.item(id).ok_or(E::NoSuchGear)?;
        let others = || self.gear().filter(move |&(other, _)| other != id);
        match (&gear.kind, place) {
            (Kind::Rack(_), Place::Floor { tile, .. }) => {
                require(campus.floor(tile).is_some(), E::NeedsFloor)?;
                let taken = others()
                    .any(|(_, g)| matches!(g.place, Place::Floor { tile: t, .. } if t == tile));
                require(!taken && campus.shelf(tile).is_none(), E::SpaceTaken)
            }
            (Kind::Panel(part), Place::Wall { tile, side }) => {
                let panel = registry.panel.get(part).ok_or(E::UnknownItem)?;
                require(
                    panel.spec.item.regions.contains(&self.region),
                    E::WrongRegion,
                )?;
                let hung = others().any(|(_, g)| g.place == place);
                require(!hung, E::SpaceTaken)?;
                require(campus.floor(tile).is_some(), E::NeedsFloor)?;
                let edge = side.edge_of(tile);
                require(solid_wall(registry, campus, edge), E::NeedsWall)?;
                require(campus.hookup_at(edge).is_none(), E::HookupHere)
            }
            (Kind::Cooler(part), place) => {
                let others = others().map(|(_, g)| g.place);
                self.check_cooler_spot(registry, campus, part, place, others)
            }
            (Kind::Unit(part), Place::Floor { tile, .. } | Place::Yard { tile, .. }) => {
                let unit = &registry
                    .power_unit
                    .get(part)
                    .ok_or(E::UnknownItem)?
                    .spec
                    .item;
                require(unit.regions.contains(&self.region), E::WrongRegion)?;
                let outdoors = matches!(place, Place::Yard { .. });
                require(
                    unit.role.outdoors() == outdoors,
                    if outdoors {
                        E::NeedsFloor
                    } else {
                        E::NeedsYard
                    },
                )?;
                if outdoors {
                    require(campus.floor(tile).is_none(), E::NeedsYard)?;
                    require(campus.may_build(tile), E::NeedsYard)?;
                    require(campus.tree(tile).is_none(), E::NeedsYard)?;
                } else {
                    require(campus.floor(tile).is_some(), E::NeedsFloor)?;
                }
                let taken = others().any(|(_, g)| {
                    matches!(g.place, Place::Floor { tile: t, .. } | Place::Yard { tile: t, .. }
                        if t == tile)
                });
                require(!taken && campus.shelf(tile).is_none(), E::SpaceTaken)
            }
            (Kind::Pdu(part), _) => {
                let pdu = registry.pdu.get(part).ok_or(E::UnknownItem)?;
                require(pdu.spec.item.regions.contains(&self.region), E::WrongRegion)?;
                match place {
                    Place::Side { rack, slot } if pdu.spec.item.rack_units == 0 => {
                        let spec = self.rack_spec(registry, rack)?;
                        require(slot < spec.side_slots, E::DoesNotFit)?;
                        let taken = others().any(|(_, g)| g.place == place);
                        require(!taken, E::SpaceTaken)
                    }
                    Place::Rack { rack, unit } if pdu.spec.item.rack_units > 0 => {
                        self.check_units(registry, (id, gear), rack, unit)
                    }
                    _ => Err(E::DoesNotFit),
                }
            }
            (
                Kind::Server { .. } | Kind::Switch(_) | Kind::Client(_) | Kind::Chassis(_),
                Place::Rack { rack, unit },
            ) => {
                // A tower case stands on a shelf, fitted from the store.
                if let Some(units) = Self::tower_units(registry, &gear.kind) {
                    let shelf = gear.shelf.is_some() || self.shelf_for(registry, units).is_some();
                    require(shelf, E::NeedsRackShelf)?;
                }
                self.check_units(registry, (id, gear), rack, unit)
            }
            _ => Err(E::DoesNotFit),
        }
    }

    /// How many rack units a tower case takes with its shelf, if it is one.
    pub fn tower_units(registry: &Registry, kind: &Kind) -> Option<u8> {
        let Kind::Server { design, .. } = kind else {
            return None;
        };
        let chassis = &registry.chassis.get(&design.chassis)?.spec.item;
        chassis.tower.then_some(chassis.rack_units)
    }

    /// The rack shelf that a tower case of some height would stand on: the
    /// cheapest in the store that holds it. On a plan, where anything can be
    /// had, the cheapest there is.
    pub fn shelf_for(&self, registry: &Registry, units: u8) -> Option<Id> {
        let holds = |id: &Id| {
            registry
                .rack_shelf
                .get(id)
                .is_some_and(|s| s.spec.item.most_units >= units)
        };
        let price = |id: &&Id| (registry.listing(id).map_or(0, |l| l.price), (*id).clone());
        let spare = self
            .spares
            .iter()
            .filter(|(s, n)| **n > 0 && s.length_m == 0 && holds(&s.part))
            .map(|(s, _)| &s.part)
            .min_by_key(price);
        match spare {
            Some(found) => Some(found.clone()),
            None if self.roomy => registry
                .rack_shelf
                .keys()
                .filter(|id| holds(id))
                .min_by_key(price)
                .cloned(),
            None => None,
        }
    }

    /// Stands a tower case that is going into a rack on a shelf from the
    /// store, unless it has one.
    pub(super) fn fit_shelf(&mut self, registry: &Registry, id: u32) {
        let Some(gear) = self.gear.get(&id) else {
            return;
        };
        if gear.shelf.is_some() || !matches!(gear.place, Place::Rack { .. }) {
            return;
        }
        let Some(units) = Self::tower_units(registry, &gear.kind) else {
            return;
        };
        let Some(shelf) = self.shelf_for(registry, units) else {
            return;
        };
        // On a plan there need be none in the store.
        self.take_spare(&Stock {
            part: shelf.clone(),
            length_m: 0,
        });
        if let Some(gear) = self.gear.get_mut(&id) {
            gear.shelf = Some(shelf);
        }
    }

    pub(super) fn rack_spec<'a>(
        &self,
        registry: &'a Registry,
        rack: u32,
    ) -> Result<&'a opendc_data::defs::Rack, E> {
        let gear = self.item(rack).ok_or(E::NeedsRack)?;
        require(matches!(gear.place, Place::Floor { .. }), E::NeedsRack)?;
        match &gear.kind {
            Kind::Rack(part) => Ok(&registry.rack.get(part).ok_or(E::UnknownItem)?.spec.item),
            _ => Err(E::NeedsRack),
        }
    }

    fn check_units(
        &self,
        registry: &Registry,
        (id, gear): (u32, &Gear),
        rack: u32,
        unit: u8,
    ) -> Result<(), E> {
        let units = u16::from(self.rack_spec(registry, rack)?.units);
        let (low, tall) = (u16::from(unit), u16::from(self.height_of(registry, gear)));
        require(low >= 1 && low + tall <= units + 1, E::DoesNotFit)?;
        let clash = self.mounted(rack).any(|(number, other)| match other.place {
            Place::Rack { unit, .. } if number != id => {
                let from = u16::from(unit);
                low < from + u16::from(self.height_of(registry, other)) && from < low + tall
            }
            _ => false,
        });
        require(!clash, E::SpaceTaken)
    }

    /// Has the technician put equipment from the store in place, as one job.
    pub(crate) fn install(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        items: &[Placement],
    ) -> Result<(), E> {
        require(!items.is_empty(), E::NothingToDo)?;
        require(items.len() <= 256, E::TooMuchAtOnce)?;
        let mut tasks = Vec::new();
        for &item in items {
            self.check_place(registry, campus, item)?;
            if let Some(gear) = self.gear.get_mut(&item.gear) {
                gear.place = item.place;
                gear.installed = false;
            }
            self.fit_shelf(registry, item.gear);
            tasks.push(Task::Install(item.gear));
        }
        self.add_work(registry, tasks);
        Ok(())
    }

    /// Takes equipment out and back to the store, at once. Its cables come out
    /// with it and become spares.
    pub(crate) fn remove(&mut self, items: &[u32]) -> Result<(), E> {
        require(!items.is_empty(), E::NothingToDo)?;
        require(items.len() <= MAX_LINKS, E::TooMuchAtOnce)?;
        let mut items = items.to_vec();
        // Whatever is in a rack comes out before the rack itself.
        items.sort_by_key(|id| matches!(self.item(*id).map(|g| &g.kind), Some(Kind::Rack(_))));
        for id in items {
            let gear = self.item(id).ok_or(E::NoSuchGear)?;
            require(gear.place != Place::Store, E::NothingToDo)?;
            // What clients own stays where it was put for them.
            require(!matches!(gear.kind, Kind::Client(_)), E::ClientEquipment)?;
            if matches!(gear.kind, Kind::Rack(_)) {
                require(self.mounted(id).next().is_none(), E::RackNotEmpty)?;
            }
            self.take_out(id);
        }
        self.claim();
        Ok(())
    }

    /// Unplugs a piece of equipment and puts it in the store.
    pub(super) fn take_out(&mut self, id: u32) {
        let cables: Vec<u32> = self
            .links()
            .filter(|(_, l)| l.a.gear() == Some(id) || l.b.gear() == Some(id))
            .map(|(l, _)| l)
            .collect();
        for link in cables {
            self.unplug(link);
        }
        self.call_off_where(|end| end.gear() == Some(id));
        self.prune_staged();
        self.drop_refit(id);
        self.part_pair(id);
        self.drop_task(Task::Install(id));
        self.drop_task(Task::Restart(id));
        // A tower's shelf comes out with it, back to the spares.
        let shelf = self.gear.get_mut(&id).and_then(|g| g.shelf.take());
        if let Some(part) = shelf {
            *self.spares.entry(Stock { part, length_m: 0 }).or_default() += 1;
        }
        if let Some(gear) = self.gear.get_mut(&id) {
            // Taking it out switches it off, and a dead part stays dead.
            (gear.health.hung, gear.health.managed) = (false, false);
            gear.place = Place::Store;
            gear.installed = false;
            gear.load_test = false;
            gear.work = 0;
            gear.main = Trip::default();
            gear.shed = false;
            gear.energy = Energy::default();
            gear.restart = 0;
        }
    }

    /// On a copy that is only for working things out: sets something down
    /// somewhere else.
    pub(crate) fn put(&mut self, gear: u32, place: Place) {
        if let Some(gear) = self.gear.get_mut(&gear) {
            gear.place = place;
        }
    }

    pub(crate) fn unplug(&mut self, id: u32) {
        if let Some(link) = self.links.remove(&id) {
            if link.has_parts {
                for stock in link_goods(&link) {
                    // A cable that has failed is thrown away.
                    if link.fault.is_none() || stock.part != link.cable {
                        *self.spares.entry(stock).or_default() += 1;
                    }
                }
            }
            self.drop_task(Task::Cable(id));
            self.drop_task(Task::Replace(id));
            self.drop_task(Task::TestCable(id));
        }
    }

    pub(crate) fn disconnect(&mut self, links: &[u32]) -> Result<(), E> {
        require(!links.is_empty(), E::NothingToDo)?;
        require(links.len() <= MAX_LINKS, E::TooMuchAtOnce)?;
        for &id in links {
            // A cable that is waiting to take another's place can be called
            // off in the same way.
            if self.staged.contains_key(&id) {
                self.call_off(id);
            } else {
                require(self.links.contains_key(&id), E::UnknownLink)?;
                self.unplug(id);
            }
        }
        self.prune_staged();
        self.claim();
        Ok(())
    }

    /// Runs cables, as one job. Parts that are neither spare nor already on
    /// the way are ordered, and what they cost is returned.
    pub(crate) fn connect(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        (date, now): (Date, u64),
        specs: &[LinkSpec],
    ) -> Result<Money, E> {
        require(!specs.is_empty(), E::NothingToDo)?;
        require(
            specs.len() <= MAX_RUN
                && self.links.len() + self.staged.len() + specs.len() <= MAX_LINKS,
            E::TooMuchAtOnce,
        )?;
        let mut tasks = Vec::new();
        for spec in specs {
            let link = self.draft(registry, campus, spec)?;
            let id = self.next_number();
            self.links.insert(id, link);
            tasks.push(Task::Cable(id));
        }
        let cost = self.order_missing(registry, campus, shop, (date, now))?;
        self.add_work(registry, tasks);
        self.claim();
        Ok(cost)
    }

    /// Orders what waiting cables need that is neither spare nor on its way,
    /// and returns what that costs.
    pub(super) fn order_missing(
        &self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        (date, now): (Date, u64),
    ) -> Result<Money, E> {
        let short = self.shortage(shop, &BTreeMap::new());
        self.order_short(registry, campus, shop, (date, now), short)
    }

    fn order_short(
        &self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        (date, now): (Date, u64),
        short: BTreeMap<Stock, u32>,
    ) -> Result<Money, E> {
        let short: Vec<(Goods, u16)> = short
            .into_iter()
            .map(|(stock, count)| {
                let goods = Goods::Part {
                    part: stock.part,
                    length_m: stock.length_m,
                };
                (goods, u16::try_from(count).unwrap_or(u16::MAX))
            })
            .collect();
        let mut cost = Money::ZERO;
        if !short.is_empty() {
            cost = shop.order_supplies(registry, (date, now), &short)?;
            let room = self.store_capacity(registry, campus);
            require(
                self.roomy || self.store_used(registry, shop) <= room,
                E::StorageFull,
            )?;
        }
        Ok(cost)
    }

    /// Orders what cables yet to be asked for will need, along with whatever
    /// waiting ones do, and returns what that costs.
    pub(crate) fn order_ahead(
        &self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        more: &BTreeMap<Stock, u32>,
    ) -> Result<Money, E> {
        self.order_short(registry, campus, shop, when, self.shortage(shop, more))
    }

    /// What waiting cables, and others besides, need that is neither spare nor
    /// on its way.
    fn shortage(&self, shop: &Shop, more: &BTreeMap<Stock, u32>) -> BTreeMap<Stock, u32> {
        let mut wanted = more.clone();
        let staged = self.staged.values().map(|s| &s.link);
        for link in self.links.values().chain(staged).filter(|l| !l.has_parts) {
            for stock in link_goods(link) {
                *wanted.entry(stock).or_default() += 1;
            }
        }
        for link in self.replacements() {
            *wanted.entry(replacement(link)).or_default() += 1;
        }
        for (&gear, _) in self.refits.iter().filter(|(_, r)| !r.has_parts) {
            for stock in self.refit_adds(gear) {
                *wanted.entry(stock).or_default() += 1;
            }
        }
        let mut coming: BTreeMap<Stock, u32> = self.spares.clone();
        for line in shop.orders().iter().flat_map(|o| &o.lines) {
            if let Goods::Part { part, length_m } = &line.goods {
                let stock = Stock {
                    part: part.clone(),
                    length_m: *length_m,
                };
                *coming.entry(stock).or_default() += u32::from(line.count);
            }
        }
        wanted
            .into_iter()
            .filter_map(|(stock, need)| {
                let have = coming.get(&stock).copied().unwrap_or(0);
                (need > have).then(|| (stock, need - have))
            })
            .collect()
    }

    /// What the cables of some requests would cost to order, given the spares.
    /// For showing before anything is done.
    pub fn parts_needed(&self, link: &Link) -> Vec<(Stock, bool)> {
        let mut left = self.spares.clone();
        link_goods(link)
            .into_iter()
            .map(|stock| {
                let spare = left.get_mut(&stock).filter(|n| **n > 0);
                let have = spare.map(|n| *n -= 1).is_some();
                (stock, have)
            })
            .collect()
    }

    /// Sets spare parts aside for the cables that wait for them, oldest first.
    pub(crate) fn claim(&mut self) {
        let waiting: Vec<u32> = self
            .refits
            .iter()
            .filter(|(_, r)| !r.has_parts)
            .map(|(&gear, _)| gear)
            .collect();
        for gear in waiting {
            let mut needed: BTreeMap<Stock, u32> = BTreeMap::new();
            for stock in self.refit_adds(gear) {
                *needed.entry(stock).or_default() += 1;
            }
            let enough = needed.iter().all(|(s, &n)| self.spare_count(s) >= n);
            if enough {
                for (stock, n) in needed {
                    for _ in 0..n {
                        self.take_spare(&stock);
                    }
                }
                if let Some(refit) = self.refits.get_mut(&gear) {
                    refit.has_parts = true;
                }
            }
        }
        let staged = self.staged.values_mut().map(|s| &mut s.link);
        for link in self
            .links
            .values_mut()
            .chain(staged)
            .filter(|l| !l.has_parts)
        {
            let mut needed: BTreeMap<Stock, u32> = BTreeMap::new();
            for stock in link_goods(link) {
                *needed.entry(stock).or_default() += 1;
            }
            let enough = needed
                .iter()
                .all(|(s, &n)| self.spares.get(s).copied().unwrap_or(0) >= n);
            if enough {
                for (stock, n) in needed {
                    if let Some(have) = self.spares.get_mut(&stock) {
                        *have -= n;
                        if *have == 0 {
                            self.spares.remove(&stock);
                        }
                    }
                }
                link.has_parts = true;
            }
        }
    }

    /// The cable a request would give, or why it cannot be run.
    pub fn draft(&self, registry: &Registry, campus: &Campus, spec: &LinkSpec) -> Result<Link, E> {
        let cable = &registry
            .cable
            .get(&spec.cable)
            .ok_or(E::UnknownItem)?
            .spec
            .item;
        let class = LinkClass::of(cable.medium);
        let mut spec = spec.clone();
        // The ends are kept in a set order.
        let backwards = matches!(
            (spec.a, spec.b),
            (End::Uplink { .. }, End::Net { .. })
                | (End::Inlet { .. }, End::Outlet { .. })
                | (End::Input { .. }, End::Breaker { .. })
                | (End::Condenser { .. }, End::Coil { .. })
                | (
                    End::PowerIn { .. },
                    End::Utility { .. } | End::PowerOut { .. }
                )
        );
        if backwards {
            std::mem::swap(&mut spec.a, &mut spec.b);
            spec.modules.reverse();
        }
        require(spec.via.len() <= MAX_VIA, E::TooMuchAtOnce)?;
        require(spec.via.iter().all(|&t| campus.contains(t)), E::OutsideSite)?;
        let free = |end: End| require(self.port_free(end), E::PortTaken);
        let placed = |id: u32| {
            let gear = self.item(id).ok_or(E::NoSuchGear)?;
            require(gear.place != Place::Store, E::NotMounted)?;
            Ok::<&Gear, E>(gear)
        };
        let same_rack =
            |a: u32, b: u32| self.rack_of(a).is_some() && self.rack_of(a) == self.rack_of(b);

        let mut breaker = None;
        match (class, spec.a, spec.b) {
            (LinkClass::Data, a @ (End::Net { .. } | End::Uplink { .. }), b)
                if matches!(b, End::Net { .. } | End::Uplink { .. }) =>
            {
                require(a.gear().is_some() || b.gear().is_some(), E::PortsDoNotMatch)?;
                require(a.gear() != b.gear(), E::PortsDoNotMatch)?;
                for end in [a, b] {
                    if let Some(id) = end.gear() {
                        placed(id)?;
                    }
                    free(end)?;
                }
                if let (End::Net { gear, .. }, End::Uplink { .. }) = (a, b) {
                    require(self.takes_a_line(registry, gear), E::TooManyLines)?;
                }
            }
            (LinkClass::Cord, a @ End::Outlet { pdu, outlet }, b @ End::Inlet { gear, inlet }) => {
                let strip = placed(pdu)?;
                let device = placed(gear)?;
                require(same_rack(pdu, gear), E::DifferentRack)?;
                let Kind::Pdu(part) = &strip.kind else {
                    return Err(E::NoSuchPort);
                };
                let outlet = device_outlets(registry, &self.region, part)
                    .get(usize::from(outlet))
                    .copied()
                    .ok_or(E::NoSuchPort)?;
                let socket = device_inlets(registry, &device.kind)
                    .get(usize::from(inlet))
                    .copied()
                    .ok_or(E::NoSuchPort)?;
                free(a)?;
                free(b)?;
                require(
                    cable.inlet == Some(socket.inlet) && outlet.takes == socket.inlet,
                    E::WrongInlet,
                )?;
                require(outlet.volts >= socket.min_volts, E::LowVoltage)?;
            }
            (LinkClass::Lines, a @ End::Coil { gear }, b @ End::Condenser { .. }) => {
                self.check_lines(registry, placed(gear)?, b)?;
                free(a)?;
                free(b)?;
            }
            (
                LinkClass::Pipe,
                a @ End::Pipe {
                    gear: from,
                    port,
                    back,
                },
                b @ End::Pipe {
                    gear: to,
                    port: other_port,
                    back: other_back,
                },
            ) => {
                // Water that leaves in one pipe comes back in the other.
                require(back == other_back, E::PipesCrossed)?;
                require(from != to, E::PortsDoNotMatch)?;
                let mut roles = Vec::new();
                for (gear, port) in [(from, port), (to, other_port)] {
                    let unit =
                        Self::water_unit(registry, placed(gear)?).ok_or(E::PortsDoNotMatch)?;
                    require(port < unit.connections, E::NoSuchPort)?;
                    roles.push(unit.role);
                }
                require(
                    super::liquid::may_be_piped(roles[0], roles[1]),
                    E::WrongWaterEnd,
                )?;
                free(a)?;
                free(b)?;
            }
            (LinkClass::Feed, End::Breaker { panel, slot }, b @ End::Input { pdu })
                if matches!(placed(pdu)?.kind, Kind::Cooler(_)) =>
            {
                let board = placed(panel)?;
                let Kind::Panel(board) = &board.kind else {
                    return Err(E::NoSuchPort);
                };
                let board = &registry.panel.get(board).ok_or(E::UnknownItem)?.spec.item;
                let id = spec.breaker.as_ref().ok_or(E::WrongBreaker)?;
                let part = &registry.breaker.get(id).ok_or(E::UnknownItem)?.spec.item;
                require(part.regions.contains(&self.region), E::WrongRegion)?;
                require(
                    self.breaker_carries(registry, placed(pdu)?, part),
                    E::WrongBreaker,
                )?;
                let end = u16::from(slot) + u16::from(part.poles);
                require(end <= u16::from(board.slots), E::NoSlot)?;
                require(
                    self.pole_spaces(registry, panel)
                        .range(slot..slot.saturating_add(part.poles))
                        .next()
                        .is_none(),
                    E::NoSlot,
                )?;
                free(b)?;
                breaker = Some(id.clone());
            }
            (LinkClass::Feed, End::Breaker { panel, slot }, b @ End::Input { pdu }) => {
                let board = placed(panel)?;
                let strip = placed(pdu)?;
                let (Kind::Panel(board), Kind::Pdu(strip)) = (&board.kind, &strip.kind) else {
                    return Err(E::NoSuchPort);
                };
                let board = &registry.panel.get(board).ok_or(E::UnknownItem)?.spec.item;
                let strip = &registry.pdu.get(strip).ok_or(E::UnknownItem)?.spec.item;
                let id = spec.breaker.as_ref().ok_or(E::WrongBreaker)?;
                let part = &registry.breaker.get(id).ok_or(E::UnknownItem)?.spec.item;
                require(part.regions.contains(&self.region), E::WrongRegion)?;
                require(
                    part.poles == strip.poles && part.amps <= strip.amps,
                    E::WrongBreaker,
                )?;
                let end = u16::from(slot) + u16::from(part.poles);
                require(end <= u16::from(board.slots), E::NoSlot)?;
                require(
                    self.pole_spaces(registry, panel)
                        .range(slot..slot.saturating_add(part.poles))
                        .next()
                        .is_none(),
                    E::NoSlot,
                )?;
                free(b)?;
                breaker = Some(id.clone());
            }
            (LinkClass::Feeder, a, b @ End::PowerIn { gear, input }) => {
                self.check_feeder(registry, campus, a, gear, input)?;
                free(b)?;
            }
            _ => return Err(E::PortsDoNotMatch),
        }

        // What the ports and the cable allow, before the distance is known.
        let mut port_speeds = None;
        if class == LinkClass::Data {
            let port = |end| self.port_at(registry, campus, end).ok_or(E::NoSuchPort);
            let (a, b) = (port(spec.a)?, port(spec.b)?);
            port_speeds = Some(a.speed_mbps.min(b.speed_mbps));
            // Copper plugs into its own sockets, and into a cage only through a
            // module. Fiber needs a module at each end.
            match cable.medium {
                Medium::Copper => {
                    let cages: Vec<super::DevicePort> = [a, b]
                        .into_iter()
                        .filter(|p| p.port != PortType::Rj45)
                        .collect();
                    require(
                        cages.is_empty() || !spec.modules.is_empty(),
                        E::PortsDoNotMatch,
                    )?;
                    require(spec.modules.len() == cages.len(), E::NeedsModules)?;
                    for (id, port) in spec.modules.iter().zip(cages) {
                        let module = module_of(registry, id)?;
                        require(module_fits(module, port), E::ModuleDoesNotFit)?;
                        require(module.fiber == Medium::Copper, E::ModuleMismatch)?;
                        port_speeds = port_speeds.map(|s: u32| s.min(module.speed_mbps));
                    }
                }
                Medium::Dac => {
                    require(spec.modules.is_empty(), E::ModuleDoesNotFit)?;
                    let (shape, speed) = (cable.port, cable.speed_mbps.unwrap_or(0));
                    let fits = |p: super::DevicePort| {
                        shape.is_some_and(|s| cage_fits(s, p.port)) && speed <= p.speed_mbps
                    };
                    require(fits(a) && fits(b), E::PortsDoNotMatch)?;
                }
                _ => {
                    require(
                        a.port != PortType::Rj45 && b.port != PortType::Rj45,
                        E::PortsDoNotMatch,
                    )?;
                    require(spec.modules.len() == 2, E::NeedsModules)?;
                    let mut speeds = [0; 2];
                    for (i, (id, port)) in spec.modules.iter().zip([a, b]).enumerate() {
                        let module = module_of(registry, id)?;
                        require(module_fits(module, port), E::ModuleDoesNotFit)?;
                        require(module.fiber == cable.medium, E::ModuleMismatch)?;
                        speeds[i] = module.speed_mbps;
                    }
                    require(speeds[0] == speeds[1], E::ModuleMismatch)?;
                }
            }
        } else {
            require(spec.modules.is_empty(), E::ModuleDoesNotFit)?;
        }

        let (needed_dm, route, mount) = self.run_of(registry, campus, &spec, class)?;
        let length_m = cable
            .lengths_m
            .iter()
            .copied()
            .find(|&m| u32::from(m) * 10 >= needed_dm)
            .ok_or(E::NoCableLength)?;
        match cable.medium {
            Medium::Copper => {
                let speed = port_speeds.unwrap_or(0);
                let reaches = cable
                    .reach
                    .iter()
                    .any(|r| r.speed_mbps <= speed && length_m <= r.metres);
                require(reaches, E::TooFar)?;
            }
            Medium::Multimode | Medium::Singlemode => {
                let reaches = spec.modules.iter().all(|id| {
                    registry
                        .transceiver
                        .get(id)
                        .is_some_and(|t| u32::from(length_m) <= t.spec.item.reach_m)
                });
                require(reaches, E::TooFar)?;
            }
            Medium::Dac
            | Medium::Cord
            | Medium::Feed
            | Medium::Feeder
            | Medium::Refrigerant
            | Medium::Pipe => {}
        }
        Ok(Link {
            a: spec.a,
            b: spec.b,
            cable: spec.cable,
            length_m,
            modules: spec.modules,
            breaker,
            route,
            mount,
            has_parts: false,
            installed: false,
            on: true,
            trip: Trip::default(),
            fault: None,
            checked: None,
            pause: 0,
            group: None,
            trunk: None,
        })
    }

    /// Whether a feeder may join a source to an input. Each kind of thing
    /// feeds only what comes after it, so no loop can form.
    fn check_feeder(
        &self,
        registry: &Registry,
        campus: &Campus,
        source: End,
        gear: u32,
        input: u8,
    ) -> Result<(), E> {
        // What a place in the chain is, and how far along it comes.
        let role = |id: u32| {
            let item = self.item(id).ok_or(E::NoSuchGear)?;
            require(item.place != Place::Store, E::NotMounted)?;
            match &item.kind {
                Kind::Panel(_) => Ok(None),
                _ => Self::unit_of(registry, item)
                    .map(|u| Some(u.role))
                    .ok_or(E::NoSuchPort),
            }
        };
        let target = role(gear)?;
        let inputs = match target {
            None | Some(UnitRole::Transformer) => 1,
            Some(UnitRole::TransferSwitch | UnitRole::Ups) => 2,
            _ => 0,
        };
        require(input < inputs, E::NoSuchPort)?;
        let rank = |role: Option<UnitRole>| match role {
            Some(UnitRole::Transformer) => 0,
            Some(UnitRole::TransferSwitch) => 1,
            Some(UnitRole::Ups) => 2,
            _ => 3,
        };
        let batteries = target == Some(UnitRole::Ups) && input == 1;
        match source {
            End::Utility { hookup } => {
                let line = campus.hookup(hookup).ok_or(E::NoSuchPort)?;
                require(line.service() == Service::Power, E::PortsDoNotMatch)?;
                require(!batteries, E::PortsDoNotMatch)?;
                let medium_voltage = registry
                    .utility_plan
                    .get(&line.subscription().plan)
                    .is_some_and(|p| p.spec.needs_transformer);
                require(
                    !medium_voltage || target == Some(UnitRole::Transformer),
                    E::NeedsTransformer,
                )
            }
            End::PowerOut { gear: from } => {
                require(from != gear, E::PortsDoNotMatch)?;
                match role(from)? {
                    Some(UnitRole::BatteryCabinet) => {
                        require(batteries, E::PortsDoNotMatch)?;
                        require(self.port_free(source), E::PortTaken)
                    }
                    Some(UnitRole::Generator) => {
                        require(target == Some(UnitRole::TransferSwitch), E::PortsDoNotMatch)
                    }
                    Some(
                        from @ (UnitRole::Transformer | UnitRole::TransferSwitch | UnitRole::Ups),
                    ) => require(
                        !batteries && rank(Some(from)) < rank(target),
                        E::PortsDoNotMatch,
                    ),
                    _ => Err(E::PortsDoNotMatch),
                }
            }
            _ => Err(E::PortsDoNotMatch),
        }
    }

    /// The free pole spaces for a breaker that leave a panel's phases most
    /// even, going by what the breakers on each are rated for.
    pub fn balanced_slot(&self, registry: &Registry, panel: u32, poles: u8) -> Option<u8> {
        let Kind::Panel(part) = &self.item(panel)?.kind else {
            return None;
        };
        let slots = registry.panel.get(part)?.spec.item.slots;
        let mut rated = [0u32; 3];
        for link in self.links.values() {
            let End::Breaker { panel: p, slot } = link.a else {
                continue;
            };
            let breaker = link.breaker.as_ref().and_then(|b| registry.breaker.get(b));
            if let Some(b) = breaker.filter(|_| p == panel) {
                for pole in 0..b.spec.item.poles {
                    let phase = (usize::from(slot) + usize::from(pole)) % 3;
                    rated[phase] += u32::from(b.spec.item.amps);
                }
            }
        }
        let taken = self.pole_spaces(registry, panel);
        (0..slots)
            .filter(|&s| u16::from(s) + u16::from(poles) <= u16::from(slots))
            .filter(|&s| (s..s + poles).all(|space| !taken.contains_key(&space)))
            .min_by_key(|&s| {
                let mut after = rated;
                for pole in 0..poles {
                    after[usize::from(s + pole) % 3] += 1000;
                }
                // The least laden phases take it, and the first such places.
                let most = (0..poles)
                    .map(|pole| rated[usize::from(s + pole) % 3])
                    .max();
                (most, after.into_iter().max(), s)
            })
    }

    /// Moves a circuit's breaker to other pole spaces of its panel, which
    /// interrupts it briefly.
    pub(crate) fn move_circuit(&mut self, registry: &Registry, id: u32, slot: u8) -> Result<(), E> {
        let link = self.links.get(&id).ok_or(E::UnknownLink)?;
        let End::Breaker { panel, slot: from } = link.a else {
            return Err(E::UnknownLink);
        };
        require(slot != from, E::NothingToDo)?;
        let poles = link
            .breaker
            .as_ref()
            .and_then(|b| registry.breaker.get(b))
            .map_or(1, |b| b.spec.item.poles);
        let slots = match self.item(panel).map(|g| &g.kind) {
            Some(Kind::Panel(part)) => registry.panel.get(part).map_or(0, |p| p.spec.item.slots),
            _ => return Err(E::NoSuchGear),
        };
        let end = u16::from(slot) + u16::from(poles);
        require(end <= u16::from(slots), E::NoSlot)?;
        let taken = self.pole_spaces(registry, panel);
        require(
            taken
                .range(slot..slot.saturating_add(poles))
                .all(|(_, &by)| by == id),
            E::NoSlot,
        )?;
        if let Some(link) = self.links.get_mut(&id) {
            link.a = End::Breaker { panel, slot };
            if link.installed {
                link.pause = super::SWAP_PAUSE_MINUTES;
            }
        }
        Ok(())
    }

    /// The pole spaces of a panel that have a breaker in them, and whose.
    pub fn pole_spaces(&self, registry: &Registry, panel: u32) -> BTreeMap<u8, u32> {
        let mut taken = BTreeMap::new();
        for (&id, link) in &self.links {
            if let End::Breaker { panel: p, slot } = link.a
                && p == panel
            {
                let poles = link
                    .breaker
                    .as_ref()
                    .and_then(|b| registry.breaker.get(b))
                    .map_or(1, |b| b.spec.item.poles);
                for space in slot..slot.saturating_add(poles) {
                    taken.insert(space, id);
                }
            }
        }
        taken
    }

    /// Where a cable would go, and how much of it that takes.
    #[allow(clippy::type_complexity)]
    fn run_of(
        &self,
        registry: &Registry,
        campus: &Campus,
        spec: &LinkSpec,
        class: LinkClass,
    ) -> Result<(u32, Vec<Tile>, Option<opendc_data::defs::TrayMount>), E> {
        let racks = [spec.a, spec.b].map(|e| e.gear().and_then(|g| self.rack_of(g)));
        if racks[0].is_some() && racks[0] == racks[1] && spec.via.is_empty() {
            let unit = |end: End| {
                end.gear()
                    .and_then(|g| self.item(g))
                    .and_then(|g| match g.place {
                        Place::Rack { unit, .. } => Some(unit),
                        _ => None,
                    })
            };
            // A side strip runs the height of the rack, so is never far off.
            let apart = match (unit(spec.a), unit(spec.b)) {
                (Some(a), Some(b)) => u32::from(a.abs_diff(b)),
                _ => 0,
            };
            let mm = apart * UNIT_MM + RACK_SLACK_MM;
            return Ok((mm.div_ceil(100), Vec::new(), None));
        }
        let tile = |end: End| match end {
            End::Uplink { hookup, .. } | End::Utility { hookup } => campus.indoor_end(hookup),
            _ => end.gear().and_then(|g| self.tile_of(g)),
        };
        let from = tile(spec.a).ok_or(E::NoSuchPort)?;
        let to = tile(spec.b).ok_or(E::NoSuchPort)?;
        if class == LinkClass::Feeder {
            // To or from the yard, and below the expert level indoors too, a
            // feeder goes whatever way is shortest, in buried conduit.
            let indoors = [from, to].iter().all(|&t| campus.floor(t).is_some());
            if !(indoors && self.feeders_on_trays) {
                let tiles = from.0.abs_diff(to.0) + from.1.abs_diff(to.1);
                return Ok((tiles * 10 + FEEDER_SLACK_DM, Vec::new(), None));
            }
        }
        if matches!(class, LinkClass::Lines | LinkClass::Pipe) {
            return self.run_of_lines(registry, campus, spec, TrayCarries::Pipe);
        }
        let to_yard = |end: End| {
            matches!(end, End::Input { .. })
                && end
                    .gear()
                    .and_then(|g| self.item(g))
                    .is_some_and(|g| matches!(g.place, Place::Yard { .. }))
        };
        if class == LinkClass::Feed && (to_yard(spec.a) || to_yard(spec.b)) {
            return self.run_of_lines(registry, campus, spec, TrayCarries::Power);
        }
        let carries = if class == LinkClass::Data {
            TrayCarries::Data
        } else {
            TrayCarries::Power
        };
        let route = self
            .route(registry, campus, carries, from, to, &spec.via)
            .map_err(|problem| match problem {
                super::RouteProblem::NoTray(_) => E::NoTray,
                super::RouteProblem::Gap(_) => E::TrayGap,
                super::RouteProblem::Full(_) => E::TrayFull,
            })?;
        Ok((route.length_dm, route.tiles, Some(route.mount)))
    }

    /// Switches a circuit's breaker, or resets one that has tripped, which
    /// also switches it on.
    pub(crate) fn set_breaker(&mut self, link: u32, on: bool) -> Result<(), E> {
        let link = self.links.get_mut(&link).ok_or(E::UnknownLink)?;
        require(link.breaker.is_some(), E::UnknownLink)?;
        require(link.on != on || link.trip.tripped, E::NothingToDo)?;
        link.on = on;
        link.trip = Trip::default();
        Ok(())
    }

    pub(crate) fn reset_main(&mut self, panel: u32) -> Result<(), E> {
        let gear = self.gear.get_mut(&panel).ok_or(E::NoSuchGear)?;
        require(gear.main.tripped, E::NothingToDo)?;
        gear.main = Trip::default();
        Ok(())
    }

    pub(crate) fn rename_rack(&mut self, id: u32, name: &str) -> Result<(), E> {
        require(name.is_empty() || valid_name(name), E::InvalidName)?;
        let gear = self.gear.get_mut(&id).ok_or(E::NoSuchGear)?;
        require(matches!(gear.kind, Kind::Rack(_)), E::NeedsRack)?;
        name.clone_into(&mut gear.name);
        Ok(())
    }

    /// Notes the arrays that a server's drives are set up as.
    pub(crate) fn set_arrays(&mut self, id: u32, arrays: Vec<ArraySetup>) -> Result<(), E> {
        let gear = self.gear.get_mut(&id).ok_or(E::NoSuchGear)?;
        let Kind::Server { design, .. } = &mut gear.kind else {
            return Err(E::NotAServer);
        };
        design.arrays = arrays;
        Ok(())
    }

    /// Starts or stops running a server or switch, or everything in a rack,
    /// flat out.
    pub(crate) fn set_load_test(&mut self, id: u32, on: bool) -> Result<(), E> {
        let gear = self.item(id).ok_or(E::NoSuchGear)?;
        let targets: Vec<u32> = match gear.kind {
            Kind::Rack(_) => self.mounted(id).map(|(id, _)| id).collect(),
            Kind::Server { .. } | Kind::Switch(_) | Kind::Chassis(_) => vec![id],
            Kind::Client(_) => return Err(E::ClientEquipment),
            Kind::Pdu(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_) => {
                return Err(E::NothingToDo);
            }
        };
        let mut changed = false;
        for target in targets {
            if let Some(gear) = self.gear.get_mut(&target)
                && matches!(
                    gear.kind,
                    Kind::Server { .. } | Kind::Switch(_) | Kind::Chassis(_)
                )
                && gear.place != Place::Store
            {
                changed |= gear.load_test != on;
                gear.load_test = on;
            }
        }
        require(changed, E::NothingToDo)
    }

    /// Whether the building still holds what is installed in it. Checked after
    /// anything changes the building.
    pub(crate) fn check_campus(&self, campus: &Campus) -> Result<(), E> {
        for gear in self.gear.values() {
            match gear.place {
                Place::Floor { tile, .. } => {
                    require(campus.floor(tile).is_some(), E::EquipmentThere)?;
                    require(campus.shelf(tile).is_none(), E::EquipmentThere)?;
                }
                Place::Wall { tile, side } => {
                    require(campus.floor(tile).is_some(), E::EquipmentThere)?;
                    let edge = side.edge_of(tile);
                    require(
                        campus.wall(edge).is_some_and(|w| !w.door),
                        E::EquipmentThere,
                    )?;
                    require(campus.hookup_at(edge).is_none(), E::EquipmentThere)?;
                }
                Place::Roof { tile, .. } => {
                    require(campus.floor(tile).is_some(), E::EquipmentThere)?;
                }
                Place::Yard { tile, .. } => {
                    require(campus.floor(tile).is_none(), E::EquipmentThere)?;
                    require(campus.may_build(tile), E::EquipmentThere)?;
                }
                _ => {}
            }
        }
        for link in self.links.values() {
            for end in [link.a, link.b] {
                if let End::Uplink { hookup, .. } | End::Utility { hookup } = end {
                    require(campus.hookup(hookup).is_some(), E::CablesThere)?;
                }
            }
            if let Some(mount) = link.mount {
                let carries = link.carries();
                for &tile in &link.route {
                    let slot = TraySlot {
                        tile,
                        mount,
                        carries,
                    };
                    require(campus.tray(slot).is_some(), E::CablesThere)?;
                }
            }
        }
        Ok(())
    }
}
