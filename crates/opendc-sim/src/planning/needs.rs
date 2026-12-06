//! What has to be done before what, what is locked, and what a plan is short
//! of.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::geom::{Edge, Tile};
use opendc_data::{Id, Registry};

use super::{Planned, PlannedWorld, SitePlan, Subject};
use crate::plant::{End, Kind, Place, Stock, link_goods};
use crate::{Command, CommandError as E, GameState, Money};

/// Why a change cannot be carried out yet, though it can be planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Suppliers want this reputation first.
    Reputation(u32),
    /// A project of the lab has to be done before suppliers sell it.
    Research,
    /// The land is not owned, and the plan does not buy it.
    Land,
}

impl Lock {
    pub fn error(self) -> E {
        match self {
            Self::Reputation(_) => E::NeedsReputation,
            Self::Research => E::NeedsResearch,
            Self::Land => E::NotYourLand,
        }
    }
}

/// What carrying a plan out, or a part of it, would take.
#[derive(Clone, Debug, Default)]
pub struct PlanReview {
    /// The changes asked about, and all those that they need.
    pub chosen: BTreeSet<u32>,
    /// Those that would be carried out: not locked or blocked, and needing
    /// nothing that is.
    pub usable: BTreeSet<u32>,
    pub locked: BTreeMap<u32, Lock>,
    /// Changes that cannot be made as the site stands.
    pub blocked: BTreeMap<u32, E>,
    /// Equipment that has to be ordered: what it is and how many.
    pub gear_to_order: Vec<(String, u32)>,
    /// Cables, modules and breakers that have to be ordered.
    pub parts_to_order: Vec<(Stock, u32)>,
    /// What it comes to, spent at once. Negative for more refunds than costs.
    pub cost: Money,
    /// Why it cannot be carried out at all, if it cannot.
    pub error: Option<E>,
}

/// The tiles an edge lies between.
fn sides(edge: Edge) -> [Tile; 2] {
    edge.tiles()
}

