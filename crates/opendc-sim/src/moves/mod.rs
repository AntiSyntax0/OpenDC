//! Cutting an area and moving it. The new place is built first. Then, from the
//! time chosen, the technician moves one rack, panel or piece of backup power
//! at a time, so that not everything is down at once. Hardware is reused, and
//! each cable that has to change is run anew.
//!
//! A move is not started on a piece until the cables for that step are in the
//! store. What a whole move needs is worked out by doing it all on a copy of
//! the game, and ordered when the move is confirmed.

mod run;

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::geom::{Axis, Edge, Rect, Tile};
use serde::{Deserialize, Serialize};

use crate::blueprint::{AreaParts, Piece};
use crate::plant::{End, Facing, LinkSpec, Place};
use crate::{CommandError as E, Money, TICKS_PER_DAY};

pub use run::{MoveEdge, MoveLook};

/// Moves that can be waiting or under way at once.
pub const MAX_MOVES: usize = 8;
/// How far ahead the start of a move can be set, in days.
pub const MOST_DAYS_AHEAD: u64 = 120;
/// Days of notice before clients mind a planned move any less, and the days
/// beyond which more notice does no more good.
pub const NOTICE_DAYS: (u64, u64) = (3, 14);
/// How much less they mind it, in percent, at each of those.
const RELIEF: (u64, u64) = (20, 75);
/// What being told of a move costs a client's good will, out of 1,000.
const NEWS_UPSET: i64 = 10;
/// What the work of moving a rack, panel or piece of backup power costs, and
/// what each thing in a rack adds.
const LABOR_A_PIECE: Money = Money::from_units(50);
const LABOR_A_UNIT: Money = Money::from_units(10);

/// How much less clients mind downtime that they were told of this long ahead,
/// in percent.
pub fn notice_relief(days: u64) -> u8 {
    let (least, most) = NOTICE_DAYS;
    if days < least {
        return 0;
    }
    let along = days.min(most) - least;
    let relief = RELIEF.0 + (RELIEF.1 - RELIEF.0) * along / (most - least);
    u8::try_from(relief).unwrap_or(100)
}

/// Everything that is decided about a move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveRequest {
    pub name: String,
    /// The tiles chosen.
    pub tiles: Vec<Tile>,
    /// What of them goes.
    pub parts: AreaParts,
    /// Where the corner of the box round the tiles goes.
    pub to: Tile,
    /// Quarter turns, made after mirroring.
    pub turns: u8,
    pub mirrored: bool,
    /// Equipment in the order it is to be moved. What is not named follows in
    /// the order suggested.
    pub order: Vec<u32>,
    /// What cables that cross the edge of the area are to lead to, by their
    /// number. One not named is given what suits best, and one with nothing is
    /// not run again.
    pub edges: BTreeMap<u32, Option<End>>,
    /// Whether the old floor, walls, trays and shelving are removed once
    /// everything has left.
    pub remove_old: bool,
    /// The tick the moving starts at.
    pub start: u64,
    /// Whether the clients it takes down are told now.
    pub tell: bool,
}

impl MoveRequest {
    /// Whole days from a tick until the start.
    pub fn days_ahead(&self, now: u64) -> u64 {
        self.start.saturating_sub(now) / u64::from(TICKS_PER_DAY)
    }
}

/// Where the tiles of a box end up.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    from: Rect,
    to: Tile,
    turns: u8,
    mirrored: bool,
}

impl Shift {
    /// None without any tiles.
    pub fn new(request: &MoveRequest) -> Option<Self> {
        let tiles = &request.tiles;
        let corner = |pick: fn(i32, i32) -> i32| {
            let first = tiles.first()?;
            Some(
                tiles
                    .iter()
                    .fold(*first, |a, t| (pick(a.0, t.0), pick(a.1, t.1))),
            )
        };
        Some(Self {
            from: Rect::spanning(corner(i32::min)?, corner(i32::max)?),
            to: request.to,
            turns: request.turns % 4,
            mirrored: request.mirrored,
        })
    }

    pub fn tile(&self, (x, y): Tile) -> Tile {
        let (mut width, mut depth) = (self.from.width, self.from.height);
        let (mut x, mut y) = (x - self.from.x, y - self.from.y);
        if self.mirrored {
            x = width - 1 - x;
        }
        for _ in 0..self.turns {
            (x, y) = (depth - 1 - y, x);
            (width, depth) = (depth, width);
        }
        (self.to.0.saturating_add(x), self.to.1.saturating_add(y))
    }

    pub fn facing(&self, facing: Facing) -> Facing {
        let facing = if self.mirrored {
            crate::blueprint::mirrored_facing(facing)
        } else {
            facing
        };
        crate::blueprint::turned(facing, usize::from(self.turns))
    }

    /// A line between two tiles goes where the tiles on its sides go.
    pub fn edge(&self, edge: Edge) -> Edge {
        let [a, b] = edge.tiles().map(|t| self.tile(t));
        if a.0 == b.0 {
            Edge::new(a.0, a.1.max(b.1), Axis::X)
        } else {
            Edge::new(a.0.max(b.0), a.1, Axis::Y)
        }
    }

    pub fn place(&self, place: Place) -> Place {
        match place {
            Place::Floor { tile, facing } => Place::Floor {
                tile: self.tile(tile),
                facing: self.facing(facing),
            },
            Place::Yard { tile, facing } => Place::Yard {
                tile: self.tile(tile),
                facing: self.facing(facing),
            },
            Place::Wall { tile, side } => Place::Wall {
                tile: self.tile(tile),
                side: self.facing(side),
            },
            Place::Roof { tile, facing } => Place::Roof {
                tile: self.tile(tile),
                facing: self.facing(facing),
            },
            other => other,
        }
    }
}

/// One rack, panel or piece of backup power to be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveStep {
    pub gear: u32,
    pub to: Place,
    pub done: bool,
}

/// A move that has been confirmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaMove {
    pub name: String,
    pub start: u64,
    /// How much less the clients mind, in percent.
    pub relief: u8,
    pub told: bool,
    /// The clients it takes down.
    pub affected: BTreeSet<u32>,
    pub steps: Vec<MoveStep>,
    /// The step under way.
    pub going: Option<usize>,
    /// The cables there are to be once it is over.
    pub wanted: Vec<LinkSpec>,
    /// Cables there now that lead somewhere else afterwards, or nowhere. Each
    /// comes out when the first thing it is on is moved.
    pub replaced: BTreeSet<u32>,
    /// The structure of the new place, which has to be finished first.
    pub building: Vec<Piece>,
    /// What of the old structure is to go once all is moved.
    pub removing: Vec<Piece>,
    /// Racks whose space was on offer, which is held back until they have
    /// been moved.
    pub offered: BTreeSet<u32>,
    /// Why the next step is waiting, if something is in its way.
    pub waiting: Option<E>,
}

impl AreaMove {
    pub fn done(&self) -> usize {
        self.steps.iter().filter(|s| s.done).count()
    }

    pub fn is_started(&self) -> bool {
        self.going.is_some() || self.done() > 0
    }

    /// Whether it still has to move something.
    pub fn takes(&self, gear: u32) -> bool {
        self.steps.iter().any(|s| s.gear == gear && !s.done)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moves {
    moves: BTreeMap<u32, AreaMove>,
    last: u32,
}
