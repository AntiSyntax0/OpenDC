//! What the construction crews look like at a moment: where their people,
//! trucks and machines are, and how far their work has got.
//!
//! All of it follows from the simulation and the time, so it stands still when
//! the game is paused and a screenshot shows exactly what a player would see.
//! Positions are in tiles on the map.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::Service;
use opendc_data::geom::{Axis, Edge, Tile};
use opendc_sim::GameState;
use opendc_sim::campus::{
    BOARDING_MINUTES, CREW_DRIVE_MINUTES, Caller, Campus, CrewPhase, FRONT_MINUTES, Hookup, Piece,
    Truck, UTILITY_WORK_MINUTES,
};
use opendc_sim::plant::{Facing, Kind, Place};
use opendc_sim::server::CARRY_MINUTES;

use crate::fixtures::{self, Fixtures};
use crate::street::{self, Lane};
use crate::walk::{Obstacles, Route};

pub type Point = (f32, f32);

/// A direction along one of the map's axes.
pub type Heading = Tile;

/// Tiles walked in a game minute between one job and the next.
const WALK_SPEED: f32 = 0.3;
/// The most of a job that is spent walking to it, which makes people hurry.
const WALK_SHARE: f32 = 0.7;
/// The share of the carrying time in which a delivery is on the move.
const CARRY_SHARE: f32 = 0.6;
/// Shares of a provider's working time spent digging, then fitting. The rest
/// is filling the trench in.
const DIG_UNTIL: f64 = 0.6;
const FIT_UNTIL: f64 = 0.75;
/// When work on a cabinet alone starts to wind up.
const WRAP_UP: f64 = 0.9;
/// When during the fitting the cabinet is in place.
const FITTED_AT: f64 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trade {
    Builders,
    Power,
    Data,
    Delivery,
    Technician,
}

impl Trade {
    fn of(service: Service) -> Self {
        match service {
            Service::Power => Self::Power,
            Service::Internet => Self::Data,
            // The water company's crew looks much like the power company's.
            Service::Water => Self::Power,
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
    pub fixtures: Fixtures,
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

/// Where three builders stand around a job. For a wall they are all on one
/// side of it: the one toward larger coordinates if `beyond`.
fn stations(piece: Piece, beyond: bool) -> [Point; 3] {
    let side = if beyond { 1.0 } else { -1.0 };
    let spots = match piece {
        Piece::Wall(Edge { axis: Axis::X, .. }) => {
            [(-0.32, 0.24), (0.02, 0.34), (0.34, 0.22)].map(|(along, out)| (along, out * side))
        }
        Piece::Wall(_) => {
            [(0.24, -0.32), (0.34, 0.02), (0.22, 0.34)].map(|(out, along)| (out * side, along))
        }
        _ => [(-0.28, 0.12), (0.22, -0.26), (0.18, 0.28)],
    };
    spots.map(|spot| offset(job_point(piece), spot))
}

/// What every part of the picture needs to know.
#[derive(Clone, Copy)]
struct Site<'a> {
    registry: &'a Registry,
    game: &'a GameState,
    campus: &'a Campus,
    lane: Lane,
    now: f64,
}

impl Site<'_> {
    fn walls(&self) -> Obstacles<'_> {
        Obstacles {
            registry: self.registry,
            campus: self.campus,
            closed: None,
        }
    }

    /// Where builders stand for a job. At a wall they take the side that is
    /// nearer to walk to from the street, judged as if the wall were already
    /// there, so that building it does not move them.
    fn stand(&self, piece: Piece) -> [Point; 3] {
        let Piece::Wall(edge) = piece else {
            return stations(piece, true);
        };
        let walls = Obstacles {
            closed: Some(edge),
            ..self.walls()
        };
        let from = self.lane.door(0.0);
        let walk = |beyond| {
            let found = walls.find(from, stations(piece, beyond)[1]);
            found.map_or(f32::INFINITY, |route| route.length())
        };
        let (near, far) = (walk(false), walk(true));
        let beyond = if near == far {
            // Outdoors, where nothing has been floored.
            self.campus.floor((edge.x, edge.y)).is_none()
        } else {
            far < near
        };
        stations(piece, beyond)
    }

    /// Beside a truck, on the side away from the road, where people get in and
    /// out.
    fn door_of(&self, truck: &Truck) -> Point {
        let door = self.lane.door(street::resting_place(truck));
        (
            door.0.clamp(0.5, self.campus.width() as f32 - 0.5),
            door.1.clamp(0.5, self.campus.height() as f32 - 0.5),
        )
    }