impl GameState {
    /// What each change of a plan cannot be made without.
    pub(super) fn plan_requires(
        &self,
        registry: &Registry,
        plan: &SitePlan,
        world: &PlannedWorld,
    ) -> BTreeMap<u32, BTreeSet<u32>> {
        let about: BTreeMap<Subject, u32> = plan
            .items
            .iter()
            .map(|(&id, i)| (i.change.subject(), id))
            .collect();
        // The change that puts something up, if the plan has one.
        let adds = |subject: Subject| {
            let id = *about.get(&subject)?;
            (!plan.items[&id].change.is_removal()).then_some(id)
        };
        // The change that takes something away or moves it, if there is one.
        let goes = |subject: Subject| about.get(&subject).copied();
        let shadow = &world.game;
        let mut all = BTreeMap::new();
        for (&id, item) in &plan.items {
            let mut needs: Vec<Option<u32>> = Vec::new();
            let land = |needs: &mut Vec<Option<u32>>, tile: Tile| {
                needs.push(adds(Subject::Land(tile)));
            };
            let spot = |needs: &mut Vec<Option<u32>>, gear: u32, place: Place| {
                match place {
                    Place::Floor { tile, .. } => {
                        needs.push(adds(Subject::Floor(tile)));
                        if self.campus.shelf(tile).is_some() {
                            needs.push(goes(Subject::Shelf(tile)));
                        }
                    }
                    Place::Roof { tile, .. } => needs.push(adds(Subject::Floor(tile))),
                    Place::Wall { tile, side } => {
                        needs.push(adds(Subject::Floor(tile)));
                        needs.push(adds(Subject::Wall(side.edge_of(tile))));
                    }
                    Place::Yard { tile, .. } => {
                        land(needs, tile);
                        if self.campus.floor(tile).is_some() {
                            needs.push(goes(Subject::Floor(tile)));
                        }
                    }
                    Place::Rack { rack, .. } | Place::Side { rack, .. } => {
                        needs.push(adds(Subject::Gear(rack)));
                    }
                    Place::Store => {}
                }
                // Whatever stands where it is to go has to leave first.
                for (other, there) in self.plant.gear() {
                    if other != gear
                        && self.in_the_way(registry, shadow, gear, place, there.place, other)
                    {
                        needs.push(goes(Subject::Gear(other)));
                    }
                }
            };
            match &item.change {
                Planned::Land { .. } | Planned::ChangeLine { .. } => {}
                Planned::Floor {
                    tile,
                    kind: Some(_),
                } => land(&mut needs, *tile),
                &Planned::Floor { tile, kind: None } => {
                    for (other, there) in self.plant.gear() {
                        if matches!(
                            there.place,
                            Place::Floor { tile: t, .. }
                                | Place::Wall { tile: t, .. }
                                | Place::Roof { tile: t, .. } if t == tile
                        ) {
                            needs.push(goes(Subject::Gear(other)));
                        }
                    }
                    for (slot, _) in self.campus.trays().filter(|(s, _)| s.tile == tile) {
                        needs.push(goes(Subject::Tray(slot)));
                    }
                    if self.campus.shelf(tile).is_some() {
                        needs.push(goes(Subject::Shelf(tile)));
                    }
                }
                &Planned::Wall {
                    edge,
                    kind: Some(_),
                } => {
                    if !sides(edge).iter().any(|&t| self.campus.owns(t)) {
                        for tile in sides(edge) {
                            land(&mut needs, tile);
                        }
                    }
                }
                &Planned::Wall { edge, kind: None } => {
                    for (other, there) in self.plant.gear() {
                        if matches!(there.place, Place::Wall { tile, side } if side.edge_of(tile) == edge)
                        {
                            needs.push(goes(Subject::Gear(other)));
                        }
                    }
                    if let Some((line, _)) = self.campus.hookup_at(edge) {
                        needs.push(goes(Subject::Line(line)));
                    }
                }
                Planned::Tray {
                    slot,
                    kind: Some(_),
                } => needs.push(adds(Subject::Floor(slot.tile))),
                &Planned::Tray { slot, kind: None } => {
                    for (link, there) in self.plant.links() {
                        if there.mount == Some(slot.mount) && there.route.contains(&slot.tile) {
                            needs.push(goes(Subject::Link(link)));
                        }
                    }
                }
                Planned::Shelf { tile, kind, .. } => {
                    if kind.is_some() {
                        needs.push(adds(Subject::Floor(*tile)));
                        for (other, there) in self.plant.gear() {
                            if matches!(there.place, Place::Floor { tile: t, .. } if t == *tile) {
                                needs.push(goes(Subject::Gear(other)));
                            }
                        }
                    }
                }
                &Planned::NewLine { edge, .. } | &Planned::MoveLine { edge, .. } => {
                    needs.push(adds(Subject::Wall(edge)));
                    for tile in sides(edge) {
                        needs.push(adds(Subject::Floor(tile)));
                        land(&mut needs, tile);
                    }
                    if let Some((there, _)) = self.campus.hookup_at(edge) {
                        needs.push(goes(Subject::Line(there)));
                    }
                }
                &Planned::DropLine { hookup } => {
                    for (link, there) in self.plant.links() {
                        let on = |end: End| matches!(end, End::Uplink { hookup: h, .. } | End::Utility { hookup: h } if h == hookup);
                        if on(there.a) || on(there.b) {
                            needs.push(goes(Subject::Link(link)));
                        }
                    }
                }
                Planned::New { made, place, .. } => spot(&mut needs, *made, *place),
                &Planned::Place { gear, place } => {
                    if place == Place::Store {
                        // A rack goes once what is in it has left.
                        for (other, there) in self.plant.gear() {
                            if matches!(there.place, Place::Rack { rack, .. } | Place::Side { rack, .. } if rack == gear)
                            {
                                needs.push(goes(Subject::Gear(other)));
                            }
                        }
                    } else {
                        spot(&mut needs, gear, place);
                    }
                }
                Planned::Cable { made, spec } => {
                    for end in [spec.a, spec.b] {
                        if let Some(gear) = end.gear() {
                            needs.push(goes(Subject::Gear(gear)));
                        }
                        if let End::Uplink { hookup, .. } | End::Utility { hookup } = end {
                            needs.push(adds(Subject::Line(hookup)));
                        }
                        if let Some((old, _)) = self.plant.link_at(end) {
                            needs.push(goes(Subject::Link(old)));
                        }
                    }
                    if let Some(link) = world.game.plant.link(*made)
                        && let Some(mount) = link.mount
                    {
                        for &tile in &link.route {
                            for (&subject, &other) in &about {
                                if let Subject::Tray(slot) = subject
                                    && slot.tile == tile
                                    && slot.mount == mount
                                    && !plan.items[&other].change.is_removal()
                                {
                                    needs.push(Some(other));
                                }
                            }
                        }
                    }
                }
                Planned::Pull { .. } => {}
                &Planned::Join { gear, .. } => needs.push(adds(Subject::Gear(gear))),
                &Planned::Rent { rack } => {
                    // Not until what is to go into it has: a client could take
                    // the space first.
                    needs.push(adds(Subject::Gear(rack)));
                    for (&other, theirs) in &plan.items {
                        if let Planned::New { place, .. } | Planned::Place { place, .. } =
                            theirs.change
                            && matches!(place, Place::Rack { rack: r, .. } | Place::Side { rack: r, .. } if r == rack)
                        {
                            needs.push(Some(other));
                        }
                    }
                }
                &Planned::Slot { link, .. } => {
                    for (other, there) in &plan.items {
                        if matches!(there.change, Planned::Pull { link: l } if l != link) {
                            needs.push(Some(*other));
                        }
                    }
                }
                Planned::Group { cables } => {
                    for &(a, b) in cables {
                        for gear in [a.gear(), b.gear()].into_iter().flatten() {
                            needs.push(adds(Subject::Gear(gear)));
                            // A group to both of a pair waits for the pair.
                            for (other, there) in &plan.items {
                                if matches!(there.change, Planned::Pair { a, b } if a == gear || b == gear)
                                {
                                    needs.push(Some(*other));
                                }
                            }
                        }
                        for (other, there) in &plan.items {
                            if let Planned::Cable { spec, .. } = &there.change
                                && ((spec.a, spec.b) == (a, b) || (spec.a, spec.b) == (b, a))
                            {
                                needs.push(Some(*other));
                            }
                        }
                    }
                }
                &Planned::TreeOff { gear } | &Planned::Root { gear } => {
                    needs.push(adds(Subject::Gear(gear)));
                }
                &Planned::Pair { a, b } => {
                    needs.push(adds(Subject::Gear(a)));
                    needs.push(adds(Subject::Gear(b)));
                    // Two switches are paired over a cable between them.
                    for (other, there) in &plan.items {
                        if let Planned::Cable { spec, .. } = &there.change {
                            let (x, y) = (spec.a.gear(), spec.b.gear());
                            if (x, y) == (Some(a), Some(b)) || (x, y) == (Some(b), Some(a)) {
                                needs.push(Some(*other));
                            }
                        }
                    }
                }
                Planned::BackupHour { .. } => {}
            }
            let needs: BTreeSet<u32> = needs.into_iter().flatten().filter(|&n| n != id).collect();
            all.insert(id, needs);
        }
        all
    }

