//! The passage of time on site: the builders working through their jobs, and
//! providers finishing connections.
//!
//! The simulation only keeps what is needed to say where a crew is and what it
//! has done. How that looks is up to the game.

use opendc_data::geom::{Edge, Tile};
use serde::{Deserialize, Serialize};

use super::{Caller, Campus, Order, Street, TraySlot};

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
    Shelf(Tile),
}

impl Piece {
    /// A tile at or beside the piece.
    pub fn tile(self) -> Tile {
        match self {
            Self::Floor(tile) | Self::Shelf(tile) => tile,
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
    /// The job it is on its way to, working on, or finished last.
    pub at: Piece,
    /// The job it walked to `at` from. On the way in, the same as `at`.
    pub from: Piece,
    /// When it set off from `from`.
    pub moved_tick: u64,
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
            Piece::Shelf(tile) => self.shelves.get(&tile).map_or(0, |s| s.todo),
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
            .chain(&self.pull_overs)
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

    /// Sends for the trucks that are wanted, and takes away those whose
    /// reason to come has been cancelled.
    pub(crate) fn call_trucks(&mut self, now: u64, street: &mut Street) {
        street.retain(now, |truck| match truck.caller {
            Caller::Provider(id) => self
                .hookups
                .get(&id)
                .is_some_and(|h| h.pending.is_some() || truck.leaving_tick.is_some()),
            Caller::Builders => self.crew.is_some(),
            Caller::Delivery(_) | Caller::Technician | Caller::Collection(_) => true,
        });
        for (&id, hookup) in &self.hookups {
            if hookup.pending.as_ref().is_some_and(|o| due_to_call(o, now)) {
                street.call(Caller::Provider(id));
            }
        }
        let Some(&job) = self.queue.front() else {
            return;
        };
        match &mut self.crew {
            None => {
                self.crew = Some(Crew {
                    at: job,
                    from: job,
                    moved_tick: now,
                    phase: CrewPhase::Arriving,
                    minutes: 0,
                });
                street.call(Caller::Builders);
            }
            // Called back before the truck has set off, they walk back to
            // work. Otherwise they finish leaving and come again.
            Some(crew) if crew.phase == CrewPhase::Leaving => {
                if street.recall(Caller::Builders, now) {
                    crew.phase = CrewPhase::Arriving;
                    crew.minutes = CREW_ARRIVAL_MINUTES.saturating_sub(crew.minutes);
                    (crew.at, crew.from) = (job, job);
                }
            }
            Some(_) => {}
        }
    }

    /// One minute on site, after the trucks have moved.
    pub(crate) fn step(&mut self, now: u64, street: &mut Street) {
        self.step_builders(now, street);
        self.step_orders(now, street);
    }

    fn step_builders(&mut self, now: u64, street: &mut Street) {
        let job = self.queue.front().copied();
        let Some(crew) = &mut self.crew else {
            return;
        };
        if crew.phase == CrewPhase::Leaving {
            crew.minutes += 1;
            if crew.minutes >= CREW_LEAVING_MINUTES {
                self.crew = None;
            }
            return;
        }
        let Some(job) = job else {
            // Nothing left to do: pack up and go.
            // A truck that has not reached the front spot has nobody to wait
            // for.
            let not_there = street
                .truck(Caller::Builders)
                .is_none_or(|t| t.driven < CREW_DRIVE_MINUTES)
                || street.is_waiting(Caller::Builders);
            if crew.phase == CrewPhase::Arriving && not_there {
                street.remove(Caller::Builders, now);
                self.crew = None;
                return;
            }
            // Whoever was still on the way over has less far to walk back.
            let been = match crew.phase {
                CrewPhase::Arriving => CREW_ARRIVAL_MINUTES - crew.minutes,
                _ => 0,
            };
            (crew.phase, crew.minutes) = (CrewPhase::Leaving, been + 1);
            street.leave(Caller::Builders, now.saturating_sub(u64::from(been) + 1));
            return;
        };
        match crew.phase {
            CrewPhase::Arriving => {
                (crew.at, crew.from) = (job, job);
                let parked = street
                    .truck(Caller::Builders)
                    .is_some_and(|t| t.space.is_some());
                // Called back, they only have to walk. Otherwise they come no
                // faster than their truck.
                crew.minutes = if parked && crew.minutes >= CREW_DRIVE_MINUTES {
                    crew.minutes + 1
                } else {
                    street.progress(Caller::Builders)
                };
                if crew.minutes >= CREW_ARRIVAL_MINUTES {
                    (crew.phase, crew.minutes) = (CrewPhase::Working, 0);
                    crew.moved_tick = now;
                }
            }
            _ => {
                if crew.at != job {
                    (crew.from, crew.at) = (crew.at, job);
                    crew.moved_tick = now;
                }
                self.work_on(job);
            }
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
            Piece::Shelf(tile) => match self.shelves.get_mut(&tile) {
                Some(s) => (&mut s.todo, None),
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

    /// Holds back orders whose crew is still on the way, and puts finished
    /// ones into service.
    fn step_orders(&mut self, now: u64, street: &mut Street) {
        for (&id, hookup) in &mut self.hookups {
            let Some(order) = &mut hookup.pending else {
                continue;
            };
            let caller = Caller::Provider(id);
            let there = street
                .truck(caller)
                .is_some_and(|t| t.leaving_tick.is_none() && t.space.is_some());
            if !there && due_to_call(order, now) {
                // Their work cannot start before they are out of the truck.
                let left = CREW_ARRIVAL_MINUTES - street.progress(caller);
                let soonest = now + u64::from(left) + u64::from(UTILITY_WORK_MINUTES);
                order.ready_tick = order.ready_tick.max(soonest);
            }
        }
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
                street.leave(Caller::Provider(id), now);
            }
        }
    }
}

/// Whether it is time for a provider to send its truck.
fn due_to_call(order: &Order, now: u64) -> bool {
    let ahead = u64::from(UTILITY_WORK_MINUTES + CREW_ARRIVAL_MINUTES);
    now + ahead > order.ready_tick
}
