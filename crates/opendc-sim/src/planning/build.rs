//! Carrying a plan out. Its changes become ordinary commands, made when what
//! they need is there.
//!
//! What can be done is done at once. Equipment is installed as it is
//! delivered, or all of it together once everything has come. Cables that take
//! the place of others are changed over one at a time, and whatever is only
//! being taken away goes last, unless something else needs its place first.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::geom::{Rect, Tile};

use super::needs::closure;
use super::{PlanItem, Planned, SitePlan, already, is_planned};
use opendc_data::Id;

use crate::plant::NetDesign;
use crate::plant::{CableChange, End, Kind, Place, Placement};
use crate::server::{Goods, MAX_ORDER_COUNT, MAX_PART_COUNT};
use crate::{Command, CommandError as E, GameState};

/// How often, in game minutes, plans being carried out are looked at besides
/// when something is delivered.
const LOOK_EVERY: u64 = 10;

/// Whether two pieces of equipment are the same article.
fn same_article(a: &Kind, b: &Kind) -> bool {
    match (a, b) {
        (Kind::Server { design: a, .. }, Kind::Server { design: b, .. }) => a == b,
        (Kind::Chassis(a), Kind::Chassis(b)) => a == b,
        (a, b) => a == b,
    }
}

/// Gives a planned piece of equipment or connection the number that the real
/// one got.
fn renumber(plan: &mut SitePlan, from: u32, to: u32, line: bool) {
    let change = |number: &mut u32| {
        if *number == from {
            *number = to;
        }
    };
    let end = |end: &mut End| match end {
        End::Net { gear, .. }
        | End::Inlet { gear, .. }
        | End::PowerOut { gear }
        | End::PowerIn { gear, .. }
        | End::Coil { gear }
        | End::Condenser { gear, .. }
        | End::Pipe { gear, .. }
            if !line =>
        {
            change(gear);
        }
        End::Outlet { pdu, .. } | End::Input { pdu } if !line => change(pdu),
        End::Breaker { panel, .. } if !line => change(panel),
        End::Uplink { hookup, .. } | End::Utility { hookup } if line => change(hookup),
        _ => {}
    };
    for item in plan.items.values_mut() {
        match &mut item.change {
            Planned::Cable { spec, .. } => {
                end(&mut spec.a);
                end(&mut spec.b);
            }
            Planned::Join { gear, .. } if !line => change(gear),
            Planned::Rent { rack } if !line => change(rack),
            Planned::Group { cables } => {
                for (a, b) in cables {
                    end(a);
                    end(b);
                }
            }
            Planned::TreeOff { gear } | Planned::Root { gear } if !line => change(gear),
            Planned::Pair { a, b } if !line => {
                change(a);
                change(b);
            }
            Planned::New { place, .. } | Planned::Place { place, .. } if !line => {
                if let Place::Rack { rack, .. } | Place::Side { rack, .. } = place {
                    change(rack);
                }
            }
            _ => {}
        }
    }
}

impl GameState {
    /// Equipment in the store that a planned piece could be, leaving out what
    /// the plan moves and what is spoken for.
    fn stored_like(
        &self,
        plan: &SitePlan,
        kind: &Kind,
        name: &str,
        spoken_for: &BTreeSet<u32>,
    ) -> Option<u32> {
        let moved: BTreeSet<u32> = plan
            .items
            .values()
            .filter_map(|i| match i.change {
                Planned::Place { gear, .. } => Some(gear),
                _ => None,
            })
            .collect();
        let mut fits = self.plant.gear().filter(|(id, g)| {
            g.place == Place::Store
                && !moved.contains(id)
                && !spoken_for.contains(id)
                && same_article(&g.kind, kind)
        });
        let first = fits.next()?;
        if first.1.name == name {
            return Some(first.0);
        }
        Some(fits.find(|(_, g)| g.name == name).map_or(first.0, |g| g.0))
    }