    /// Whether equipment where it is now keeps something else from going to a
    /// place.
    fn in_the_way(
        &self,
        registry: &Registry,
        shadow: &GameState,
        coming: u32,
        place: Place,
        there: Place,
        other: u32,
    ) -> bool {
        match (place, there) {
            (
                Place::Rack { rack, unit },
                Place::Rack {
                    rack: theirs,
                    unit: from,
                },
            ) if rack == theirs => {
                let height = |game: &GameState, id: u32| {
                    game.plant
                        .item(id)
                        .map_or(1, |g| u16::from(game.plant.height_of(registry, g)))
                };
                let top = u16::from(unit) + height(shadow, coming);
                let end = u16::from(from) + height(self, other);
                u16::from(unit) < end && u16::from(from) < top
            }
            (
                Place::Side { rack, slot },
                Place::Side {
                    rack: theirs,
                    slot: taken,
                },
            ) => (rack, slot) == (theirs, taken),
            (Place::Floor { tile, .. }, Place::Floor { tile: taken, .. })
            | (Place::Yard { tile, .. }, Place::Yard { tile: taken, .. })
            | (Place::Roof { tile, .. }, Place::Roof { tile: taken, .. }) => tile == taken,
            (
                Place::Wall { tile, side },
                Place::Wall {
                    tile: taken,
                    side: on,
                },
            ) => (tile, side) == (taken, on),
            _ => false,
        }
    }

