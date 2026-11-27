//! What the construction crews look like at a moment: where their people,
//! trucks and machines are, and how far their work has got.
//!
//! All of it follows from the simulation and the time, so it stands still when
//! the game is paused and a screenshot shows exactly what a player would see.
//! Positions are in tiles on the map.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::Service;
use opendc_data::geom::{Axis, Edge, Rect, Tile};
use opendc_sim::GameState;
use opendc_sim::campus::{
    CREW_ARRIVAL_MINUTES, CREW_DRIVE_MINUTES, CREW_LEAVING_MINUTES, Campus, CrewPhase, Hookup,
    Piece, UTILITY_WORK_MINUTES,
};
use opendc_sim::server::Shop;

pub type Point = (f32, f32);

/// A direction along one of the map's axes.
pub type Heading = Tile;

/// How far off a truck is first seen, in tiles.
const DRIVE_TILES: f32 = 16.0;
/// How far along the road from the nearest spot a provider's truck stops, so
/// that it and the builders' truck can both be seen.
const PROVIDER_PARKING: f32 = 2.2;
/// How far along the road the other way a delivery truck stops.
const DELIVERY_PARKING: f32 = -2.2;
/// How long before an order is due that its truck is first seen.
const UNLOADING_MINUTES: u64 = CREW_ARRIVAL_MINUTES as u64 + 20;
/// Shares of a provider's working time spent digging, then fitting. The rest
/// is filling the trench in.
const DIG_UNTIL: f64 = 0.6;
const FIT_UNTIL: f64 = 0.75;
/// When during the fitting the cabinet is in place.
const FITTED_AT: f64 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trade {
    Builders,
    Power,
    Data,
    Delivery,
}

