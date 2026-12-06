//! The land, what is built on it and its utility connections.
//!
//! Every thing remembers what was paid for it, and removing it returns exactly
//! that. Whatever came with the start cost nothing, so it returns nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use opendc_data::defs::{NetPorts, PortType, Service, Site, TrayCarries, TrayMount, UtilityPlan};
use opendc_data::geom::{Axis, Edge, Rect, Tile};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::plant::DevicePort;
use crate::{CommandError as E, Money, Rng, TICKS_PER_DAY};

mod street;
mod work;

pub use street::{BOARDING_MINUTES, Caller, FRONT_MINUTES, Street, Truck};
pub use work::{
    CREW_ARRIVAL_MINUTES, CREW_DRIVE_MINUTES, CREW_LEAVING_MINUTES, Crew, CrewPhase, Piece,
    UTILITY_WORK_MINUTES,
};

/// The most walls or trays that one command can place or remove.
pub const MAX_PIECES: usize = 1024;
/// Kinds of tree that the countryside is planted with.
pub const TREE_VARIANTS: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Land {
    /// Not yours.
    Wild,
    /// Yours from the start.
    Granted,
    Bought,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Floor {
    pub kind: Id,
    pub raised: bool,
    pub paid: Money,
    /// Minutes of work the builders still owe it. Zero once it is built.
    pub todo: u16,
    /// What stands here until this has been built.
    pub replaces: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wall {
    pub kind: Id,
    pub door: bool,
    pub paid: Money,
    pub todo: u16,
    pub replaces: Option<Id>,
}

/// A tile has room for one tray of each sort.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TraySlot {
    pub tile: Tile,
    pub mount: TrayMount,
    pub carries: TrayCarries,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tray {
    pub kind: Id,
    pub paid: Money,
    pub todo: u16,
}

/// Shelving in a store room. It holds nothing in particular: it adds room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub kind: Id,
    /// Whether it runs along y rather than along x. Old saves did not say:
    /// see `bring_up_to_date`.
    #[serde(default)]
    pub along_y: bool,
    pub paid: Money,
    pub todo: u16,
}

/// A plan that is in service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub plan: Id,
    pub service: Service,
    /// Kilowatts for power, megabits per second for internet.
    pub capacity: u32,
    pub monthly_fee: Money,
}

/// Work that a provider has been paid for but not finished.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub subscription: Subscription,
    /// The tick at which it goes into service. It waits longer if the wall it
    /// enters through has not been built.
    pub ready_tick: u64,
    /// Paid for this order, and returned if it is cancelled. Negative when
    /// moving to a cheaper plan returned money.
    pub charge: Money,
}

/// A utility connection entering the building through a wall.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hookup {
    pub edge: Edge,
    /// The tiles the trench crosses, from the wall to the last one before
    /// the street.
    pub route: Vec<Tile>,
    /// When the provider's crew last finished here and set off.
    pub finished_tick: Option<u64>,
    /// At least one of `active` and `pending` is present.
    pub active: Option<Subscription>,
    pub pending: Option<Order>,
    /// Everything paid for this connection.
    pub paid: Money,
}

impl Hookup {
    /// The plan in service, or else the one being installed.
    pub fn subscription(&self) -> &Subscription {
        match (&self.active, &self.pending) {
            (Some(active), _) => active,
            (None, Some(order)) => &order.subscription,
            (None, None) => unreachable!("a hookup always has a plan"),
        }
    }

    pub fn service(&self) -> Service {
        self.subscription().service
    }

    /// Tiles of trench between the wall and the street.
    pub fn trench(&self) -> u32 {
        self.route.len() as u32
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Campus {
    width: i32,
    height: i32,
    land_price: Money,
    land: Vec<Land>,
    roads: Vec<Rect>,
    /// Lanes beside the roads where trucks stop.
    pull_overs: Vec<Rect>,
    /// Where trucks put their people and cargo down.
    front_spot: Tile,
    /// Trees and which kind each is.
    trees: BTreeMap<Tile, u8>,
    floors: BTreeMap<Tile, Floor>,
    walls: BTreeMap<Edge, Wall>,
    trays: BTreeMap<TraySlot, Tray>,
    shelves: BTreeMap<Tile, Shelf>,
    hookups: BTreeMap<u32, Hookup>,
    next_hookup: u32,
    /// What the builders have yet to finish, first job first.
    queue: VecDeque<Piece>,
    crew: Option<Crew>,
    /// Whether the providers have cut everything off over unpaid bills.
    suspended: bool,
    /// What power and internet lines cost here, in percent of the usual.
    #[serde(default = "a_hundred")]
    power_percent: u16,
    #[serde(default = "a_hundred")]
    network_percent: u16,
    /// Connections out of order just now.
    #[serde(default)]
    down: BTreeSet<u32>,
    /// While planning, things may be planned on land that is not owned. A game
    /// that is played never has this set, and it is not saved.
    #[serde(skip)]
    anywhere: bool,
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}

fn units(amount: i64) -> Money {
    Money::from_units(amount)
}

fn times(amount: Money, count: u32) -> Money {
    Money::from_cents(amount.cents().saturating_mul(i64::from(count)))
}

fn subscription(id: &Id, plan: &UtilityPlan, percent: u16) -> Subscription {
    Subscription {
        plan: id.clone(),
        service: plan.service,
        capacity: plan.capacity,
        monthly_fee: Money::from_cents(units(plan.monthly_fee).cents() * i64::from(percent) / 100),
    }
}

const fn a_hundred() -> u16 {
    100
}

fn plan_of<'a>(registry: &'a Registry, id: &Id) -> Result<&'a UtilityPlan, E> {
    let entry = registry.utility_plan.get(id).ok_or(E::UnknownItem)?;
    Ok(&entry.spec)
}