    /// What keeps each locked change from being carried out.
    pub(super) fn plan_locks(&self, registry: &Registry, plan: &SitePlan) -> BTreeMap<u32, Lock> {
        let trust = self.business.trust(registry);
        let trusted = trust.reputation;
        let bought: BTreeSet<Tile> = plan
            .items
            .values()
            .filter_map(|i| match i.change {
                Planned::Land { tile } => Some(tile),
                _ => None,
            })
            .collect();
        let missing = |t: &Tile| !self.campus.owns(*t) && !bought.contains(t);
        let wants = |part: &Id| registry.listing(part).map_or(0, |l| l.reputation);
        let mut locked = BTreeMap::new();
        for (&id, item) in &plan.items {
            let (land, parts): (bool, Vec<&Id>) = match &item.change {
                Planned::Floor {
                    tile,
                    kind: Some(_),
                } => (missing(tile), Vec::new()),
                Planned::Wall {
                    edge,
                    kind: Some(_),
                } => (sides(*edge).iter().all(missing), Vec::new()),
                Planned::New { gear, place, .. } => {
                    let land = matches!(place, Place::Yard { tile, .. } if missing(tile));
                    let parts = match &**gear {
                        Kind::Server { design, .. } => {
                            let mut parts = vec![&design.chassis, &design.board];
                            parts.extend(design.parts().iter().map(|f| &f.part));
                            parts
                        }
                        Kind::Rack(id)
                        | Kind::Switch(id)
                        | Kind::Pdu(id)
                        | Kind::Panel(id)
                        | Kind::Unit(id)
                        | Kind::Cooler(id) => vec![id],
                        Kind::Chassis(build) => build.parts().collect(),
                        Kind::Client(_) => Vec::new(),
                    };
                    (land, parts)
                }
                Planned::Place {
                    place: Place::Yard { tile, .. },
                    ..
                } => (missing(tile), Vec::new()),
                _ => (false, Vec::new()),
            };
            let needed = parts.iter().copied().map(wants).max().unwrap_or(0);
            let unresearched = parts.iter().any(|part| {
                registry
                    .listing(part)
                    .and_then(|l| l.research.as_ref())
                    .is_some_and(|r| !trust.has(registry, r))
            });
            if needed > trusted {
                locked.insert(id, Lock::Reputation(needed));
            } else if unresearched {
                locked.insert(id, Lock::Research);
            } else if land {
                locked.insert(id, Lock::Land);
            }
        }
        locked
    }

    /// Looks over carrying out some of a plan, or with none named all of it.
    pub fn review_plan(
        &self,
        registry: &Registry,
        plan: u32,
        items: &[u32],
        together: bool,
    ) -> Option<PlanReview> {
        let site = self.plan(plan)?;
        let world = self.materialize(registry, site);
        let mut review = self.choose(registry, site, &world, items);
        if review.usable.is_empty() {
            return Some(review);
        }
        let command = Command::CarryOut {
            plan,
            items: items.to_vec(),
            together,
        };
        match self.carried_out(registry, plan, &review.usable, together) {
            Ok(after) => {
                review.cost = self.company.cash.minus(after.company.cash);
                let before: BTreeSet<u32> = self.shop.orders().iter().map(|o| o.number).collect();
                let mut gear = BTreeMap::<String, u32>::new();
                let mut parts = BTreeMap::<Stock, u32>::new();
                for order in after.shop.orders() {
                    let was = self.shop.orders().iter().find(|o| o.number == order.number);
                    for line in &order.lines {
                        let had: u16 = was
                            .filter(|_| before.contains(&order.number))
                            .into_iter()
                            .flat_map(|o| &o.lines)
                            .filter(|l| l.goods == line.goods)
                            .map(|l| l.count)
                            .sum();
                        let more = u32::from(line.count.saturating_sub(had));
                        if more == 0 {
                            continue;
                        }
                        match &line.goods {
                            crate::server::Goods::Part { part, length_m } if order.supplies => {
                                let stock = Stock {
                                    part: part.clone(),
                                    length_m: *length_m,
                                };
                                *parts.entry(stock).or_default() += more;
                            }
                            _ => *gear.entry(order.name.clone()).or_default() += more,
                        }
                    }
                }
                review.gear_to_order = gear.into_iter().collect();
                review.parts_to_order = parts.into_iter().collect();
                review.error = self.quote(registry, &command).error;
            }
            Err(error) => review.error = Some(error),
        }
        Some(review)
    }