    /// People part of the way along their routes.
    fn walkers(&self, trade: Trade, routes: &[Route], part: f32, out: &mut Vec<Actor>) {
        for (person, route) in routes.iter().enumerate() {
            out.push(Actor {
                at: route.at(part),
                look: Look::Worker(trade, pose(self.now, 3.0, 0, person)),
            });
        }
    }

    /// The routes from a truck's door to each of some places.
    fn routes_from(&self, door: Point, places: &[Point]) -> Vec<Route> {
        places
            .iter()
            .enumerate()
            .map(|(person, &place)| {
                let beside = self.lane.along(door, person as f32 * 0.25 - 0.25);
                self.walls().route(beside, place)
            })
            .collect()
    }

    /// People walking from their places back to their truck.
    fn walk_back(&self, trade: Trade, truck: &Truck, places: &[Point], out: &mut Vec<Actor>) {
        let Some(since) = truck.leaving_tick else {
            return;
        };
        let part = (self.now - since as f64) / f64::from(BOARDING_MINUTES);
        if part < 1.0 {
            let routes = self.routes_from(self.door_of(truck), places);
            self.walkers(trade, &routes, 1.0 - part.max(0.0) as f32, out);
        }
    }
}

fn pose(now: f64, minutes_each: f64, first: usize, person: usize) -> usize {
    first + ((now / minutes_each) as usize + person) % 2
}

/// People busy where they are.
fn busy(trade: Trade, now: f64, at: &[Point], out: &mut Vec<Actor>) {
    for (person, &at) in at.iter().enumerate() {
        out.push(Actor {
            at,
            look: Look::Worker(trade, pose(now, 4.0, 2, person)),
        });
    }
}

fn builders(site: Site<'_>, fraction: f64, out: &mut Vec<Actor>) {
    let (Some(crew), Some(truck)) = (
        site.campus.crew(),
        site.game.street().truck(Caller::Builders),
    ) else {
        return;
    };
    let trade = Trade::Builders;
    let spots = site.stand(crew.at);
    match crew.phase {
        CrewPhase::Arriving => {
            let out_for = f64::from(crew.minutes) + fraction - f64::from(CREW_DRIVE_MINUTES);
            // Nobody gets out of a truck that is driving up or waiting.
            let waiting = site.game.street().is_waiting(Caller::Builders);
            if crew.minutes >= CREW_DRIVE_MINUTES && !waiting {
                let part = (out_for / f64::from(FRONT_MINUTES)).clamp(0.0, 1.0);
                let routes = site.routes_from(site.door_of(truck), &spots);
                site.walkers(trade, &routes, part as f32, out);
            }
        }
        CrewPhase::Leaving => site.walk_back(trade, truck, &spots, out),
        CrewPhase::Working => {
            // Walking over takes the first part of a job.
            if crew.from != crew.at {
                let before = site.stand(crew.from);
                let routes: Vec<Route> = before
                    .into_iter()
                    .zip(spots)
                    .map(|(a, b)| site.walls().route(a, b))
                    .collect();
                let length = routes.iter().map(Route::length).fold(0.0, f32::max);
                let spent = site.game.tick().saturating_sub(crew.moved_tick) + 1;
                let job = spent + u64::from(site.campus.todo(crew.at));
                let takes = (length / WALK_SPEED).min(job as f32 * WALK_SHARE);
                let since = (site.now - crew.moved_tick as f64) as f32;
                if since < takes {
                    site.walkers(trade, &routes, since / takes, out);
                    return;
                }
            }
            busy(trade, site.now, &spots, out);
            if site.campus.todo(crew.at) > 0 {
                let at = job_point(crew.at);
                let pallet = offset(spots[0], (-0.12, -0.1));
                out.push(Actor {
                    at: pallet,
                    look: Look::Pallet,
                });
                out.push(Actor {
                    at: offset(at, (0.1, 0.1)),
                    look: Look::Dust((site.now / 3.0) as usize % 3),
                });
            }
        }
    }
}

/// Where the technician stands to work on a tile: in front of the rack
/// there, if there is one.
fn bench(site: Site<'_>, tile: Tile) -> Point {
    let front = site
        .game
        .plant()
        .gear()
        .find_map(|(_, g)| match (&g.kind, g.place) {
            (Kind::Rack(_), Place::Floor { tile: on, facing }) if on == tile => Some(facing),
            _ => None,
        });
    let (dx, dy) = front.map_or((0, 1), Facing::step);
    offset(center(tile), (dx as f32 * 0.62, dy as f32 * 0.62))
}