    /// Orders the equipment that a plan being carried out needs and that is
    /// neither in the store nor on its way. What other plans are waiting for is
    /// theirs.
    fn order_planned_gear(&mut self, registry: &Registry, plan: &SitePlan) -> Result<(), E> {
        // What is on its way and not yet counted on.
        let mut coming: Vec<(Goods, u32)> = Vec::new();
        for line in self.shop.orders().iter().flat_map(|o| &o.lines) {
            coming.push((line.goods.clone(), line.count.into()));
        }
        let mut spoken_for = BTreeSet::new();
        let mut short: Vec<(Kind, String, Option<Id>, u32)> = Vec::new();
        let theirs = self.planning.plans.values().map(|p| (p, false));
        for (site, ours) in theirs.chain([(plan, true)]) {
            for item in site.items.values().filter(|i| i.carried) {
                let Planned::New { gear, name, os, .. } = &item.change else {
                    continue;
                };
                if let Some(stored) = self.stored_like(site, gear, name, &spoken_for) {
                    spoken_for.insert(stored);
                    continue;
                }
                let on_the_way = coming.iter_mut().find(|(goods, left)| {
                    *left > 0
                        && match (goods, &**gear) {
                            (Goods::Server(a), Kind::Server { design: b, .. }) => **a == *b,
                            (Goods::Chassis(a), Kind::Chassis(b)) => a.build == **b,
                            (
                                Goods::Part { part, .. },
                                Kind::Rack(id)
                                | Kind::Switch(id)
                                | Kind::Pdu(id)
                                | Kind::Panel(id)
                                | Kind::Unit(id)
                                | Kind::Cooler(id),
                            ) => part == id,
                            _ => false,
                        }
                });
                if let Some((_, left)) = on_the_way {
                    *left -= 1;
                    continue;
                }
                if !ours {
                    continue;
                }
                let alike = short
                    .iter_mut()
                    .find(|(k, n, o, _)| same_article(k, gear) && n == name && o == os);
                match alike {
                    Some((.., count)) => *count += 1,
                    None => short.push(((**gear).clone(), name.clone(), os.clone(), 1)),
                }
            }
        }
        for (kind, name, os, mut count) in short {
            while count > 0 {
                let (command, taken) = match &kind {
                    Kind::Server { design, .. } => {
                        let taken = count.min(MAX_ORDER_COUNT.into());
                        let command = Command::OrderServers {
                            name: name.clone(),
                            design: design.clone(),
                            count: u8::try_from(taken).unwrap_or(MAX_ORDER_COUNT),
                        };
                        (command, taken)
                    }
                    Kind::Rack(id)
                    | Kind::Switch(id)
                    | Kind::Pdu(id)
                    | Kind::Panel(id)
                    | Kind::Unit(id)
                    | Kind::Cooler(id) => {
                        let taken = count.min(MAX_PART_COUNT.into());
                        let command = Command::OrderParts {
                            part: id.clone(),
                            length_m: 0,
                            count: u16::try_from(taken).unwrap_or(MAX_PART_COUNT),
                        };
                        (command, taken)
                    }
                    Kind::Chassis(build) => {
                        let taken = count.min(MAX_ORDER_COUNT.into());
                        let command = Command::OrderChassis {
                            design: Box::new(NetDesign {
                                build: build.as_ref().clone(),
                                os: os.clone(),
                            }),
                            count: u8::try_from(taken).unwrap_or(MAX_ORDER_COUNT),
                        };
                        (command, taken)
                    }
                    Kind::Client(_) => return Err(E::ClientEquipment),
                };
                self.carry(registry, &command)?;
                count -= taken;
            }
        }
        Ok(())
    }