/// What a plan charges to connect, apart from any hurry.
/// Days a line is out while its provider joins it up somewhere else.
pub const MOVE_DAYS: u16 = 1;

fn connection_fee(plan: &UtilityPlan, trench: u32) -> Money {
    units(plan.install_fee).plus(times(units(plan.trench_fee), trench))
}

/// The extra fee and the wait in days for one of a plan's two speeds.
fn speed(plan: &UtilityPlan, express: bool) -> Result<(Money, u16), E> {
    if !express {
        return Ok((Money::ZERO, plan.install_days));
    }
    match (plan.express_fee, plan.express_days) {
        (Some(fee), Some(days)) => Ok((units(fee), days)),
        _ => Err(E::NoExpress),
    }
}

fn ready_tick(now: u64, days: u16) -> u64 {
    now.saturating_add(u64::from(days) * u64::from(TICKS_PER_DAY))
}

/// The place in a pull-over lane, or failing that on a road, that is nearest
/// to the middle of the starting plot.
fn front_spot(site: &Site) -> Tile {
    let lanes = if site.pull_overs.is_empty() {
        &site.roads
    } else {
        &site.pull_overs
    };
    // In half tiles, so that the middle of the plot is a whole number.
    let plot = site.plot;
    let (x, y) = (2 * plot.x + plot.width, 2 * plot.y + plot.height);
    lanes
        .iter()
        .flat_map(|lane| lane.tiles())
        .min_by_key(|&(a, b)| ((2 * a + 1).abs_diff(x) + (2 * b + 1).abs_diff(y), b, a))
        .unwrap_or_default()
}

impl Campus {
    /// Land with nothing on it, all of it owned, as a workbench starts from.
    pub(crate) fn bare(width: i32, height: i32) -> Self {
        let tiles = (width * height) as usize;
        Self {
            width,
            height,
            land_price: Money::ZERO,
            land: vec![Land::Granted; tiles],
            roads: Vec::new(),
            pull_overs: Vec::new(),
            front_spot: (width / 2, height - 1),
            trees: BTreeMap::new(),
            floors: BTreeMap::new(),
            walls: BTreeMap::new(),
            trays: BTreeMap::new(),
            shelves: BTreeMap::new(),
            hookups: BTreeMap::new(),
            suspended: false,
            power_percent: 100,
            network_percent: 100,
            down: BTreeSet::new(),
            anywhere: true,
            next_hookup: 1,
            queue: VecDeque::new(),
            crew: None,
        }
    }