impl Trade {
    fn of(service: Service) -> Self {
        match service {
            Service::Power => Self::Power,
            Service::Internet => Self::Data,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Truck(Trade, Heading),
    /// The pose is 0 and 1 walking, 2 and 3 working.
    Worker(Trade, usize),
    Excavator(Heading, bool),
    Cone,
    Stake,
    Spoil,
    Pallet,
    /// Boxed servers being unloaded.
    Parcels,
    /// A frame of a puff, 0 to 2.
    Dust(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actor {
    pub at: Point,
    pub look: Look,
}

#[derive(Default)]
pub struct SiteLife {
    pub actors: Vec<Actor>,
    /// Tiles with an open trench, and the ways it leads on from each.
    pub trench: BTreeMap<Tile, BTreeSet<Heading>>,
    /// A wall the builders are more than halfway through, which stands waist
    /// high.
    pub rising: Option<Edge>,
    /// Connections still being installed whose cabinet is already in place.
    pub fitted: BTreeSet<u32>,
}

fn center((x, y): Tile) -> Point {
    (x as f32 + 0.5, y as f32 + 0.5)
}

fn lerp(from: Point, to: Point, t: f32) -> Point {
    (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
}

fn offset((x, y): Point, (dx, dy): Point) -> Point {
    (x + dx, y + dy)
}

/// The axis step that best points from one place to another.
fn heading(from: Point, to: Point) -> Heading {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if dx.abs() >= dy.abs() {
        (if dx < 0.0 { -1 } else { 1 }, 0)
    } else {
        (0, if dy < 0.0 { -1 } else { 1 })
    }
}

/// The middle of a wall on the floor plan.
fn middle(edge: Edge) -> Point {
    match edge.axis {
        Axis::X => (edge.x as f32 + 0.5, edge.y as f32),
        Axis::Y => (edge.x as f32, edge.y as f32 + 0.5),
    }
}

fn job_point(piece: Piece) -> Point {
    match piece {
        Piece::Wall(edge) => middle(edge),
        _ => center(piece.tile()),
    }
}

/// Where three builders stand around a job.
fn stations(piece: Piece) -> [Point; 3] {
    let spots = match piece {
        Piece::Wall(Edge { axis: Axis::X, .. }) => [(-0.3, 0.22), (0.12, 0.3), (0.34, -0.24)],
        Piece::Wall(_) => [(0.22, -0.3), (0.3, 0.12), (-0.24, 0.34)],
        _ => [(-0.28, 0.12), (0.22, -0.26), (0.18, 0.28)],
    };
    spots.map(|spot| offset(job_point(piece), spot))
}

/// The way a road runs, toward larger coordinates, and the stretch of it that a
/// truck can be on.
fn road_run(campus: &Campus, parked: Tile) -> (Point, Rect) {
    let road = campus
        .roads()
        .iter()
        .find(|r| r.contains(parked))
        .copied()
        .unwrap_or(Rect::new(parked.0, parked.1, 1, 1));
    let along = if road.width >= road.height {
        (1.0, 0.0)
    } else {
        (0.0, 1.0)
    };
    (along, road)
}

/// A point some tiles along the road, kept on the road.
fn along_road(campus: &Campus, parked: Tile, tiles: f32) -> Point {
    let (along, road) = road_run(campus, parked);
    let (x, y) = offset(center(parked), (along.0 * tiles, along.1 * tiles));
    (
        x.clamp(road.x as f32 + 0.5, (road.x + road.width) as f32 - 0.5),
        y.clamp(road.y as f32 + 0.5, (road.y + road.height) as f32 - 0.5),
    )
}

fn pose(now: f64, minutes_each: f64, first: usize, person: usize) -> usize {
    first + ((now / minutes_each) as usize + person) % 2
}

/// A visit's way in: the truck drives up, then people walk to their places.
/// `minutes` counts from the start, and the way out is the same run backward.
struct Visit<'a> {
    campus: &'a Campus,
    trade: Trade,
    /// Where the truck stops, as a distance along the road from a road tile.
    road: (Tile, f32),
    leaving: bool,
}

impl Visit<'_> {
    fn parking(&self) -> Point {
        along_road(self.campus, self.road.0, self.road.1)
    }

    /// The truck, and cones beside it while it stands.
    fn truck(&self, minutes: f64, out: &mut Vec<Actor>) {
        let (along, _) = road_run(self.campus, self.road.0);
        let parked = self.road.1;
        let way = heading((0.0, 0.0), along);
        let drive = f64::from(CREW_DRIVE_MINUTES);
        let at = if minutes < drive {
            // Slowing as it pulls up; leaving, the same run speeds away on
            // the far side.
            let short = (1.0 - minutes / drive) as f32;
            let gap = DRIVE_TILES * short * short;
            let side = if self.leaving { gap } else { -gap };
            along_road(self.campus, self.road.0, parked + side)
        } else {
            for end in [-1.1, 1.1] {
                let at = along_road(self.campus, self.road.0, parked + end);
                out.push(Actor {
                    at: offset(at, (along.1 * -0.4, along.0 * -0.4)),
                    look: Look::Cone,
                });
            }
            self.parking()
        };
        out.push(Actor {
            at,
            look: Look::Truck(self.trade, way),
        });
    }

    /// How far people have got from the truck to the job, once it has stopped.
    fn walked(&self, minutes: f64) -> Option<f32> {
        let drive = f64::from(CREW_DRIVE_MINUTES);
        let walk = f64::from(CREW_ARRIVAL_MINUTES) - drive;
        (minutes >= drive).then(|| ((minutes - drive) / walk).min(1.0) as f32)
    }

    fn walkers(&self, now: f64, minutes: f64, to: &[Point], out: &mut Vec<Actor>) {
        let Some(walked) = self.walked(minutes) else {
            return;
        };
        for (person, &spot) in to.iter().enumerate() {
            let door = offset(self.parking(), (person as f32 * 0.25 - 0.25, -0.35));
            out.push(Actor {
                at: lerp(door, spot, walked),
                look: Look::Worker(self.trade, pose(now, 3.0, 0, person)),
            });
        }
    }
}

fn builders(campus: &Campus, now: f64, fraction: f64, out: &mut Vec<Actor>) {
    let Some(crew) = campus.crew() else {
        return;
    };
    let arrival = f64::from(CREW_ARRIVAL_MINUTES);
    let minutes = match crew.phase {
        CrewPhase::Arriving => f64::from(crew.minutes) + fraction,
        CrewPhase::Working => arrival,
        CrewPhase::Leaving => (f64::from(CREW_LEAVING_MINUTES - crew.minutes) - fraction).max(0.0),
    };
    let visit = Visit {
        campus,
        trade: Trade::Builders,
        road: (crew.parked, 0.0),
        leaving: crew.phase == CrewPhase::Leaving,
    };
    visit.truck(minutes, out);
    // With nothing left in the queue they are packing up where they were.
    let job = campus.queue().next();
    let spots = stations(job.unwrap_or(crew.at));
    if crew.phase != CrewPhase::Working {
        visit.walkers(now, minutes, &spots, out);
        return;
    }
    for (person, &at) in spots.iter().enumerate() {
        out.push(Actor {
            at,
            look: Look::Worker(Trade::Builders, pose(now, 4.0, 2, person)),
        });
    }
    if let Some(job) = job {
        let at = job_point(job);
        out.push(Actor {
            at: offset(at, (-0.42, -0.3)),
            look: Look::Pallet,
        });
        out.push(Actor {
            at: offset(at, (0.1, 0.1)),
            look: Look::Dust((now / 3.0) as usize % 3),
        });
    }
}

fn rising_wall(registry: &Registry, campus: &Campus) -> Option<Edge> {
    let Some(Piece::Wall(edge)) = campus.queue().next() else {
        return None;
    };
    let spec = &registry.wall.get(&campus.wall(edge)?.kind)?.spec;
    let left = campus.todo(Piece::Wall(edge));
    (u32::from(left) * 2 <= u32::from(spec.build_minutes)).then_some(edge)
}

/// Adds a stretch of open trench along a path, linking neighbors.
fn open_trench(trench: &mut BTreeMap<Tile, BTreeSet<Heading>>, path: &[Tile], open: usize) {
    for (i, &(x, y)) in path.iter().enumerate().take(open) {
        let ways = trench.entry((x, y)).or_default();
        let before = i.checked_sub(1).map(|j| path[j]);
        let after = path.get(i + 1).copied().filter(|_| i + 1 < open);
        for (nx, ny) in [before, after].into_iter().flatten() {
            ways.insert((nx - x, ny - y));
        }
    }
}

/// A provider's visit for one connection, from the survey stakes to the truck
/// leaving.
fn provider(campus: &Campus, number: u32, hookup: &Hookup, now: f64, life: &mut SiteLife) {
    // From the street to the wall, which is the way it is dug.
    let path: Vec<Tile> = hookup.route.iter().rev().copied().collect();
    let wall = middle(hookup.edge);
    let street_end = path
        .first()
        .copied()
        .unwrap_or((wall.0.floor() as i32, wall.1.floor() as i32));
    let Some(road) = campus.nearest_road(street_end) else {
        return;
    };
    let trade = Trade::of(hookup.service());
    // A connection that already works only needs work at its cabinet.
    let path = if hookup.active.is_some() {
        Vec::new()
    } else {
        path
    };
    // Outside the cabinet, on the side the trench arrives from.
    let outside = path
        .last()
        .map_or(wall, |&last| lerp(wall, center(last), 0.55));
    let at_wall = [
        offset(outside, (-0.22, 0.05)),
        offset(outside, (0.2, -0.08)),
    ];
    let arrival = f64::from(CREW_ARRIVAL_MINUTES);

    let Some(order) = &hookup.pending else {
        // Finished: they walk back and drive off.
        let Some(finished) = hookup.finished_tick else {
            return;
        };
        let gone = now - finished as f64;
        if (0.0..arrival).contains(&gone) {
            let visit = Visit {
                campus,
                trade,
                road: (road, PROVIDER_PARKING),
                leaving: true,
            };
            visit.truck(arrival - gone, &mut life.actors);
            visit.walkers(now, arrival - gone, &at_wall, &mut life.actors);
        }
        return;
    };

    let work = f64::from(UTILITY_WORK_MINUTES);
    let starts = order.ready_tick as f64 - work;
    if now < starts {
        // Surveyed, and not yet dug.
        for &tile in path.iter().filter(|&&t| !campus.is_road(t)) {
            life.actors.push(Actor {
                at: center(tile),
                look: Look::Stake,
            });
        }
    }
    if now < starts - arrival {
        return;
    }
    let visit = Visit {
        campus,
        trade,
        road: (road, PROVIDER_PARKING),
        leaving: false,
    };
    if now < starts {
        let minutes = arrival - (starts - now);
        visit.truck(minutes, &mut life.actors);
        visit.walkers(now, minutes, &at_wall, &mut life.actors);
        return;
    }
    visit.truck(arrival, &mut life.actors);

    let wall_built = campus.todo(Piece::Wall(hookup.edge)) == 0;
    let mut done = ((now - starts) / work).clamp(0.0, 1.0);
    // The trench stays open while there is no wall to fit anything to.
    if !wall_built {
        done = done.min(DIG_UNTIL);
    }
    if wall_built && done >= FITTED_AT {
        life.fitted.insert(number);
    }
    let length = path.len() as f64;
    // How many tiles from the street are open, and where the work is.
    let (open, head, toward_wall) = if done < DIG_UNTIL {
        let reached = done / DIG_UNTIL * length;
        (reached.ceil() as usize, reached, true)
    } else if done < FIT_UNTIL {
        (path.len(), length, true)
    } else {
        let left = (1.0 - (done - FIT_UNTIL) / (1.0 - FIT_UNTIL)) * length;
        (left.ceil() as usize, left, false)
    };
    open_trench(&mut life.trench, &path, open);
    // The trench runs on into the street, and up to the wall once it gets
    // there.
    if let (Some(&first), true) = (path.first(), open > 0) {
        let to_road = (road.0 - first.0, road.1 - first.1);
        if to_road.0.abs() + to_road.1.abs() == 1 {
            life.trench.entry(first).or_default().insert(to_road);
        }
    }
    if let (Some(&last), true) = (path.last(), open == path.len()) {
        let way = heading(center(last), wall);
        life.trench.entry(last).or_default().insert(way);
    }

    for (i, &tile) in path.iter().enumerate().take(open) {
        if campus.is_road(tile) {
            continue;
        }
        let next = path.get(i + 1).map_or(wall, |&t| center(t));
        let way = heading(center(tile), next);
        // Beside the trench, which runs along `way`.
        life.actors.push(Actor {
            at: offset(
                center(tile),
                (way.1.abs() as f32 * -0.36, way.0.abs() as f32 * -0.36),
            ),
            look: Look::Spoil,
        });
    }

    if path.is_empty() {
        for (person, &at) in at_wall.iter().enumerate() {
            life.actors.push(Actor {
                at,
                look: Look::Worker(trade, pose(now, 4.0, 2, person)),
            });
        }
        return;
    }
    // A place a number of tiles along the trench.
    let place = |tiles: f64| {
        let tiles = tiles.clamp(0.0, length - 1.0);
        let (i, part) = (tiles as usize, tiles.fract() as f32);
        let from = center(path[i]);
        let to = path.get(i + 1).map_or(from, |&t| center(t));
        let next = path.get(i + 1).map_or(wall, |&t| center(t));
        (lerp(from, to, part), heading(from, next))
    };
    let fitting = (DIG_UNTIL..FIT_UNTIL).contains(&done);
    // The machine stands just behind the work with its bucket over it, and
    // gets out of the way while the cabinet goes in.
    let behind = match (fitting, toward_wall) {
        (true, _) => -2.2,
        (false, true) => -0.8,
        (false, false) => 0.8,
    };
    let (spot, along) = place(head + behind - 0.5);
    let facing = if toward_wall {
        along
    } else {
        (-along.0, -along.1)
    };
    life.actors.push(Actor {
        at: spot,
        look: Look::Excavator(facing, !fitting && ((now / 6.0) as u64).is_multiple_of(2)),
    });
    let (front, _) = place(head - 0.5);
    let busy = if fitting {
        at_wall
    } else {
        [offset(front, (0.3, 0.2)), offset(front, (-0.3, 0.28))]
    };
    for (person, &at) in busy.iter().enumerate() {
        life.actors.push(Actor {
            at,
            look: Look::Worker(trade, pose(now, 4.0, 2, person)),
        });
    }
    life.actors.push(Actor {
        at: if fitting { outside } else { front },
        look: Look::Dust((now / 3.0) as usize % 3),
    });
    life.actors.push(Actor {
        at: offset(outside, (0.42, 0.3)),
        look: Look::Cone,
    });
}

/// Where deliveries are set down: outside the first door, or on the
/// company's land by the road.
fn drop_off(campus: &Campus, registry: &Registry) -> Option<Point> {
    let door = campus.walls().find(|(edge, wall)| {
        let door = registry.wall.get(&wall.kind).is_some_and(|w| w.spec.door);
        door && campus.todo(Piece::Wall(*edge)) == 0
    });
    if let Some((edge, _)) = door {
        // On the side that has no floor, which is outdoors.
        let (x, y) = middle(edge);
        let (dx, dy) = match edge.axis {
            Axis::X => (0.0, 0.6),
            Axis::Y => (0.6, 0.0),
        };
        let beyond = (edge.x, edge.y);
        let side = if campus.floor(beyond).is_none() {
            1.0
        } else {
            -1.0
        };
        return Some((x + dx * side, y + dy * side));
    }
    let owned = campus.owned().map(center);
    owned.min_by(|&a, &b| {
        let away = |p: Point| {
            let tile = (p.0 as i32, p.1 as i32);
            let road = campus.nearest_road(tile).map_or(p, center);
            (road.0 - p.0).abs() + (road.1 - p.1).abs()
        };
        away(a).total_cmp(&away(b))
    })
}

/// The truck that brings an order: it drives up shortly before the order is
/// due, two people carry the boxes over, and it leaves again.
fn delivery(registry: &Registry, campus: &Campus, shop: &Shop, now: f64, out: &mut Vec<Actor>) {
    let arrival = f64::from(CREW_ARRIVAL_MINUTES);
    let unloading = UNLOADING_MINUTES as f64;
    // One truck is drawn for everything on its way, and one for what has just
    // been left.
    let due = shop
        .orders()
        .iter()
        .map(|o| o.arrives_tick as f64)
        .filter(|&due| due - now <= unloading)
        .min_by(f64::total_cmp);
    let left = shop
        .storage()
        .iter()
        .map(|s| now - s.delivered_tick as f64)
        .filter(|gone| (0.0..arrival).contains(gone))
        .min_by(f64::total_cmp);
    if due.is_none() && left.is_none() {
        return;
    }
    let Some(target) = drop_off(campus, registry) else {
        return;
    };
    let tile = (target.0.floor() as i32, target.1.floor() as i32);
    let Some(road) = campus.nearest_road(tile) else {
        return;
    };
    let to = [offset(target, (-0.3, 0.2)), offset(target, (0.3, -0.1))];
    let visit = |leaving| Visit {
        campus,
        trade: Trade::Delivery,
        road: (road, DELIVERY_PARKING),
        leaving,
    };
    if let Some(due) = due {
        let minutes = (unloading - (due - now)).clamp(0.0, unloading);
        let visit = visit(false);
        visit.truck(minutes.min(arrival), out);
        if minutes >= arrival {
            for (person, &at) in to.iter().enumerate() {
                out.push(Actor {
                    at,
                    look: Look::Worker(Trade::Delivery, pose(now, 4.0, 2, person)),
                });
            }
            out.push(Actor {
                at: target,
                look: Look::Parcels,
            });
        } else {
            visit.walkers(now, minutes, &to, out);
        }
    } else if let Some(gone) = left {
        let visit = visit(true);
        visit.truck(arrival - gone, out);
        visit.walkers(now, arrival - gone, &to, out);
    }
}

/// Everything the crews are doing `fraction` of the way through the minute
/// after `tick`.
pub fn observe(registry: &Registry, game: &GameState, fraction: f32) -> SiteLife {
    let (campus, tick) = (game.campus(), game.tick());
    let fraction = f64::from(fraction.clamp(0.0, 1.0));
    let now = tick as f64 + fraction;
    let mut life = SiteLife::default();
    builders(campus, now, fraction, &mut life.actors);
    life.rising = rising_wall(registry, campus);
    for (number, hookup) in campus.hookups() {
        provider(campus, number, hookup, now, &mut life);
    }
    delivery(registry, campus, game.shop(), now, &mut life.actors);
    life
}

#[cfg(test)]
mod tests {
    use opendc_sim::server::Design;
    use opendc_sim::{Command, NewGame, TICKS_PER_DAY};

    use super::*;
    use crate::mods;

    fn registry() -> Registry {
        mods::load_bundled().unwrap().0.registry
    }

    fn ordered_connection() -> (GameState, u64) {
        let registry = registry();
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            company_name: "Test".into(),
            seed: 1,
        };
        let mut game = GameState::new(&registry, &options).unwrap();
        let plan = "base:utility_plan/hedgerow_1g";
        game.apply(
            &registry,
            &Command::OrderHookup {
                plan: plan.parse().unwrap(),
                edge: Edge::new(22, 37, Axis::X),
                express: false,
            },
        )
        .unwrap();
        let days = registry.utility_plan[&plan.parse().unwrap()]
            .spec
            .install_days;
        (game, u64::from(days) * u64::from(TICKS_PER_DAY))
    }

    fn at(game: &mut GameState, tick: u64) -> SiteLife {
        while game.tick() < tick {
            game.step();
        }
        observe(&registry(), game, 0.0)
    }

    fn has(life: &SiteLife, wanted: impl Fn(Look) -> bool) -> bool {
        life.actors.iter().any(|a| wanted(a.look))
    }

    #[test]
    fn a_connection_is_staked_out_dug_fitted_filled_in_and_left() {
        let (mut game, ready) = ordered_connection();
        let work = u64::from(UTILITY_WORK_MINUTES);
        let start = ready - work;

        let waiting = at(&mut game, 60);
        assert!(has(&waiting, |l| l == Look::Stake));
        assert!(!has(&waiting, |l| matches!(l, Look::Truck(..))));
        assert!(waiting.trench.is_empty() && waiting.fitted.is_empty());

        let early = at(&mut game, start + work / 5);
        assert!(has(&early, |l| matches!(l, Look::Excavator(..))));
        let early_open = early.trench.len();
        assert!(early_open > 0);

        let later = at(&mut game, start + work / 2);
        assert!(later.trench.len() > early_open);
        assert!(later.fitted.is_empty());

        let filling = at(&mut game, start + work * 9 / 10);
        assert!(filling.trench.len() < later.trench.len());
        assert_eq!(filling.fitted.len(), 1);

        let leaving = at(&mut game, ready + 5);
        assert!(has(&leaving, |l| matches!(l, Look::Truck(Trade::Data, _))));
        assert!(leaving.trench.is_empty());

        let after = at(&mut game, ready + u64::from(CREW_LEAVING_MINUTES));
        assert!(after.actors.is_empty());
    }

    #[test]
    fn a_truck_drives_up_the_road_and_stops() {
        let (mut game, ready) = ordered_connection();
        let arrive = ready - u64::from(UTILITY_WORK_MINUTES + CREW_ARRIVAL_MINUTES);
        let truck = |life: SiteLife| {
            let found = life
                .actors
                .iter()
                .find(|a| matches!(a.look, Look::Truck(..)));
            found.unwrap().at
        };
        let first = truck(at(&mut game, arrive + 1));
        let nearer = truck(at(&mut game, arrive + 15));
        let parked = truck(at(&mut game, arrive + u64::from(CREW_DRIVE_MINUTES)));
        let still = truck(at(&mut game, arrive + u64::from(CREW_DRIVE_MINUTES) + 5));
        assert!(first.0 < nearer.0 && nearer.0 < parked.0);
        assert_eq!(parked, still);
        assert!(game.campus().is_road((parked.0 as i32, parked.1 as i32)));
    }

    #[test]
    fn a_truck_brings_an_order_and_leaves() {
        let registry = registry();
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            company_name: "Test".into(),
            seed: 1,
        };
        let mut game = GameState::new(&registry, &options).unwrap();
        let id = "base:server_design/web".parse().unwrap();
        let preset = &registry.server_design[&id].spec;
        let design = Design::from_preset(&registry, preset).unwrap();
        let order = Command::OrderServers {
            name: "Web".into(),
            design,
            count: 1,
        };
        game.apply(&registry, &order).unwrap();
        let due = game.shop().orders()[0].arrives_tick;
        let boxes = |life: &SiteLife| has(life, |l| l == Look::Parcels);
        let truck = |life: &SiteLife| has(life, |l| matches!(l, Look::Truck(Trade::Delivery, _)));

        assert!(!truck(&at(&mut game, due - UNLOADING_MINUTES - 1)));
        let coming = at(&mut game, due - UNLOADING_MINUTES + 5);
        assert!(truck(&coming) && !boxes(&coming));
        let unloading = at(&mut game, due - 5);
        assert!(truck(&unloading) && boxes(&unloading));
        let leaving = at(&mut game, due + 5);
        assert!(truck(&leaving) && !boxes(&leaving));
        assert!(
            at(&mut game, due + u64::from(CREW_LEAVING_MINUTES))
                .actors
                .is_empty()
        );
    }

    #[test]
    fn nobody_is_about_when_there_is_no_work() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let options = NewGame {
            start: crate::starts(&registry)[0].clone(),
            company_name: "Test".into(),
            seed: 1,
        };
        let game = GameState::new(&registry, &options).unwrap();
        assert!(observe(&registry, &game, 0.5).actors.is_empty());
    }
}