    /// The game once these changes of a plan have been ordered carried out:
    /// what is missing ordered and what can be done at once done. Money is
    /// taken from the copy without regard to whether there is enough, so that
    /// the difference is what it all comes to.
    pub(super) fn carried_out(
        &self,
        registry: &Registry,
        id: u32,
        chosen: &BTreeSet<u32>,
        together: bool,
    ) -> Result<GameState, E> {
        let mut after = self.clone();
        let unlimited = after.company.unlimited;
        after.company.unlimited = true;
        let mut plan = after.planning.plans.remove(&id).ok_or(E::UnknownSitePlan)?;
        plan.together = together;
        for (number, item) in &mut plan.items {
            item.carried |= chosen.contains(number);
        }
        after.order_planned_gear(registry, &plan)?;

        // Cables for everything that is being carried out, in this plan and in
        // others.
        let mut cables = BTreeMap::new();
        let others = after.planning.plans.values();
        for site in others.chain([&plan]) {
            if !site.is_being_carried_out() {
                continue;
            }
            let world = self.materialize(registry, site);
            let carried = |i: u32| site.items[&i].carried;
            for (stock, count) in after.cable_goods(site, &world, carried) {
                *cables.entry(stock).or_default() += count;
            }
        }
        let when = (after.date(), after.tick());
        let mut shop = after.shop.clone();
        let ordered = after
            .plant
            .order_ahead(registry, &after.campus, &mut shop, when, &cables)?;
        after.shop = shop;
        after.company.cash = after.company.cash.minus(ordered);

        after.build_some(registry, &mut plan);
        after.keep_plan(id, plan);
        after.company.unlimited = unlimited;
        Ok(after)
    }

    /// Puts a plan back, unless it was only made to carry something out and
    /// that is done.
    fn keep_plan(&mut self, id: u32, plan: SitePlan) {
        if !(plan.passing && plan.is_empty()) {
            self.planning.plans.insert(id, plan);
        }
    }

    /// Whether everything that is to be carried out together has been
    /// delivered.
    fn all_here(&self, registry: &Registry, plan: &SitePlan) -> bool {
        let mut spoken_for = BTreeSet::new();
        for item in plan.items.values().filter(|i| i.carried) {
            if let Planned::New { gear, name, .. } = &item.change {
                let Some(stored) = self.stored_like(plan, gear, name, &spoken_for) else {
                    return false;
                };
                spoken_for.insert(stored);
            }
        }
        let world = self.materialize(registry, plan);
        let carried = |i: u32| plan.items[&i].carried;
        self.cable_goods(plan, &world, carried)
            .into_iter()
            .all(|(stock, count)| self.plant.spare_count(&stock) >= count)
    }