    /// Which changes would be carried out, if these were asked for.
    pub(super) fn choose(
        &self,
        registry: &Registry,
        plan: &SitePlan,
        world: &PlannedWorld,
        items: &[u32],
    ) -> PlanReview {
        let requires = self.plan_requires(registry, plan, world);
        let wanted: Vec<u32> = if items.is_empty() {
            plan.items.keys().copied().collect()
        } else {
            let there = |i: &u32| plan.items.contains_key(i);
            items.iter().copied().filter(there).collect()
        };
        let chosen = closure(&requires, wanted);
        let locked: BTreeMap<u32, Lock> = self
            .plan_locks(registry, plan)
            .into_iter()
            .filter(|(id, _)| chosen.contains(id))
            .collect();
        let blocked: BTreeMap<u32, E> = world
            .blocked
            .iter()
            .filter(|(id, _)| chosen.contains(id))
            .map(|(&id, &e)| (id, e))
            .collect();
        let usable: BTreeSet<u32> = chosen
            .iter()
            .copied()
            .filter(|&id| {
                closure(&requires, vec![id])
                    .iter()
                    .all(|i| !locked.contains_key(i) && !blocked.contains_key(i))
            })
            .collect();
        let error = if usable.is_empty() {
            Some(
                locked
                    .values()
                    .map(|l| l.error())
                    .chain(blocked.values().copied())
                    .next()
                    .unwrap_or(E::NothingToDo),
            )
        } else {
            None
        };
        PlanReview {
            chosen,
            usable,
            locked,
            blocked,
            error,
            ..PlanReview::default()
        }
    }

    /// The cables, modules and breakers that changes waiting to be carried out
    /// will use, and the rack shelves their tower cases will stand on.
    pub(super) fn cable_goods(
        &self,
        plan: &SitePlan,
        world: &PlannedWorld,
        of: impl Fn(u32) -> bool,
    ) -> BTreeMap<Stock, u32> {
        let mut goods = BTreeMap::new();
        for (&id, item) in &plan.items {
            if let Planned::Cable { made, .. } = item.change
                && of(id)
                && let Some(link) = world.game.plant.link(made)
            {
                for stock in link_goods(link) {
                    *goods.entry(stock).or_default() += 1;
                }
            }
            let gear = match item.change {
                Planned::New { made, .. } => made,
                Planned::Place { gear, .. } => gear,
                _ => continue,
            };
            let shelf = world.game.plant.item(gear).and_then(|g| g.shelf.clone());
            let has_one = self.plant.item(gear).is_some_and(|g| g.shelf.is_some());
            if let Some(part) = shelf.filter(|_| of(id) && !has_one) {
                *goods.entry(Stock { part, length_m: 0 }).or_default() += 1;
            }
        }
        goods
    }
}

/// Changes and all that they need.
pub(super) fn closure(
    requires: &BTreeMap<u32, BTreeSet<u32>>,
    mut next: Vec<u32>,
) -> BTreeSet<u32> {
    let mut found = BTreeSet::new();
    while let Some(id) = next.pop() {
        if found.insert(id) {
            next.extend(requires.get(&id).into_iter().flatten());
        }
    }
    found
}