    /// Lays out a site. `rng` decides only where the trees grow.
    pub(crate) fn new(registry: &Registry, site: &Site, rng: &mut Rng) -> Self {
        let (width, height) = (i32::from(site.width), i32::from(site.height));
        let mut campus = Self {
            width,
            height,
            land_price: units(site.land_price),
            land: vec![Land::Wild; (width * height) as usize],
            roads: site.roads.clone(),
            pull_overs: site.pull_overs.clone(),
            front_spot: front_spot(site),
            trees: BTreeMap::new(),
            floors: BTreeMap::new(),
            walls: BTreeMap::new(),
            trays: BTreeMap::new(),
            shelves: BTreeMap::new(),
            hookups: BTreeMap::new(),
            suspended: false,
            power_percent: 100,
            network_percent: 100,
            down: BTreeSet::new(),
            anywhere: false,
            next_hookup: 1,
            queue: VecDeque::new(),
            crew: None,
        };
        for tile in site.plot.tiles() {
            campus.set_land(tile, Land::Granted);
        }
        for tile in Rect::new(0, 0, width, height).tiles() {
            let roll = rng.below(100);
            let variant = rng.below(TREE_VARIANTS) as u8;
            if roll < u32::from(site.tree_percent)
                && !site.plot.contains(tile)
                && !campus.is_road(tile)
            {
                campus.trees.insert(tile, variant);
            }
        }
        // The site has been checked, so its references exist.
        if let Some(building) = &site.building {
            let raised = registry
                .flooring
                .get(&building.floor)
                .is_some_and(|f| f.spec.raised);
            for tile in building.area.tiles() {
                campus.floors.insert(
                    tile,
                    Floor {
                        kind: building.floor.clone(),
                        raised,
                        paid: Money::ZERO,
                        todo: 0,
                        replaces: None,
                    },
                );
            }
            let rooms = building.rooms.iter().flat_map(|r| r.perimeter());
            let plain = building
                .area
                .perimeter()
                .chain(rooms)
                .map(|e| (e, &building.wall));
            let doors = building.doors.iter().map(|&e| (e, &building.door));
            for (edge, kind) in plain.chain(doors) {
                let door = registry.wall.get(kind).is_some_and(|w| w.spec.door);
                campus.walls.insert(
                    edge,
                    Wall {
                        kind: kind.clone(),
                        door,
                        paid: Money::ZERO,
                        todo: 0,
                        replaces: None,
                    },
                );
            }
            for hookup in &building.hookups {
                let Ok(plan) = plan_of(registry, &hookup.plan) else {
                    continue;
                };
                let edge = Edge::new(hookup.x, hookup.y, hookup.axis);
                let route = campus.trench_route(edge).unwrap_or_default();
                for tile in &route {
                    campus.trees.remove(tile);
                }
                let id = campus.next_hookup;
                campus.next_hookup += 1;
                campus.hookups.insert(
                    id,
                    Hookup {
                        edge,
                        route,
                        finished_tick: None,
                        active: Some(subscription(&hookup.plan, plan, 100)),
                        pending: None,
                        paid: Money::ZERO,
                    },
                );
            }
        }
        campus
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn contains(&self, (x, y): Tile) -> bool {
        (0..self.width).contains(&x) && (0..self.height).contains(&y)
    }

    /// Whether a tile is part of the street, which includes the pull-over
    /// lanes.
    pub fn is_road(&self, tile: Tile) -> bool {
        let mut street = self.roads.iter().chain(&self.pull_overs);
        street.any(|r| r.contains(tile))
    }

    pub fn is_pull_over(&self, tile: Tile) -> bool {
        self.pull_overs.iter().any(|r| r.contains(tile))
    }

    /// The carriageways, which through traffic uses.
    pub fn roads(&self) -> &[Rect] {
        &self.roads
    }

    pub fn pull_overs(&self) -> &[Rect] {
        &self.pull_overs
    }

    /// The street tile where trucks put their people and cargo down, in a
    /// pull-over lane if there is one.
    pub fn front_spot(&self) -> Tile {
        self.front_spot
    }

    fn index(&self, (x, y): Tile) -> Option<usize> {
        self.contains((x, y)).then(|| (y * self.width + x) as usize)
    }

    pub fn land(&self, tile: Tile) -> Land {
        self.index(tile).map_or(Land::Wild, |i| self.land[i])
    }

    fn set_land(&mut self, tile: Tile, land: Land) {
        if let Some(i) = self.index(tile) {
            self.land[i] = land;
        }
    }

    pub fn owns(&self, tile: Tile) -> bool {
        self.land(tile) != Land::Wild
    }

    /// Whether something may be built on a tile as far as its owner goes.
    pub(crate) fn may_build(&self, tile: Tile) -> bool {
        self.owns(tile) || (self.anywhere && self.contains(tile) && !self.is_road(tile))
    }

    pub(crate) fn allow_anywhere(&mut self) {
        self.anywhere = true;
    }

    /// Takes land into the company's holding, as a plan to buy it does.
    pub(crate) fn plan_land(&mut self, tile: Tile) -> Result<(), E> {
        require(self.contains(tile), E::OutsideSite)?;
        require(!self.is_road(tile), E::OnRoad)?;
        require(!self.owns(tile), E::NothingToDo)?;
        self.set_land(tile, Land::Bought);
        Ok(())
    }

    /// The number the next connection will get.
    pub(crate) fn next_hookup(&self) -> u32 {
        self.next_hookup
    }

    pub(crate) fn set_next_hookup(&mut self, next: u32) {
        self.next_hookup = next;
    }

    /// Finishes all that builders and providers have yet to do, as a plan
    /// shows things.
    pub(crate) fn finish_all(&mut self) {
        for floor in self.floors.values_mut() {
            (floor.todo, floor.replaces) = (0, None);
        }
        for wall in self.walls.values_mut() {
            (wall.todo, wall.replaces) = (0, None);
        }
        for tray in self.trays.values_mut() {
            tray.todo = 0;
        }
        for shelf in self.shelves.values_mut() {
            shelf.todo = 0;
        }
        for hookup in self.hookups.values_mut() {
            if let Some(order) = hookup.pending.take() {
                hookup.active = Some(order.subscription);
            }
        }
        self.queue.clear();
        self.crew = None;
    }

    pub fn owned_tiles(&self) -> usize {
        self.land.iter().filter(|l| **l != Land::Wild).count()
    }

    /// The company's land, row by row.
    pub fn owned(&self) -> impl Iterator<Item = Tile> {
        let width = self.width.max(1);
        let tiles = (0..).zip(&self.land);
        tiles
            .filter(|&(_, land)| *land != Land::Wild)
            .map(move |(i, _)| (i % width, i / width))
    }

    pub fn land_price(&self) -> Money {
        self.land_price
    }

    /// What the lines of a service cost here, in percent of the usual.
    pub fn fee_percent(&self, service: Service) -> u16 {
        match service {
            Service::Power => self.power_percent,
            Service::Internet => self.network_percent,
            Service::Water => 100,
        }
    }

    /// What power costs per kilowatt hour here, in percent of the usual.
    pub fn power_percent(&self) -> u16 {
        self.power_percent
    }

    /// Sets what land and the lines cost where the site is, in percent of the
    /// usual, for a site just laid out.
    pub(crate) fn set_prices(&mut self, (land, power, network): (u16, u16, u16)) {
        self.land_price = Money::from_cents(self.land_price.cents() * i64::from(land) / 100);
        self.power_percent = power;
        self.network_percent = network;
        let (power, network) = (power, network);
        for hookup in self.hookups.values_mut() {
            if let Some(line) = &mut hookup.active {
                let percent = match line.service {
                    Service::Power => power,
                    Service::Internet => network,
                    Service::Water => 100,
                };
                line.monthly_fee =
                    Money::from_cents(line.monthly_fee.cents() * i64::from(percent) / 100);
            }
        }
    }

    pub fn tree(&self, tile: Tile) -> Option<u8> {
        self.trees.get(&tile).copied()
    }

    pub fn floor(&self, tile: Tile) -> Option<&Floor> {
        self.floors.get(&tile)
    }

    /// Every tile with floor, those still being built included.
    pub fn floors(&self) -> impl Iterator<Item = (Tile, &Floor)> {
        self.floors.iter().map(|(&t, f)| (t, f))
    }

    pub fn indoor_tiles(&self) -> usize {
        self.floors.len()
    }

    pub fn wall(&self, edge: Edge) -> Option<&Wall> {
        self.walls.get(&edge)
    }

    pub fn walls(&self) -> impl Iterator<Item = (Edge, &Wall)> {
        self.walls.iter().map(|(e, w)| (*e, w))
    }

    pub fn tray(&self, slot: TraySlot) -> Option<&Tray> {
        self.trays.get(&slot)
    }

    pub fn trays(&self) -> impl Iterator<Item = (TraySlot, &Tray)> {
        self.trays.iter().map(|(s, t)| (*s, t))
    }

    pub fn shelf(&self, tile: Tile) -> Option<&Shelf> {
        self.shelves.get(&tile)
    }

    pub fn shelves(&self) -> impl Iterator<Item = (Tile, &Shelf)> {
        self.shelves.iter().map(|(t, s)| (*t, s))
    }

    /// Turns shelving the way its neighbors were when it was not kept: a row
    /// runs the way its neighbors are, and one piece alone runs along x.
    pub(crate) fn orient_old_shelving(&mut self) {
        let turned: Vec<Tile> = self
            .shelves
            .keys()
            .copied()
            .filter(|&(x, y)| {
                let beside = |dx, dy| self.shelves.contains_key(&(x + dx, y + dy));
                (beside(0, -1) || beside(0, 1)) && !(beside(-1, 0) || beside(1, 0))
            })
            .collect();
        for tile in turned {
            if let Some(shelf) = self.shelves.get_mut(&tile) {
                shelf.along_y = true;
            }
        }
    }

    /// The room that finished shelving adds to the store.
    pub fn shelf_room(&self, registry: &Registry) -> u32 {
        self.shelves
            .values()
            .filter(|s| s.todo == 0)
            .filter_map(|s| registry.shelving.get(&s.kind))
            .map(|s| u32::from(s.spec.store_units))
            .sum()
    }

    /// The ports where an internet connection is handed over: how many, and
    /// what each is. None for other connections.
    pub fn handoff(&self, registry: &Registry, hookup: u32) -> Option<(u16, DevicePort)> {
        let subscription = self.hookups.get(&hookup)?.subscription();
        if subscription.service != Service::Internet {
            return None;
        }
        let plan = registry.utility_plan.get(&subscription.plan)?;
        let ports = plan.spec.handoff.clone().unwrap_or(NetPorts {
            count: 1,
            speed_mbps: 1000,
            port: PortType::Rj45,
        });
        let port = DevicePort {
            management: false,
            speed_mbps: ports.speed_mbps,
            port: ports.port,
        };
        Some((u16::from(ports.count), port))
    }

    /// The tile just inside the wall where a connection comes in.
    pub fn indoor_end(&self, hookup: u32) -> Option<Tile> {
        let edge = self.hookups.get(&hookup)?.edge;
        edge.tiles()
            .into_iter()
            .find(|t| self.floors.contains_key(t))
    }

    pub fn hookups(&self) -> impl Iterator<Item = (u32, &Hookup)> {
        self.hookups.iter().map(|(id, h)| (*id, h))
    }

    pub fn hookup(&self, id: u32) -> Option<&Hookup> {
        self.hookups.get(&id)
    }

    pub fn hookup_at(&self, edge: Edge) -> Option<(u32, &Hookup)> {
        self.hookups().find(|(_, h)| h.edge == edge)
    }

    /// Whether the providers have cut everything off over unpaid bills.
    pub fn suspended(&self) -> bool {
        self.suspended
    }

    pub(crate) fn set_suspended(&mut self, suspended: bool) {
        self.suspended = suspended;
    }

    /// Whether a connection is out of order just now.
    pub fn line_down(&self, hookup: u32) -> bool {
        self.down.contains(&hookup)
    }

    pub(crate) fn set_down(&mut self, down: BTreeSet<u32>) {
        self.down = down;
    }

    /// The power lines delivering at the moment: each one's number, its
    /// kilowatts and whether it needs a transformer.
    pub(crate) fn live_power_lines<'a>(
        &'a self,
        registry: &'a Registry,
    ) -> impl Iterator<Item = (u32, u64, bool)> + 'a {
        let cut_off = self.suspended;
        self.hookups()
            .filter(move |&(number, _)| !cut_off && !self.line_down(number))
            .filter_map(move |(number, hookup)| {
                let active = hookup.active.as_ref()?;
                if active.service != Service::Power {
                    return None;
                }
                let medium_voltage = registry
                    .utility_plan
                    .get(&active.plan)
                    .is_some_and(|p| p.spec.needs_transformer);
                Some((number, u64::from(active.capacity), medium_voltage))
            })
    }

    /// The total capacity delivering at the moment: kilowatts or megabits per
    /// second.
    pub fn capacity(&self, service: Service) -> u64 {
        if self.suspended {
            return 0;
        }
        self.hookups
            .iter()
            .filter(|(number, _)| !self.line_down(**number))
            .filter_map(|(_, h)| h.active.as_ref())
            .filter(|s| s.service == service)
            .map(|s| u64::from(s.capacity))
            .sum()
    }

    /// The monthly fees of everything in service.
    pub fn monthly_fees(&self) -> Money {
        if self.suspended {
            return Money::ZERO;
        }
        self.hookups
            .values()
            .filter_map(|h| h.active.as_ref())
            .fold(Money::ZERO, |sum, s| sum.plus(s.monthly_fee))
    }

    /// The side of a wall that faces the weather, if it divides inside from
    /// outside and a connection can enter through it.
    fn outer_side(&self, edge: Edge) -> Option<Tile> {
        let wall = self.walls.get(&edge)?;
        let [a, b] = edge.tiles();
        let indoors = |t| self.floors.contains_key(&t);
        let outside = match (indoors(a), indoors(b)) {
            (true, false) => b,
            (false, true) => a,
            _ => return None,
        };
        (!wall.door && self.contains(outside)).then_some(outside)
    }

    /// The tiles that a trench from this wall to the nearest road would cross.
    /// It goes around buildings and walls, so it may not exist.
    pub fn trench_route(&self, edge: Edge) -> Option<Vec<Tile>> {
        let start = self.outer_side(edge)?;
        let mut came_from = BTreeMap::from([(start, start)]);
        let mut queue = VecDeque::from([start]);
        while let Some(tile) = queue.pop_front() {
            if self.is_road(tile) {
                let mut route = Vec::new();
                let mut at = tile;
                while at != start {
                    at = came_from[&at];
                    route.push(at);
                }
                route.reverse();
                return Some(route);
            }
            let (x, y) = tile;
            let steps = [
                ((x, y + 1), Edge::new(x, y + 1, Axis::X)),
                ((x + 1, y), Edge::new(x + 1, y, Axis::Y)),
                ((x, y - 1), Edge::new(x, y, Axis::X)),
                ((x - 1, y), Edge::new(x, y, Axis::Y)),
            ];
            for (next, between) in steps {
                if self.contains(next)
                    && !came_from.contains_key(&next)
                    && !self.floors.contains_key(&next)
                    && !self.walls.contains_key(&between)
                {
                    came_from.insert(next, tile);
                    queue.push_back(next);
                }
            }
        }
        None
    }

    fn check_area(&self, area: Rect) -> Result<(), E> {
        require(area.fits(self.width, self.height), E::OutsideSite)
    }

    fn check_count(&self, count: usize) -> Result<(), E> {
        require(count > 0, E::NothingToDo)?;
        require(count <= MAX_PIECES, E::TooMuchAtOnce)
    }

    fn check_hookups(&self) -> Result<(), E> {
        let sound = |h: &Hookup| self.outer_side(h.edge).is_some();
        require(self.hookups.values().all(sound), E::HookupInTheWay)
    }

    /// Returns what the purchase costs.
    pub(crate) fn buy_land(&mut self, area: Rect) -> Result<Money, E> {
        self.check_area(area)?;
        let wanted: Vec<Tile> = area.tiles().filter(|&t| !self.owns(t)).collect();
        require(!wanted.is_empty(), E::NothingToDo)?;
        require(!wanted.iter().any(|&t| self.is_road(t)), E::OnRoad)?;
        let touches = area.tiles().any(|(x, y)| {
            [(x, y), (x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
                .into_iter()
                .any(|t| self.owns(t))
        });
        require(touches, E::NotNextToYourLand)?;
        for &tile in &wanted {
            self.set_land(tile, Land::Bought);
        }
        Ok(times(self.land_price, wanted.len() as u32))
    }

    pub(crate) fn sell_land(&mut self, area: Rect) -> Result<Money, E> {
        self.check_area(area)?;
        let sold: Vec<Tile> = area
            .tiles()
            .filter(|&t| self.land(t) == Land::Bought)
            .collect();
        if sold.is_empty() {
            let granted = area.tiles().any(|t| self.owns(t));
            return Err(if granted {
                E::LandNotForSale
            } else {
                E::NothingToDo
            });
        }
        for &tile in &sold {
            require(!self.floors.contains_key(&tile), E::LandInUse)?;
            self.set_land(tile, Land::Wild);
        }
        let stranded = self
            .walls
            .keys()
            .any(|e| !e.tiles().iter().any(|&t| self.owns(t)));
        require(!stranded, E::LandInUse)?;
        require(self.is_in_one_piece(), E::WouldSplitLand)?;
        Ok(Money::ZERO.minus(times(self.land_price, sold.len() as u32)))
    }

    fn is_in_one_piece(&self) -> bool {
        let owned: Vec<Tile> = Rect::new(0, 0, self.width, self.height)
            .tiles()
            .filter(|&t| self.owns(t))
            .collect();
        let Some(&first) = owned.first() else {
            return true;
        };
        let mut seen = BTreeSet::from([first]);
        let mut queue = vec![first];
        while let Some((x, y)) = queue.pop() {
            for next in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if self.owns(next) && seen.insert(next) {
                    queue.push(next);
                }
            }
        }
        seen.len() == owned.len()
    }

    pub(crate) fn lay_floor(
        &mut self,
        registry: &Registry,
        area: Rect,
        kind: &Id,
    ) -> Result<Money, E> {
        let flooring = &registry.flooring.get(kind).ok_or(E::UnknownItem)?.spec;
        self.check_area(area)?;
        let mut cost = Money::ZERO;
        let mut changed = false;
        for tile in area.tiles() {
            require(self.may_build(tile), E::NotYourLand)?;
            let old = self.floors.get(&tile);
            if old.is_some_and(|f| f.kind == *kind) {
                continue;
            }
            let refund = old.map_or(Money::ZERO, |f| f.paid);
            // Until the work is done, what was last finished stays.
            let replaces = old.and_then(|f| match f.todo {
                0 => Some(f.kind.clone()),
                _ => f.replaces.clone(),
            });
            let todo = flooring.build_minutes;
            let price = units(flooring.price);
            cost = cost.plus(price).minus(refund);
            let underfloor = self
                .trays
                .keys()
                .any(|s| s.tile == tile && s.mount == TrayMount::Underfloor);
            require(flooring.raised || !underfloor, E::TraysInTheWay)?;
            self.floors.insert(
                tile,
                Floor {
                    kind: kind.clone(),
                    raised: flooring.raised,
                    paid: price,
                    todo,
                    replaces: replaces.filter(|_| todo > 0),
                },
            );
            self.schedule(Piece::Floor(tile), todo);
            self.trees.remove(&tile);
            changed = true;
        }
        require(changed, E::NothingToDo)?;
        self.check_hookups()?;
        Ok(cost)
    }

    pub(crate) fn remove_floor(&mut self, area: Rect) -> Result<Money, E> {
        self.check_area(area)?;
        let mut refund = Money::ZERO;
        let mut changed = false;
        for tile in area.tiles() {
            if let Some(floor) = self.floors.remove(&tile) {
                self.unschedule(Piece::Floor(tile));
                require(!self.trays.keys().any(|s| s.tile == tile), E::TraysInTheWay)?;
                require(!self.shelves.contains_key(&tile), E::ShelvingInTheWay)?;
                refund = refund.plus(floor.paid);
                changed = true;
            }
        }
        require(changed, E::NothingToDo)?;
        self.check_hookups()?;
        Ok(Money::ZERO.minus(refund))
    }

    /// Builds walls or doors, replacing any of another kind.
    pub(crate) fn build_walls(
        &mut self,
        registry: &Registry,
        edges: &[Edge],
        kind: &Id,
    ) -> Result<Money, E> {
        let spec = &registry.wall.get(kind).ok_or(E::UnknownItem)?.spec;
        self.check_count(edges.len())?;
        let mut cost = Money::ZERO;
        let mut changed = false;
        for &edge in edges {
            let tiles = edge.tiles();
            let mut sides = tiles.iter().filter(|&&t| self.contains(t));
            require(sides.clone().next().is_some(), E::OutsideSite)?;
            require(!sides.clone().any(|&t| self.is_road(t)), E::OnRoad)?;
            require(sides.any(|&t| self.may_build(t)), E::NotYourLand)?;
            let old = self.walls.get(&edge);
            if old.is_some_and(|w| w.kind == *kind) {
                continue;
            }
            let refund = old.map_or(Money::ZERO, |w| w.paid);
            let replaces = old.and_then(|w| match w.todo {
                0 => Some(w.kind.clone()),
                _ => w.replaces.clone(),
            });
            let todo = spec.build_minutes;
            let price = units(spec.price);
            cost = cost.plus(price).minus(refund);
            self.walls.insert(
                edge,
                Wall {
                    kind: kind.clone(),
                    door: spec.door,
                    paid: price,
                    todo,
                    replaces: replaces.filter(|_| todo > 0),
                },
            );
            self.schedule(Piece::Wall(edge), todo);
            changed = true;
        }
        require(changed, E::NothingToDo)?;
        self.check_hookups()?;
        Ok(cost)
    }

    pub(crate) fn remove_walls(&mut self, edges: &[Edge]) -> Result<Money, E> {
        self.check_count(edges.len())?;
        let mut refund = Money::ZERO;
        let mut changed = false;
        for edge in edges {
            if let Some(wall) = self.walls.remove(edge) {
                self.unschedule(Piece::Wall(*edge));
                refund = refund.plus(wall.paid);
                changed = true;
            }
        }
        require(changed, E::NothingToDo)?;
        self.check_hookups()?;
        Ok(Money::ZERO.minus(refund))
    }

    pub(crate) fn lay_trays(
        &mut self,
        registry: &Registry,
        tiles: &[Tile],
        kind: &Id,
    ) -> Result<Money, E> {
        let spec = &registry.tray.get(kind).ok_or(E::UnknownItem)?.spec;
        self.check_count(tiles.len())?;
        let mut cost = Money::ZERO;
        let mut changed = false;
        for &tile in tiles {
            require(self.contains(tile), E::OutsideSite)?;
            let floor = self.floors.get(&tile).ok_or(E::NeedsFloor)?;
            require(
                floor.raised || spec.mount == TrayMount::Overhead,
                E::NeedsRaisedFloor,
            )?;
            let slot = TraySlot {
                tile,
                mount: spec.mount,
                carries: spec.carries,
            };
            let old = self.trays.get(&slot);
            if old.is_some_and(|t| t.kind == *kind) {
                continue;
            }
            let refund = old.map_or(Money::ZERO, |t| t.paid);
            let price = units(spec.price);
            cost = cost.plus(price).minus(refund);
            self.trays.insert(
                slot,
                Tray {
                    kind: kind.clone(),
                    paid: price,
                    todo: spec.build_minutes,
                },
            );
            self.schedule(Piece::Tray(slot), spec.build_minutes);
            changed = true;
        }
        require(changed, E::NothingToDo)?;
        Ok(cost)
    }

    pub(crate) fn remove_trays(
        &mut self,
        tiles: &[Tile],
        mount: TrayMount,
        carries: TrayCarries,
    ) -> Result<Money, E> {
        self.check_count(tiles.len())?;
        let mut refund = Money::ZERO;
        let mut changed = false;
        for &tile in tiles {
            let slot = TraySlot {
                tile,
                mount,
                carries,
            };
            if let Some(tray) = self.trays.remove(&slot) {
                self.unschedule(Piece::Tray(slot));
                refund = refund.plus(tray.paid);
                changed = true;
            }
        }
        require(changed, E::NothingToDo)?;
        Ok(Money::ZERO.minus(refund))
    }

    pub(crate) fn lay_shelving(
        &mut self,
        registry: &Registry,
        tiles: &[Tile],
        kind: &Id,
        along_y: bool,
    ) -> Result<Money, E> {
        let spec = &registry.shelving.get(kind).ok_or(E::UnknownItem)?.spec;
        self.check_count(tiles.len())?;
        let mut cost = Money::ZERO;
        let mut changed = false;
        for &tile in tiles {
            require(self.contains(tile), E::OutsideSite)?;
            require(self.floors.contains_key(&tile), E::NeedsFloor)?;
            if let Some(old) = self.shelves.get_mut(&tile)
                && old.kind == *kind
            {
                // The same piece turned: no new work and no new price.
                if old.along_y != along_y {
                    old.along_y = along_y;
                    changed = true;
                }
                continue;
            }
            let refund = self.shelves.get(&tile).map_or(Money::ZERO, |s| s.paid);
            let price = units(spec.price);
            cost = cost.plus(price).minus(refund);
            self.shelves.insert(
                tile,
                Shelf {
                    kind: kind.clone(),
                    along_y,
                    paid: price,
                    todo: spec.build_minutes,
                },
            );
            self.schedule(Piece::Shelf(tile), spec.build_minutes);
            changed = true;
        }
        require(changed, E::NothingToDo)?;
        Ok(cost)
    }

    pub(crate) fn remove_shelving(&mut self, tiles: &[Tile]) -> Result<Money, E> {
        self.check_count(tiles.len())?;
        let mut refund = Money::ZERO;
        let mut changed = false;
        for &tile in tiles {
            if let Some(shelf) = self.shelves.remove(&tile) {
                self.unschedule(Piece::Shelf(tile));
                refund = refund.plus(shelf.paid);
                changed = true;
            }
        }
        require(changed, E::NothingToDo)?;
        Ok(Money::ZERO.minus(refund))
    }

    pub(crate) fn order_hookup(
        &mut self,
        registry: &Registry,
        now: u64,
        id: &Id,
        edge: Edge,
        express: bool,
    ) -> Result<Money, E> {
        let plan = plan_of(registry, id)?;
        require(self.hookup_at(edge).is_none(), E::HookupHere)?;
        require(self.outer_side(edge).is_some(), E::NeedsOuterWall)?;
        let route = self.trench_route(edge).ok_or(E::NoRouteToStreet)?;
        let trench = route.len() as u32;
        // Digging clears whatever grows in the way.
        for tile in &route {
            self.trees.remove(tile);
        }
        let (hurry, days) = speed(plan, express)?;
        let cost = connection_fee(plan, trench).plus(hurry);
        let number = self.next_hookup;
        self.next_hookup = self.next_hookup.checked_add(1).ok_or(E::TooMuchAtOnce)?;
        self.hookups.insert(
            number,
            Hookup {
                edge,
                route,
                finished_tick: None,
                active: None,
                pending: Some(Order {
                    subscription: subscription(id, plan, self.fee_percent(plan.service)),
                    ready_tick: ready_tick(now, days),
                    charge: cost,
                }),
                paid: cost,
            },
        );
        Ok(cost)
    }

    /// Moves a connection to another plan of the same provider. The old plan
    /// stays in service until the new one is ready. The player pays the
    /// difference between the connection fees, or gets it back, but never more
    /// than was paid.
    pub(crate) fn change_hookup(
        &mut self,
        registry: &Registry,
        now: u64,
        number: u32,
        id: &Id,
        express: bool,
    ) -> Result<Money, E> {
        let plan = plan_of(registry, id)?;
        let percent = self.fee_percent(plan.service);
        let hookup = self.hookups.get_mut(&number).ok_or(E::UnknownHookup)?;
        require(hookup.pending.is_none(), E::HookupBusy)?;
        let current = hookup.active.as_ref().ok_or(E::HookupBusy)?;
        require(current.plan != *id, E::SamePlan)?;
        let old = plan_of(registry, &current.plan)?;
        require(
            old.provider == plan.provider && old.service == plan.service,
            E::OtherProvider,
        )?;
        let (hurry, days) = speed(plan, express)?;
        let difference = connection_fee(plan, hookup.trench())
            .minus(connection_fee(old, hookup.trench()))
            .plus(hurry);
        let paid = hookup.paid.plus(difference).max(Money::ZERO);
        let charge = paid.minus(hookup.paid);
        hookup.paid = paid;
        hookup.pending = Some(Order {
            subscription: subscription(id, plan, percent),
            ready_tick: ready_tick(now, days),
            charge,
        });
        Ok(charge)
    }

    /// Cancels a change of plan. A connection that is not yet in service is
    /// removed instead.
    pub(crate) fn cancel_change(&mut self, number: u32) -> Result<Money, E> {
        let hookup = self.hookups.get_mut(&number).ok_or(E::UnknownHookup)?;
        require(hookup.active.is_some(), E::HookupBusy)?;
        let order = hookup.pending.take().ok_or(E::NothingToDo)?;
        hookup.paid = hookup.paid.minus(order.charge);
        Ok(Money::ZERO.minus(order.charge))
    }

    /// Moves where a connection enters the building. The provider digs a new
    /// trench. One in service goes dead until they have joined it up again;
    /// one still being installed only changes where it is going.
    pub(crate) fn move_hookup(
        &mut self,
        registry: &Registry,
        now: u64,
        number: u32,
        edge: Edge,
    ) -> Result<Money, E> {
        let hookup = self.hookups.get(&number).ok_or(E::UnknownHookup)?;
        require(hookup.edge != edge, E::NothingToDo)?;
        require(
            hookup.active.is_none() || hookup.pending.is_none(),
            E::HookupBusy,
        )?;
        require(self.hookup_at(edge).is_none(), E::HookupHere)?;
        require(self.outer_side(edge).is_some(), E::NeedsOuterWall)?;
        let route = self.trench_route(edge).ok_or(E::NoRouteToStreet)?;
        let plan = plan_of(registry, &hookup.subscription().plan)?;
        let trench = route.len() as u32;
        let before = hookup.trench();
        for tile in &route {
            self.trees.remove(tile);
        }
        let hookup = self.hookups.get_mut(&number).ok_or(E::UnknownHookup)?;
        hookup.edge = edge;
        hookup.route = route;
        if let Some(subscription) = hookup.active.take() {
            // The digging is paid for outright, and is not given back.
            let cost = times(units(plan.trench_fee), trench.max(1));
            hookup.pending = Some(Order {
                subscription,
                ready_tick: ready_tick(now, MOVE_DAYS),
                charge: Money::ZERO,
            });
            return Ok(cost);
        }
        // Not yet in, so only the length of trench changes.
        let difference = connection_fee(plan, trench).minus(connection_fee(plan, before));
        let paid = hookup.paid.plus(difference).max(Money::ZERO);
        let cost = paid.minus(hookup.paid);
        hookup.paid = paid;
        if let Some(order) = &mut hookup.pending {
            order.charge = order.charge.plus(cost);
        }
        Ok(cost)
    }

    /// The tile just outside the wall where a connection's box stands.
    pub fn box_tile(&self, hookup: u32) -> Option<Tile> {
        self.outer_side(self.hookups.get(&hookup)?.edge)
    }

    pub(crate) fn remove_hookup(&mut self, number: u32) -> Result<Money, E> {
        let hookup = self.hookups.remove(&number).ok_or(E::UnknownHookup)?;
        Ok(Money::ZERO.minus(hookup.paid))
    }
}
