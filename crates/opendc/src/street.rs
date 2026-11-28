//! Where the trucks are on the road.
//!
//! The simulation says which truck is where in the line and who has which
//! parking space. Here that becomes a position in the pull-over lane, with the
//! driving, rolling up and passing in between. Traffic keeps to the right.

use opendc_data::geom::Tile;
use opendc_sim::campus::{BOARDING_MINUTES, CREW_DRIVE_MINUTES, Campus, Street, Truck};

use crate::site_life::{Heading, Point};

/// From one truck's place to the next, in tiles.
pub const SPACING: f32 = 1.8;
/// How far off a truck is first seen, in tiles.
const DRIVE_TILES: f32 = 16.0;
/// The time to move up a place in the line.
const ROLL_MINUTES: f64 = 4.0;
/// The time to pull forward from the front spot to a parking space.
const PULL_MINUTES: f64 = 7.0;
/// The tiles over which a truck moves between the pull-over lane and the road.
const MERGE_TILES: f32 = 1.5;

/// The side of the street where trucks stop. Positions are measured along it
/// from the front spot, forward being the way traffic goes, and out from it
/// toward the middle of the road.
#[derive(Clone, Copy, Debug)]
pub struct Lane {
    front: Point,
    forward: Point,
    /// From the road toward the roadside, where the doors are.
    kerb: Point,
}

impl Lane {
    pub fn of(campus: &Campus) -> Self {
        let (x, y) = campus.front_spot();
        let kerb = kerb(campus, (x, y));
        Self {
            front: (x as f32 + 0.5, y as f32 + 0.5),
            // With the kerb on the driver's right.
            forward: (kerb.1, -kerb.0),
            kerb,
        }
    }

    pub fn point(&self, along: f32, out: f32) -> Point {
        (
            self.front.0 + self.forward.0 * along - self.kerb.0 * out,
            self.front.1 + self.forward.1 * along - self.kerb.1 * out,
        )
    }

    /// A point moved some tiles along the street.
    pub fn along(&self, (x, y): Point, tiles: f32) -> Point {
        (x + self.forward.0 * tiles, y + self.forward.1 * tiles)
    }

    /// Where people get out of a truck that stands this far along.
    pub fn door(&self, along: f32) -> Point {
        self.point(along, -0.38)
    }

    /// The way trucks face.
    pub fn heading(&self) -> Heading {
        (self.forward.0 as i32, self.forward.1 as i32)
    }
}

/// Which way the roadside lies from a place where trucks stop.
fn kerb(campus: &Campus, (x, y): Tile) -> Point {
    let carriageway = |t: Tile| campus.roads().iter().any(|r| r.contains(t));
    if campus.is_pull_over((x, y)) {
        for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
            if carriageway((x + dx, y + dy)) {
                return (-dx as f32, -dy as f32);
            }
        }
    }
    // With no lane of their own they stop on the road, at whichever side of it
    // they are on.
    match campus.roads().iter().find(|r| r.contains((x, y))) {
        Some(road) if road.width < road.height => {
            let side = if 2 * x + 1 > 2 * road.x + road.width {
                1.0
            } else {
                -1.0
            };
            (side, 0.0)
        }
        Some(road) => {
            let side = if 2 * y + 1 > 2 * road.y + road.height {
                1.0
            } else {
                -1.0
            };
            (0.0, side)
        }
        None => (0.0, -1.0),
    }
}

/// How far along a truck stands once it has stopped for good.
pub fn resting_place(truck: &Truck) -> f32 {
    truck
        .space
        .map_or(0.0, |space| SPACING * f32::from(space + 1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub along: f32,
    pub out: f32,
    /// Standing in a parking space.
    pub parked: bool,
}

/// Slow at both ends.
fn ease(f: f32) -> f32 {
    let f = f.clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}

/// How much of a move that began at `since` is still to come.
fn left_of(since: Option<u64>, minutes: f64, now: f64) -> f32 {
    since.map_or(0.0, |t| {
        (1.0 - (now - t as f64) / minutes).clamp(0.0, 1.0) as f32
    })
}

pub fn pose(street: &Street, truck: &Truck, now: f64) -> Pose {
    let moving = |along, out| Pose {
        along,
        out,
        parked: false,
    };
    let resting = resting_place(truck);
    if let Some(since) = truck.leaving_tick {
        let set_off = (since + u64::from(BOARDING_MINUTES)) as f64;
        if now >= set_off {
            // Gathering speed, out into the road and away.
            let t = ((now - set_off) / f64::from(CREW_DRIVE_MINUTES)) as f32;
            let gone = DRIVE_TILES * t * t;
            return moving(resting + gone, ease(gone / MERGE_TILES));
        }
    }
    if truck.driven < CREW_DRIVE_MINUTES {
        // It will stop behind whoever is in line, and whoever gets there first.
        let sooner = |other: &&Truck| {
            other.leaving_tick.is_none()
                && other.driven < CREW_DRIVE_MINUTES
                && other.driven >= truck.driven
        };
        let ahead = street
            .trucks()
            .iter()
            .take_while(|other| other.caller != truck.caller)
            .filter(sooner)
            .count()
            + street
                .trucks()
                .iter()
                .skip_while(|other| other.caller != truck.caller)
                .skip(1)
                .filter(sooner)
                .filter(|other| other.driven > truck.driven)
                .count();
        let target = -SPACING * (street.line_length() + ahead) as f32;
        // Slowing as it pulls up.
        let short = 1.0 - (f64::from(truck.driven) + now.fract()).min(30.0) / 30.0;
        let gap = DRIVE_TILES * (short * short) as f32;
        return moving(target - gap, ease(gap / (2.0 * MERGE_TILES)));
    }
    if let Some(place) = street.place_in_line(truck.caller) {
        let back = place as f32 + left_of(truck.moved_up_tick, ROLL_MINUTES, now);
        return moving(-SPACING * back, 0.0);
    }
    let left = if truck.leaving_tick.is_none() {
        left_of(truck.pulled_forward_tick, PULL_MINUTES, now)
    } else {
        0.0
    };
    let along = resting * ease(1.0 - left);
    // Parked trucks nearer the front are passed on the road side.
    let passing = street
        .trucks()
        .iter()
        .any(|other| other.space.is_some() && other.space < truck.space);
    let out = if passing {
        ease(along.min(resting - along) / MERGE_TILES * 1.5)
    } else {
        0.0
    };
    Pose {
        along,
        out,
        parked: left == 0.0 && truck.space.is_some() && truck.leaving_tick.is_none(),
    }
}