/// The technician, who walks from the truck to each job in turn.
fn technician(site: Site<'_>, fraction: f64, out: &mut Vec<Actor>) {
    let plant = site.game.plant();
    let (Some(tech), Some(truck)) = (plant.tech(), site.game.street().truck(Caller::Technician))
    else {
        return;
    };
    let trade = Trade::Technician;
    let spot = bench(site, tech.at);
    match tech.phase {
        CrewPhase::Arriving => {
            let out_for = f64::from(tech.minutes) + fraction - f64::from(CREW_DRIVE_MINUTES);
            let waiting = site.game.street().is_waiting(Caller::Technician);
            if tech.minutes >= CREW_DRIVE_MINUTES && !waiting {
                let part = (out_for / f64::from(FRONT_MINUTES)).clamp(0.0, 1.0);
                let route = site.walls().route(site.door_of(truck), spot);
                site.walkers(trade, &[route], part as f32, out);
            }
        }
        CrewPhase::Leaving => {
            let Some(since) = truck.leaving_tick else {
                return;
            };
            let part = (site.now - since as f64) / f64::from(BOARDING_MINUTES);
            if part < 1.0 {
                let route = site.walls().route(site.door_of(truck), spot);
                site.walkers(trade, &[route], 1.0 - part.max(0.0) as f32, out);
            }
        }
        CrewPhase::Working => {
            if tech.from != tech.at {
                let route = site.walls().route(bench(site, tech.from), spot);
                // Many jobs are over in minutes, so the walk is brisk.
                let takes = (route.length() / (WALK_SPEED * 3.0)).min(2.0);
                let since = (site.now - tech.moved_tick as f64) as f32;
                if since < takes {
                    site.walkers(trade, &[route], since / takes, out);
                    return;
                }
            }
            busy(trade, site.now, &[spot], out);
        }
    }
}