    /// Does what can be done now of what a plan is having carried out.
    fn build_some(&mut self, registry: &Registry, plan: &mut SitePlan) {
        // Once equipment has been touched, there is no more waiting.
        let hold = plan.together && !self.all_here(registry, plan);
        if !hold {
            plan.together = false;
        }
        loop {
            let mut moved = false;
            let carried: Vec<u32> = plan
                .in_order()
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| plan.items[id].carried)
                .collect();
            for &id in &carried {
                let Some(item) = plan.items.get(&id) else {
                    continue;
                };
                let change = &item.change;
                let building = change.rank() <= 9;
                if change.is_removal()
                    || matches!(change, Planned::Cable { .. })
                    || (hold && !building)
                {
                    continue;
                }
                moved |= self.try_item(registry, plan, id).is_ok();
            }
            if hold {
                if !moved {
                    return;
                }
                continue;
            }
            moved |= self.change_cables(registry, plan);
            for &id in &carried {
                if matches!(
                    plan.items.get(&id).map(|i| &i.change),
                    Some(Planned::Cable { .. })
                ) {
                    moved |= self.try_item(registry, plan, id).is_ok();
                }
            }
            if !moved {
                moved = self.make_way(registry, plan);
            }
            if !moved {
                return;
            }
        }
    }

    /// Runs the new cables that take the place of old ones as one job, so that
    /// each old one stays until the technician is ready to change over.
    fn change_cables(&mut self, registry: &Registry, plan: &mut SitePlan) -> bool {
        let mut pulls: BTreeMap<u32, u32> = plan
            .items
            .iter()
            .filter_map(|(&id, i)| match i.change {
                Planned::Pull { link } if i.carried => Some((link, id)),
                _ => None,
            })
            .collect();
        let mut pairs: Vec<(CableChange, u32, u32)> = Vec::new();
        for (id, change) in plan.in_order() {
            let Planned::Cable { spec, .. } = change else {
                continue;
            };
            if !plan.items[&id].carried {
                continue;
            }
            let old = [spec.a, spec.b].into_iter().find_map(|end| {
                let (old, _) = self.plant.link_at(end)?;
                pulls.contains_key(&old).then_some(old)
            });
            if let Some(old) = old
                && let Some(pull) = pulls.remove(&old)
            {
                let change = CableChange {
                    link: (**spec).clone(),
                    replaces: Some(old),
                };
                pairs.push((change, id, pull));
            }
        }
        if pairs.is_empty() {
            return false;
        }
        let changes = pairs.iter().map(|p| p.0.clone()).collect();
        if self.carry(registry, &Command::Recable { changes }).is_ok() {
            for (_, cable, pull) in pairs {
                plan.items.remove(&cable);
                plan.items.remove(&pull);
            }
            return true;
        }
        // Whatever can be changed over by itself is.
        let mut moved = false;
        for (change, cable, pull) in pairs {
            let changes = vec![change];
            if self.carry(registry, &Command::Recable { changes }).is_ok() {
                plan.items.remove(&cable);
                plan.items.remove(&pull);
                moved = true;
            }
        }
        moved
    }

    /// Takes away what something else is waiting to have gone, but only if the
    /// other can then be done. Once nothing else is left, takes away the rest.
    fn make_way(&mut self, registry: &Registry, plan: &mut SitePlan) -> bool {
        let carried = |plan: &SitePlan, removal: bool| -> Vec<u32> {
            plan.in_order()
                .into_iter()
                .filter(|(id, c)| plan.items[id].carried && c.is_removal() == removal)
                .map(|(id, _)| id)
                .collect()
        };
        let removals = carried(plan, true);
        if removals.is_empty() {
            return false;
        }
        let waiting = carried(plan, false);
        if waiting.is_empty() {
            let mut moved = false;
            for id in removals {
                moved |= self.try_item(registry, plan, id).is_ok();
            }
            return moved;
        }
        let world = self.materialize(registry, plan);
        let requires = self.plan_requires(registry, plan, &world);
        for id in waiting {
            let needed = closure(&requires, vec![id]);
            let first: Vec<u32> = removals
                .iter()
                .copied()
                .filter(|r| needed.contains(r))
                .collect();
            if first.is_empty() {
                continue;
            }
            // New equipment has to be in already: what is about to be taken
            // out is not what is to replace it.
            if let Planned::New { gear, name, .. } = &plan.items[&id].change
                && self
                    .stored_like(plan, gear, name, &BTreeSet::new())
                    .is_none()
            {
                continue;
            }
            let (mut game, mut trial) = (self.clone(), plan.clone());
            for removal in first {
                // One that cannot be made shows when the other is tried.
                let _ = game.try_item(registry, &mut trial, removal);
            }
            if game.try_item(registry, &mut trial, id).is_ok() {
                (*self, *plan) = (game, trial);
                return true;
            }
        }
        false
    }

    /// Makes one change to the real site, if it can be made now, and takes it
    /// off the plan.
    fn try_item(&mut self, registry: &Registry, plan: &mut SitePlan, id: u32) -> Result<(), E> {
        let Some(PlanItem { change, .. }) = plan.items.get(&id).cloned() else {
            return Ok(());
        };
        let one = |(x, y): Tile| Rect::new(x, y, 1, 1);
        let command = match &change {
            &Planned::Land { tile } => Command::BuyLand { area: one(tile) },
            Planned::Floor { tile, kind } => match kind {
                Some(kind) => Command::LayFloor {
                    area: one(*tile),
                    kind: kind.clone(),
                },
                None => Command::RemoveFloor { area: one(*tile) },
            },
            Planned::Wall { edge, kind } => match kind {
                Some(kind) => Command::BuildWalls {
                    edges: vec![*edge],
                    kind: kind.clone(),
                },
                None => Command::RemoveWalls { edges: vec![*edge] },
            },
            Planned::Tray { slot, kind } => match kind {
                Some(kind) => Command::LayTrays {
                    tiles: vec![slot.tile],
                    kind: kind.clone(),
                },
                None => Command::RemoveTrays {
                    tiles: vec![slot.tile],
                    mount: slot.mount,
                    carries: slot.carries,
                },
            },
            Planned::Shelf {
                tile,
                kind,
                along_y,
            } => match kind {
                Some(kind) => Command::LayShelving {
                    tiles: vec![*tile],
                    kind: kind.clone(),
                    along_y: *along_y,
                },
                None => Command::RemoveShelving { tiles: vec![*tile] },
            },
            Planned::NewLine {
                made,
                plan: line,
                edge,
                express,
            } => {
                let command = Command::OrderHookup {
                    plan: line.clone(),
                    edge: *edge,
                    express: *express,
                };
                let there = self
                    .campus
                    .hookup_at(*edge)
                    .filter(|(_, h)| h.subscription().plan == *line)
                    .map(|(number, _)| number);
                let real = match there {
                    Some(real) => real,
                    None => {
                        let next = self.campus.next_hookup();
                        self.carry(registry, &command)?;
                        next
                    }
                };
                plan.items.remove(&id);
                renumber(plan, *made, real, true);
                return Ok(());
            }
            &Planned::MoveLine { hookup, edge } => Command::MoveHookup { hookup, edge },
            Planned::ChangeLine {
                hookup,
                plan: line,
                express,
            } => Command::ChangeHookup {
                hookup: *hookup,
                plan: line.clone(),
                express: *express,
            },
            &Planned::DropLine { hookup } => Command::RemoveHookup { hookup },
            Planned::New {
                gear,
                place: Place::Store,
                ..
            } => return self.take_into_store(plan, gear),
            Planned::New {
                made,
                gear,
                name,
                place,
                ..
            } => {
                let stored = self
                    .stored_like(plan, gear, name, &BTreeSet::new())
                    .ok_or(E::NotInStore)?;
                if let Place::Rack { rack, .. } | Place::Side { rack, .. } = place
                    && is_planned(*rack)
                {
                    return Err(E::NoSuchGear);
                }
                let items = vec![Placement {
                    gear: stored,
                    place: *place,
                }];
                self.carry(registry, &Command::Install { items })?;
                plan.items.remove(&id);
                renumber(plan, *made, stored, false);
                return Ok(());
            }
            &Planned::Place { gear, place } => {
                let now = self.plant.item(gear).map(|g| g.place);
                match (now, place) {
                    (None, _) => {
                        plan.items.remove(&id);
                        return Ok(());
                    }
                    (Some(now), place) if now == place => {
                        plan.items.remove(&id);
                        return Ok(());
                    }
                    (_, Place::Store) => Command::Remove { gear: vec![gear] },
                    (Some(Place::Store), place) => Command::Install {
                        items: vec![Placement { gear, place }],
                    },
                    (_, place) => Command::Move { gear, place },
                }
            }
            Planned::Cable { spec, .. } => {
                let there = self.plant.link_at(spec.b).map(|(_, l)| l);
                if there.is_some_and(|l| (l.a, l.b, &l.cable) == (spec.a, spec.b, &spec.cable)) {
                    plan.items.remove(&id);
                    return Ok(());
                }
                Command::Connect {
                    links: vec![(**spec).clone()],
                }
            }
            &Planned::Pull { link } => {
                if self.plant.link(link).is_none() {
                    plan.items.remove(&id);
                    return Ok(());
                }
                Command::Disconnect { links: vec![link] }
            }
            &Planned::Slot { link, slot } => Command::MoveCircuit { link, slot },
            &Planned::Join { gear, pool } => {
                if is_planned(gear) {
                    return Err(E::NoSuchGear);
                }
                Command::AssignServer {
                    gear,
                    pool: Some(pool),
                }
            }
            &Planned::Rent { rack } => {
                let to_come = plan.items.values().any(|i| {
                    matches!(i.change, Planned::New { place, .. } | Planned::Place { place, .. }
                        if matches!(place, Place::Rack { rack: r, .. } | Place::Side { rack: r, .. } if r == rack))
                });
                if is_planned(rack) || to_come {
                    return Err(E::NoSuchGear);
                }
                Command::SetColoRack { rack, on: true }
            }
            Planned::Group { cables } => {
                let planned = cables
                    .iter()
                    .flat_map(|(a, b)| [a.gear(), b.gear()])
                    .flatten()
                    .any(is_planned);
                let links: Option<Vec<u32>> = cables
                    .iter()
                    .map(|&c| super::link_between(&self.plant, c))
                    .collect();
                match links {
                    Some(links) if !planned => Command::GroupCables { links },
                    _ => return Err(E::UnknownLink),
                }
            }
            &Planned::TreeOff { gear } | &Planned::Root { gear } if is_planned(gear) => {
                return Err(E::NoSuchGear);
            }
            &Planned::TreeOff { gear } => Command::SetSpanningTree { gear, on: false },
            &Planned::Root { gear } => Command::SetRootSwitch { gear, root: true },
            &Planned::Pair { a, b } => {
                if is_planned(a) || is_planned(b) {
                    return Err(E::NoSuchGear);
                }
                Command::PairDevices { a, b }
            }
            &Planned::BackupHour { hour } => Command::SetBackupHour { hour },
        };
        match self.carry(registry, &command) {
            Err(error) if !already(&change, error) => Err(error),
            _ => {
                plan.items.remove(&id);
                Ok(())
            }
        }
    }

    /// Equipment that is only to be had is done with once all of its kind
    /// that the plan wants has come, so that no one piece counts twice. Pieces
    /// that are to be installed are served first.
    fn take_into_store(&self, plan: &mut SitePlan, kind: &Kind) -> Result<(), E> {
        let mut wanted = Vec::new();
        for (&id, item) in &plan.items {
            if let Planned::New {
                gear, name, place, ..
            } = &item.change
                && item.carried
                && same_article(gear, kind)
            {
                if *place != Place::Store {
                    return Err(E::NotInStore);
                }
                wanted.push((id, name.clone()));
            }
        }
        let mut spoken_for = BTreeSet::new();
        for (_, name) in &wanted {
            let stored = self.stored_like(plan, kind, name, &spoken_for);
            spoken_for.insert(stored.ok_or(E::NotInStore)?);
        }
        for (id, _) in wanted {
            plan.items.remove(&id);
        }
        Ok(())
    }

    /// Goes on with the plans being carried out, as far as there is money for
    /// them.
    pub(crate) fn step_plans(&mut self, registry: &Registry, delivered: bool) {
        if !delivered && !self.tick().is_multiple_of(LOOK_EVERY) {
            return;
        }
        let busy: Vec<u32> = self
            .plans()
            .filter(|(_, p)| p.is_being_carried_out())
            .map(|(id, _)| id)
            .collect();
        for id in busy {
            if let Some(mut plan) = self.planning.plans.remove(&id) {
                self.build_some(registry, &mut plan);
                self.keep_plan(id, plan);
            }
        }
    }

    /// Why changes that are being carried out cannot be made as things stand.
    /// One that is not among them is only waiting its turn.
    pub fn plan_waits(&self, registry: &Registry, id: u32) -> BTreeMap<u32, E> {
        let Some(plan) = self.plan(id) else {
            return BTreeMap::new();
        };
        plan.items()
            .filter(|(_, i)| i.carried)
            .filter_map(|(item, _)| {
                let (mut game, mut trial) = (self.clone(), plan.clone());
                let error = game.try_item(registry, &mut trial, item).err()?;
                Some((item, error))
            })
            .collect()
    }

    pub(crate) fn carry_out(
        &self,
        registry: &Registry,
        id: u32,
        items: &[u32],
        together: bool,
    ) -> Result<GameState, E> {
        let plan = self.plan(id).ok_or(E::UnknownSitePlan)?;
        let world = self.materialize(registry, plan);
        let chosen = self.choose(registry, plan, &world, items);
        if let Some(error) = chosen.error {
            return Err(error);
        }
        self.carried_out(registry, id, &chosen.usable, together)
    }
}
