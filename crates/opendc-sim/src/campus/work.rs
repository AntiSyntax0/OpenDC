//! The passage of time on site: the builders working through their jobs, and
//! providers finishing connections.
//!
//! The simulation only keeps what is needed to say where a crew is and what it
//! has done. How that looks is up to the game.

use opendc_data::geom::{Edge, Tile};
use serde::{Deserialize, Serialize};

use super::{Campus, TraySlot};

/// How long a crew's truck takes to drive up.
pub const CREW_DRIVE_MINUTES: u16 = 30;
/// The drive, then the walk from the truck to the job.
pub const CREW_ARRIVAL_MINUTES: u16 = 50;
/// The walk back and the drive away.
pub const CREW_LEAVING_MINUTES: u16 = CREW_ARRIVAL_MINUTES;
/// How long a provider's crew works at the end of an order: digging the
/// trench, fitting the connection and filling the trench in again.
pub const UTILITY_WORK_MINUTES: u16 = 8 * 60;

/// Something for the builders to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Piece {
    Floor(Tile),
    Wall(Edge),
    Tray(TraySlot),
}

impl Piece {
    /// A tile at or beside the piece.
    pub fn tile(self) -> Tile {
        match self {
            Self::Floor(tile) => tile,
            Self::Wall(edge) => (edge.x, edge.y),
            Self::Tray(slot) => slot.tile,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrewPhase {
    Arriving,
    Working,
    Leaving,
}

/// The builders, while they are on or near the site. There is one crew, which
/// does one job at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crew {
    /// The road tile where the truck stops.
    pub parked: Tile,
    /// The job it is on its way to, working on, or finished last.
    pub at: Piece,
    pub phase: CrewPhase,
    /// Minutes spent arriving or leaving. Zero while working.
    pub minutes: u16,
}

impl Campus {
    /// The builders' jobs, the one in hand first.
    pub fn queue(&self) -> impl ExactSizeIterator<Item = Piece> {
        self.queue.iter().copied()
    }

    pub fn crew(&self) -> Option<&Crew> {
        self.crew.as_ref()
    }

    /// The minutes of work left in a piece.
    pub fn todo(&self, piece: Piece) -> u16 {
        match piece {
            Piece::Floor(tile) => self.floors.get(&tile).map_or(0, |f| f.todo),
            Piece::Wall(edge) => self.walls.get(&edge).map_or(0, |w| w.todo),
            Piece::Tray(slot) => self.trays.get(&slot).map_or(0, |t| t.todo),
        }
    }

    /// Game minutes until the builders will have finished everything.
    pub fn minutes_of_building(&self) -> u64 {
        if self.queue.is_empty() {
            return 0;
        }
        let travel = match self.crew {
            Some(Crew {
                phase: CrewPhase::Working,
                ..
            }) => 0,
            Some(Crew {
                phase: CrewPhase::Arriving,
                minutes,
                ..
            }) => CREW_ARRIVAL_MINUTES - minutes,
            Some(Crew { minutes, .. }) => minutes,
            None => CREW_ARRIVAL_MINUTES,
        };
        let work: u64 = self.queue().map(|p| u64::from(self.todo(p))).sum();
        work + u64::from(travel)
    }

    /// The road tile closest to somewhere.
    pub fn nearest_road(&self, (x, y): Tile) -> Option<Tile> {
        self.roads
            .iter()
            .map(|r| {
                (
                    x.clamp(r.x, r.x + r.width - 1),
                    y.clamp(r.y, r.y + r.height - 1),
                )
            })
            .min_by_key(|&(rx, ry)| (rx.abs_diff(x) + ry.abs_diff(y), ry, rx))
    }

    pub(super) fn unschedule(&mut self, piece: Piece) {
        self.queue.retain(|&p| p != piece);
    }

    /// Puts a new or changed piece at the back of the queue, unless it takes
    /// no time.
    pub(super) fn schedule(&mut self, piece: Piece, minutes: u16) {
        self.unschedule(piece);
        if minutes > 0 {
            self.queue.push_back(piece);
        }
    }

    /// One minute on site.
    pub(crate) fn step(&mut self, now: u64) {
        self.step_builders();
        self.finish_orders(now);
    }

    fn step_builders(&mut self) {
        let Some(&job) = self.queue.front() else {
            // Nothing left to do: pack up and go.
            if let Some(crew) = &mut self.crew {
                if crew.phase != CrewPhase::Leaving {
                    // A crew still on its way turns back from where it is.
                    let been = match crew.phase {
                        CrewPhase::Arriving => CREW_ARRIVAL_MINUTES - crew.minutes,
                        _ => 0,
                    };
                    (crew.phase, crew.minutes) = (CrewPhase::Leaving, been);
                }
                crew.minutes += 1;
                if crew.minutes >= CREW_LEAVING_MINUTES {
                    self.crew = None;
                }
            }
            return;
        };
        if self.crew.is_none() {
            // Every site has a road, which was checked when it was loaded.
            let parked = self.nearest_road(job.tile()).unwrap_or_default();
            self.crew = Some(Crew {
                parked,
                at: job,
                phase: CrewPhase::Arriving,
                minutes: 0,
            });
        }
        let Some(crew) = &mut self.crew else {
            return;
        };
        if crew.phase == CrewPhase::Leaving {
            // Called back: the way in is as long as what was covered going.
            crew.phase = CrewPhase::Arriving;
            crew.minutes = CREW_ARRIVAL_MINUTES.saturating_sub(crew.minutes);
        }
        crew.at = job;
        match crew.phase {
            CrewPhase::Arriving => {
                crew.minutes += 1;
                if crew.minutes >= CREW_ARRIVAL_MINUTES {
                    (crew.phase, crew.minutes) = (CrewPhase::Working, 0);
                }
            }
            _ => self.work_on(job),
        }
    }

    fn work_on(&mut self, job: Piece) {
        let (todo, replaces) = match job {
            Piece::Floor(tile) => match self.floors.get_mut(&tile) {
                Some(f) => (&mut f.todo, Some(&mut f.replaces)),
                None => return self.unschedule(job),
            },
            Piece::Wall(edge) => match self.walls.get_mut(&edge) {
                Some(w) => (&mut w.todo, Some(&mut w.replaces)),
                None => return self.unschedule(job),
            },
            Piece::Tray(slot) => match self.trays.get_mut(&slot) {
                Some(t) => (&mut t.todo, None),
                None => return self.unschedule(job),
            },
        };
        *todo = todo.saturating_sub(1);
        if *todo == 0 {
            if let Some(replaces) = replaces {
                *replaces = None;
            }
            self.queue.pop_front();
        }
    }

    /// Whether the wall a connection enters through, and the floor behind it,
    /// have been built.
    fn ready_for_connection(&self, edge: Edge) -> bool {
        self.walls.get(&edge).is_some_and(|w| w.todo == 0)
            && edge
                .tiles()
                .iter()
                .any(|t| self.floors.get(t).is_some_and(|f| f.todo == 0))
    }

    /// Puts finished orders into service.
    fn finish_orders(&mut self, now: u64) {
        let due: Vec<u32> = self
            .hookups
            .iter()
            .filter(|(_, h)| h.pending.as_ref().is_some_and(|o| o.ready_tick <= now))
            .filter(|(_, h)| self.ready_for_connection(h.edge))
            .map(|(&id, _)| id)
            .collect();
        for id in due {
            if let Some(hookup) = self.hookups.get_mut(&id) {
                hookup.active = hookup.pending.take().map(|o| o.subscription);
                hookup.finished_tick = Some(now);
            }
        }
    }
}