/// The technicians on the payroll, who are already on site while they work.
fn helpers(site: Site<'_>, out: &mut Vec<Actor>) {
    let trade = Trade::Technician;
    for (_, helper) in site.game.plant().helpers() {
        let spot = bench(site, helper.at);
        if helper.from != helper.at {
            let route = site.walls().route(bench(site, helper.from), spot);
            let takes = (route.length() / (WALK_SPEED * 3.0)).min(2.0);
            let since = (site.now - helper.moved_tick as f64) as f32;
            if since < takes {
                site.walkers(trade, &[route], since / takes, out);
                continue;
            }
        }
        busy(trade, site.now, &[spot], out);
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

/// A provider's visit for one connection, from the survey stakes to the walk
/// back to the truck.
fn provider(site: Site<'_>, number: u32, hookup: &Hookup, life: &mut SiteLife) {
    let (campus, now) = (site.campus, site.now);
    // From the street to the wall, which is the way it is dug.
    let path: Vec<Tile> = hookup.route.iter().rev().copied().collect();
    let wall = middle(hookup.edge);
    let trade = Trade::of(hookup.service());
    // A connection that already works only needs work at its cabinet.
    let path = if hookup.active.is_some() && hookup.pending.is_some() {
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
    // Where they start work and where they end it: the street end of the
    // trench, if they dig one.
    let door_end = path.first().map_or(at_wall, |&first| {
        let at = center(first);
        [offset(at, (0.3, 0.2)), offset(at, (-0.3, 0.28))]
    });
    let truck = site.game.street().truck(Caller::Provider(number));
    if let Some(truck) = truck.filter(|t| t.leaving_tick.is_some()) {
        site.walk_back(trade, truck, &door_end, &mut life.actors);
    }
    let Some(order) = &hookup.pending else {
        return;
    };
    let wall_tile = (wall.0.floor() as i32, wall.1.floor() as i32);
    let street_end = path.first().copied().unwrap_or(wall_tile);
    let Some(road) = campus.nearest_road(street_end) else {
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
        let arriving = truck.filter(|t| t.leaving_tick.is_none() && t.unloaded > 0);
        if let Some(truck) = arriving {
            let mut out_for = f64::from(truck.unloaded);
            if truck.space.is_none() {
                out_for += now.fract();
            } else {
                out_for = f64::from(FRONT_MINUTES);
            }
            let part = (out_for / f64::from(FRONT_MINUTES)).clamp(0.0, 1.0);
            let routes = site.routes_from(site.lane.door(0.0), &door_end);
            site.walkers(trade, &routes, part as f32, &mut life.actors);
        }
        return;
    }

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
        // Toward the end, they make their way back to where they came in.
        let part = ((done - WRAP_UP) / (1.0 - WRAP_UP)).max(0.0) as f32;
        let end = hookup.route.last().map(|&t| center(t));
        match end.filter(|_| part > 0.0) {
            Some(end) => {
                let to = [offset(end, (0.3, 0.2)), offset(end, (-0.3, 0.28))];
                let routes: Vec<Route> = at_wall
                    .into_iter()
                    .zip(to)
                    .map(|(a, b)| site.walls().route(a, b))
                    .collect();
                site.walkers(trade, &routes, part, &mut life.actors);
            }
            None => busy(trade, now, &at_wall, &mut life.actors),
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

/// Where deliveries are set down: outside the door nearest to the front spot,
/// or on the company's land by the road.
fn drop_off(site: Site<'_>) -> Option<Point> {
    let campus = site.campus;
    let from = site.lane.door(0.0);
    let away = |p: Point| (p.0 - from.0).abs() + (p.1 - from.1).abs();
    let nearest = |points: &mut dyn Iterator<Item = Point>| {
        points.min_by(|&a, &b| away(a).total_cmp(&away(b)))
    };
    // Workers carry what arrives to the store room's shelving.
    let mut shelves = campus
        .shelves()
        .filter(|(_, shelf)| shelf.todo == 0)
        .map(|(tile, _)| center(tile));
    if let Some(shelf) = nearest(&mut shelves) {
        return Some(shelf);
    }
    let doors = campus.walls().filter(|(edge, wall)| {
        let door = site
            .registry
            .wall
            .get(&wall.kind)
            .is_some_and(|w| w.spec.door);
        door && campus.todo(Piece::Wall(*edge)) == 0
    });
    let outside = doors.map(|(edge, _)| {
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
        (x + dx * side, y + dy * side)
    });
    nearest(&mut outside.into_iter()).or_else(|| nearest(&mut campus.owned().map(center)))
}

/// A delivery: the boxes come off at the front spot and are carried to the
/// door while the truck waits further along.
fn delivery(site: Site<'_>, number: u32, truck: &Truck, out: &mut Vec<Actor>) {
    let Some(target) = drop_off(site) else {
        return;
    };
    let trade = Trade::Delivery;
    let to = [offset(target, (-0.3, 0.2)), offset(target, (0.3, -0.1))];
    if truck.leaving_tick.is_some() {
        site.walk_back(trade, truck, &to, out);
        return;
    }
    let door = site.lane.door(0.0);
    let at_door = [site.lane.along(door, -0.3), site.lane.along(door, 0.35)];
    if truck.space.is_none() {
        // Unloading at the front spot, once it is their turn.
        if truck.unloaded > 0 {
            busy(trade, site.now, &at_door, out);
            out.push(Actor {
                at: door,
                look: Look::Parcels,
            });
        }
        return;
    }
    let orders = site.game.shop().orders();
    let Some(order) = orders.iter().find(|o| o.number == number) else {
        return;
    };
    let left = (order.arrives_tick as f64 - site.now) / CARRY_MINUTES as f64;
    let carried = ((1.0 - left as f32) / CARRY_SHARE).clamp(0.0, 1.0);
    let way = site.walls().route(door, target);
    if carried < 1.0 {
        let routes: Vec<Route> = at_door
            .into_iter()
            .zip(to)
            .map(|(a, b)| site.walls().route(a, b))
            .collect();
        site.walkers(trade, &routes, carried, out);
    } else {
        busy(trade, site.now, &to, out);
    }
    out.push(Actor {
        at: way.at(carried),
        look: Look::Parcels,
    });
}

/// The trucks in the street, and cones behind those that are parked.
fn trucks(site: Site<'_>, out: &mut Vec<Actor>) {
    let street = site.game.street();
    for truck in street.trucks() {
        let trade = match truck.caller {
            Caller::Builders => Trade::Builders,
            Caller::Delivery(_) | Caller::Collection(_) => Trade::Delivery,
            Caller::Technician => Trade::Technician,
            Caller::Provider(number) => match site.campus.hookup(number) {
                Some(hookup) => Trade::of(hookup.service()),
                None => continue,
            },
        };
        let pose = street::pose(street, truck, site.now);
        let at = site.lane.point(pose.along, pose.out);
        // Off the end of the street, it is out of sight.
        if !site
            .campus
            .is_road((at.0.floor() as i32, at.1.floor() as i32))
        {
            continue;
        }
        if pose.parked {
            out.push(Actor {
                at: site.lane.point(pose.along - street::SPACING / 2.0, -0.35),
                look: Look::Cone,
            });
        }
        out.push(Actor {
            at,
            look: Look::Truck(trade, site.lane.heading()),
        });
    }
}

/// Everything the crews are doing `fraction` of the way through the minute
/// after `tick`.
pub fn observe(registry: &Registry, game: &GameState, fraction: f32) -> SiteLife {
    let campus = game.campus();
    let fraction = f64::from(fraction.clamp(0.0, 1.0));
    let site = Site {
        registry,
        game,
        campus,
        lane: Lane::of(campus),
        now: game.tick() as f64 + fraction,
    };
    let mut life = SiteLife::default();
    trucks(site, &mut life.actors);
    builders(site, fraction, &mut life.actors);
    technician(site, fraction, &mut life.actors);
    helpers(site, &mut life.actors);
    life.fixtures = fixtures::observe(registry, game);
    life.rising = rising_wall(registry, campus);
    for (number, hookup) in campus.hookups() {
        provider(site, number, hookup, &mut life);
    }
    for truck in game.street().trucks() {
        if let Caller::Delivery(number) = truck.caller {
            delivery(site, number, truck, &mut life.actors);
        }
    }
    life
}

#[cfg(test)]
mod tests {
    use opendc_sim::campus::{CREW_ARRIVAL_MINUTES, CREW_LEAVING_MINUTES};
    use opendc_sim::server::Design;
    use opendc_sim::{Command, NewGame, TICKS_PER_DAY};

    /// How long before an order is due that its truck is first seen.
    const UNLOADING_MINUTES: u64 = CREW_ARRIVAL_MINUTES as u64 + CARRY_MINUTES;

    use super::*;
    use crate::mods;

    fn registry() -> Registry {
        mods::load_bundled().unwrap().0.registry
    }

    fn ordered_connection() -> (GameState, u64) {
        let registry = registry();
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 100,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 1,
            region: "base:region/na".parse().unwrap(),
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
        let registry = registry();
        while game.tick() < tick {
            game.step(&registry);
        }
        observe(&registry, game, 0.0)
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
        // Westward along the near side, which is on the right of the road.
        assert!(first.0 > nearer.0 && nearer.0 > parked.0);
        assert!(first.1 > parked.1, "it drives up in the road");
        assert_eq!(parked.1, still.1);
        assert!(
            game.campus()
                .is_pull_over((parked.0 as i32, parked.1 as i32))
        );
    }

    #[test]
    fn a_truck_brings_an_order_and_leaves() {
        let registry = registry();
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 100,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 1,
            region: "base:region/na".parse().unwrap(),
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
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 100,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 1,
            region: "base:region/na".parse().unwrap(),
        };
        let game = GameState::new(&registry, &options).unwrap();
        assert!(observe(&registry, &game, 0.5).actors.is_empty());
    }

    fn order(game: &mut GameState, registry: &Registry, name: &str) {
        let id = "base:server_design/web".parse().unwrap();
        let preset = &registry.server_design[&id].spec;
        let design = Design::from_preset(registry, preset).unwrap();
        let command = Command::OrderServers {
            name: name.into(),
            design,
            count: 1,
        };
        game.apply(registry, &command).unwrap();
    }

    fn truck_places(life: &SiteLife) -> Vec<Point> {
        life.actors
            .iter()
            .filter(|a| matches!(a.look, Look::Truck(..)))
            .map(|a| a.at)
            .collect()
    }

    /// Through a busy spell with every kind of truck, no two are ever in the
    /// same place and none jumps.
    #[test]
    fn trucks_line_up_without_running_into_each_other() {
        let registry = registry();
        let (mut game, ready) = ordered_connection();
        for name in ["One", "Two", "Three"] {
            order(&mut game, &registry, name);
        }
        let due = game.shop().orders()[0].arrives_tick;
        assert!(due < ready);
        while game.tick() < due - 75 {
            game.step(&registry);
        }
        // Building work calls the builders just before the deliveries.
        let command = Command::LayFloor {
            area: opendc_data::geom::Rect::new(17, 28, 6, 1),
            kind: "base:flooring/concrete".parse().unwrap(),
        };
        game.apply(&registry, &command).unwrap();

        let mut before: Vec<(Caller, Point)> = Vec::new();
        let (mut most_waiting, mut most_parked) = (0, 0);
        while game.tick() < due + 200 {
            game.step(&registry);
            let lane = Lane::of(game.campus());
            let street = game.street();
            let mut places = Vec::new();
            for quarter in 0..4 {
                let now = game.tick() as f64 + f64::from(quarter) / 4.0;
                places = street
                    .trucks()
                    .iter()
                    .map(|t| {
                        let pose = street::pose(street, t, now);
                        (t.caller, lane.point(pose.along, pose.out))
                    })
                    .collect();
                for (i, &(a, at)) in places.iter().enumerate() {
                    if let Some(&(_, was)) = before.iter().find(|(c, _)| *c == a) {
                        let moved = (at.0 - was.0).hypot(at.1 - was.1);
                        assert!(moved < 1.0, "{a:?} jumped {moved} at {now}");
                    }
                    // Trucks that have come to a stand keep clear of one
                    // another. Moving ones may brush past.
                    for &(b, other) in &places[..i] {
                        let standing = |c| {
                            let truck = street.truck(c).unwrap();
                            let rolled = truck.moved_up_tick.is_none_or(|t| now - t as f64 >= 4.0);
                            street::pose(street, truck, now).parked
                                || street.place_in_line(c).is_some()
                                    && truck.leaving_tick.is_none()
                                    && rolled
                        };
                        let gap = (at.0 - other.0).abs().max((at.1 - other.1).abs() * 2.0);
                        assert!(
                            !(standing(a) && standing(b)) || gap > 0.9,
                            "{a:?} and {b:?} overlap at {now}: {at:?} {other:?}"
                        );
                    }
                }
                before.clone_from(&places);
            }
            drop(places);
            let waiting = street.line_length().saturating_sub(1);
            let parked = street.trucks().iter().filter(|t| t.space.is_some()).count();
            most_waiting = most_waiting.max(waiting);
            most_parked = most_parked.max(parked);
            observe(&registry, &game, 0.5);
        }
        assert!(most_waiting >= 2, "{most_waiting}");
        assert!(most_parked >= 2, "{most_parked}");
        assert!(game.shop().orders().is_empty());
    }

    #[test]
    fn nobody_leaves_a_waiting_truck() {
        let registry = registry();
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 100,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 1,
            region: "base:region/na".parse().unwrap(),
        };
        let mut game = GameState::new(&registry, &options).unwrap();
        order(&mut game, &registry, "One");
        order(&mut game, &registry, "Two");
        let due = game.shop().orders()[0].arrives_tick;
        let life = at(&mut game, due - 35);
        assert_eq!(truck_places(&life).len(), 2);
        let people = life
            .actors
            .iter()
            .filter(|a| matches!(a.look, Look::Worker(..)))
            .count();
        assert_eq!(people, 2, "only the truck at the front unloads");
    }

    #[test]
    fn builders_walk_from_one_job_to_the_next() {
        let registry = registry();
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 100,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 1,
            region: "base:region/na".parse().unwrap(),
        };
        let mut game = GameState::new(&registry, &options).unwrap();
        // One job west of the room and one east of it.
        for x in [17, 30] {
            let command = Command::LayFloor {
                area: opendc_data::geom::Rect::new(x, 35, 1, 1),
                kind: "base:flooring/concrete".parse().unwrap(),
            };
            game.apply(&registry, &command).unwrap();
        }
        let mut before: Vec<Point> = Vec::new();
        let mut longest = 0.0_f32;
        let mut went_round = false;
        while game.campus().crew().is_some() || game.campus().queue().len() > 0 {
            game.step(&registry);
            for quarter in 0..4_u8 {
                let life = observe(&registry, &game, f32::from(quarter) / 4.0);
                let people: Vec<Point> = life
                    .actors
                    .iter()
                    .filter(|a| matches!(a.look, Look::Worker(..)))
                    .map(|a| a.at)
                    .collect();
                if people.len() == before.len() {
                    for (a, b) in people.iter().zip(&before) {
                        longest = longest.max((a.0 - b.0).hypot(a.1 - b.1));
                    }
                }
                let indoors =
                    |p: &Point| (19.0..29.0).contains(&p.0) && (29.0..37.0).contains(&p.1);
                assert!(!people.iter().any(indoors), "through a wall: {people:?}");
                went_round |= people
                    .iter()
                    .any(|p| (22.0..26.0).contains(&p.0) && p.1 > 36.9);
                before = people;
            }
        }
        // Nobody goes more than a few tiles between two glances, though a
        // short job makes them hurry.
        assert!(longest < 2.0, "{longest}");
        assert!(went_round);
    }
}
