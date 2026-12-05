//! The lab: a room with desks and benches, researchers at the desks, test
//! servers on the floor, and the projects they work out between them.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::StaffJob;
use opendc_data::geom::Tile;
use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Event, Ground};
use crate::campus::Campus;
use crate::plant::{Plant, PowerFlow, room_of};
use crate::server::Trust;
use crate::{CommandError as E, Money};

const DAYS_PER_YEAR: u128 = 365;

/// A researcher whose power is this does a project's day of work in a day.
pub const POINTS_A_DAY: u32 = 100;

/// A test server in the lab speeds work up by this many percent each, up to
/// [`MOST_SERVER_PERCENT`].
pub const SERVER_PERCENT: u32 = 10;
pub const MOST_SERVER_PERCENT: u32 = 50;

/// What the lab has done and what it is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Projects {
    /// The projects finished.
    done: BTreeSet<Id>,
    /// Points of work put into projects that were started, and not finished.
    /// A project that was started once and stopped keeps its points, and its
    /// fee is not paid again.
    progress: BTreeMap<Id, u32>,
    /// The projects being worked on, in the order they were started.
    active: Vec<Id>,
    /// The points of work done in the last day.
    last_points: u32,
    /// What each researcher worked on, oldest first.
    #[serde(default)]
    log: Vec<LogEntry>,
}

/// Entries kept in the researchers' log, oldest dropped first.
pub const LOG_KEPT: usize = 80;

/// A spell of one researcher's work on one project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// The researcher, by employee number.
    pub researcher: u32,
    pub project: Id,
    /// The first and last day of the spell.
    pub began: Date,
    pub last: Date,
    /// Days worked in it.
    pub days: u32,
    /// Whether the project was finished at the end of it.
    pub finished: bool,
    /// The day of the game the spell last went on, to tell whether the next
    /// day carries it on.
    day: u32,
}

/// The room that serves as the lab, and what it has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lab {
    /// A tile of the room, or none if there is no furniture at all.
    pub room: Option<Tile>,
    pub seats: u32,
    pub benches: u32,
    /// Test servers running in the room that are not serving clients.
    pub servers: u32,
    /// What all the desks and benches cost a month, in the lab or not.
    pub monthly: Money,
}

impl Lab {
    /// Whether the room has a desk and a bench, which makes it a lab.
    pub fn is_lab(&self) -> bool {
        self.seats > 0 && self.benches > 0
    }
}

/// What a project is doing right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Done,
    /// Under way, with the percent done.
    Working(u32),
    /// Started, but the lab does not have what it needs today, or there is no
    /// free bench for it.
    Waiting(u32),
    /// Stopped part way, with the percent done.
    Stopped(u32),
    /// Not started, and something it follows is not done.
    Blocked,
    Open,
}

impl Business {
    /// What suppliers go by with this company.
    pub fn trust(&self, registry: &Registry) -> Trust {
        if self.all_unlocked {
            return Trust::new(u32::MAX, u64::MAX);
        }
        let done = registry
            .research
            .keys()
            .enumerate()
            .filter(|(at, id)| *at < 64 && self.research.done.contains(*id))
            .fold(0u64, |bits, (at, _)| bits | 1 << at);
        Trust::new(self.reputation(), done)
    }

    /// Whether a project is done. In a sandbox all of them are.
    pub fn researched(&self, project: &Id) -> bool {
        self.all_unlocked || self.research.done.contains(project)
    }

    /// The projects being worked on, in the order they were started.
    pub fn research_active(&self) -> &[Id] {
        &self.research.active
    }

    /// The points of work done in the last day.
    pub fn research_points(&self) -> u32 {
        self.research.last_points
    }

    /// Where a project stands.
    pub fn project_standing(&self, registry: &Registry, project: &Id, lab: &Lab) -> Standing {
        let Some(entry) = registry.research.get(project) else {
            return Standing::Open;
        };
        if self.researched(project) {
            return Standing::Done;
        }
        let percent = |points: u32| {
            let all = u64::from(entry.spec.work_days) * u64::from(POINTS_A_DAY);
            (u64::from(points) * 100 / all.max(1)).min(99) as u32
        };
        let has = self.research.progress.get(project).copied();
        if let Some(points) = has {
            if self.research.active.contains(project) {
                let working = self.workable(registry, lab).contains(project);
                return if working {
                    Standing::Working(percent(points))
                } else {
                    Standing::Waiting(percent(points))
                };
            }
            return Standing::Stopped(percent(points));
        }
        if entry.spec.requires.iter().all(|r| self.researched(r)) {
            Standing::Open
        } else {
            Standing::Blocked
        }
    }

    /// The active projects that the lab can work on today: those with a bench
    /// to run on, and what each needs.
    fn workable(&self, registry: &Registry, lab: &Lab) -> Vec<Id> {
        if !lab.is_lab() {
            return Vec::new();
        }
        self.research
            .active
            .iter()
            .take(lab.benches as usize)
            .filter(|id| {
                registry.research.get(*id).is_some_and(|e| {
                    u32::from(e.spec.benches) <= lab.benches
                        && u32::from(e.spec.servers) <= lab.servers
                })
            })
            .cloned()
            .collect()
    }

    /// The points of work the researchers get done in a day, given the lab.
    pub fn daily_points(&self, registry: &Registry, lab: &Lab) -> u32 {
        if !lab.is_lab() {
            return 0;
        }
        let seated: u32 = self.seated(registry, lab).iter().map(|&(_, p)| p).sum();
        let faster = (lab.servers * SERVER_PERCENT).min(MOST_SERVER_PERCENT);
        seated * (100 + faster) / 100
    }

    /// The researchers at the lab's desks, the best first, by employee
    /// number with their power. Of equals, those hired first.
    fn seated(&self, registry: &Registry, lab: &Lab) -> Vec<(u32, u32)> {
        let mut powers: Vec<(u32, u32)> = self
            .staff
            .iter()
            .filter_map(|e| Some((e.number, registry.staff.get(&e.role)?)))
            .filter(|(_, s)| s.spec.job == StaffJob::Researcher)
            .map(|(n, s)| (n, u32::from(s.spec.power)))
            .collect();
        powers.sort_by_key(|a| std::cmp::Reverse(a.1));
        powers.truncate(lab.seats as usize);
        powers
    }

    /// What the researchers worked on, oldest first.
    pub fn research_log(&self) -> &[LogEntry] {
        &self.research.log
    }

    /// Notes a day's work by each seated researcher on each project, and
    /// which of them were finished.
    fn log_research(&mut self, date: Date, people: &[u32], projects: &[Id], finished: &[Id]) {
        let day = self.day;
        let log = &mut self.research.log;
        for &researcher in people {
            for project in projects {
                let done = finished.contains(project);
                let going = log
                    .iter_mut()
                    .rev()
                    .find(|e| e.researcher == researcher && e.project == *project && !e.finished);
                match going {
                    Some(entry) if entry.day + 1 == day => {
                        entry.last = date;
                        entry.days += 1;
                        entry.day = day;
                        entry.finished = done;
                    }
                    _ => log.push(LogEntry {
                        researcher,
                        project: project.clone(),
                        began: date,
                        last: date,
                        days: 1,
                        finished: done,
                        day,
                    }),
                }
            }
        }
        if log.len() > LOG_KEPT {
            let extra = log.len() - LOG_KEPT;
            log.drain(..extra);
        }
    }

    /// Looks over the rooms with desks and benches, and the servers in them.
    pub fn lab(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        power: &PowerFlow,
    ) -> Lab {
        let mut monthly = 0i64;
        let mut rooms: Vec<(Vec<Tile>, u32, u32)> = Vec::new();
        let mut counted: BTreeSet<Tile> = BTreeSet::new();
        for (tile, shelf) in campus.shelves() {
            let Some(entry) = registry.shelving.get(&shelf.kind) else {
                continue;
            };
            let spec = &entry.spec;
            if shelf.todo > 0 || (spec.seats == 0 && spec.bench == 0) {
                continue;
            }
            monthly += spec.monthly;
            if counted.contains(&tile) {
                continue;
            }
            let room = room_of(registry, campus, tile);
            counted.extend(room.iter().copied());
            let (mut seats, mut benches) = (0u32, 0u32);
            for &at in &room {
                let kind = campus.shelf(at).filter(|s| s.todo == 0);
                if let Some(spec) = kind.and_then(|s| registry.shelving.get(&s.kind)) {
                    seats += u32::from(spec.spec.seats);
                    benches += u32::from(spec.spec.bench);
                }
            }
            rooms.push((room, seats, benches));
        }
        // Rooms with both come first, then the one with the most in it. The
        // first of equals, by tile, wins.
        let best = rooms
            .iter()
            .max_by_key(|(room, seats, benches)| {
                (
                    *seats > 0 && *benches > 0,
                    seats + benches,
                    std::cmp::Reverse(room.first().copied()),
                )
            })
            .cloned();
        let mut lab = Lab {
            monthly: Money::from_units(monthly),
            ..Lab::default()
        };
        if let Some((room, seats, benches)) = best {
            lab.room = room.first().copied();
            lab.seats = seats;
            lab.benches = benches;
            let tiles: BTreeSet<Tile> = room.into_iter().collect();
            lab.servers = plant
                .gear()
                .filter(|(_, g)| matches!(g.kind, crate::plant::Kind::Server { .. }))
                .filter(|(id, g)| {
                    g.installed
                        && !g.health.hung
                        && power.running(*id)
                        && !self.members.contains_key(id)
                        && plant.tile_of(*id).is_some_and(|t| tiles.contains(&t))
                })
                .count() as u32;
        }
        lab
    }

    /// Starts work on a project, or takes up one that was stopped. Returns the
    /// fee, which is paid the first time only.
    pub(crate) fn start_research(
        &mut self,
        ground: &mut Ground<'_>,
        project: &Id,
    ) -> Result<Money, E> {
        let registry = ground.registry;
        let entry = registry.research.get(project).ok_or(E::UnknownItem)?;
        if self.researched(project) {
            return Err(E::AlreadyResearched);
        }
        if self.research.active.contains(project) {
            return Err(E::NothingToDo);
        }
        if !entry.spec.requires.iter().all(|r| self.researched(r)) {
            return Err(E::NeedsResearch);
        }
        if entry.spec.min_reputation > self.unlock_reputation() {
            return Err(E::NeedsReputation);
        }
        let power = ground.plant.power_flow(registry, ground.campus);
        let lab = self.lab(registry, ground.plant, ground.campus, &power);
        if !lab.is_lab() || u32::from(entry.spec.benches) > lab.benches {
            return Err(E::NeedsLab);
        }
        if self.research.active.len() >= lab.benches as usize {
            return Err(E::NoFreeBench);
        }
        let fee = if self.research.progress.contains_key(project) {
            Money::ZERO
        } else {
            self.research.progress.insert(project.clone(), 0);
            Money::from_units(entry.spec.cost)
        };
        self.research.active.push(project.clone());
        self.books.today.lab = self.books.today.lab.plus(fee);
        Ok(fee)
    }

    /// Takes a project off the benches. What was done is kept.
    pub(crate) fn stop_research(&mut self, project: &Id) -> Result<(), E> {
        let at = self.research.active.iter().position(|p| p == project);
        self.research.active.remove(at.ok_or(E::NothingToDo)?);
        Ok(())
    }

    /// A day in the lab: work, and the upkeep of the furniture.
    pub(super) fn research_day(&mut self, ground: &mut Ground<'_>) {
        let registry = ground.registry;
        let power = ground.plant.power_flow(registry, ground.campus);
        let lab = self.lab(registry, ground.plant, ground.campus, &power);

        // Upkeep, a twelfth of a year's by the month, charged by the day.
        let accrued = u128::from(
            lab.monthly
                .plus(self.amenity_monthly(registry, ground.campus))
                .cents()
                .max(0) as u64,
        ) * 12
            + u128::from(self.lab_owed);
        let due = Money::from_cents(i64::try_from(accrued / DAYS_PER_YEAR).unwrap_or(0));
        self.lab_owed = (accrued % DAYS_PER_YEAR) as u64;
        self.books.today.lab = self.books.today.lab.plus(due);
        ground.company.cash = ground.company.cash.minus(due);

        let working = self.workable(registry, &lab);
        let points = self.daily_points(registry, &lab);
        self.research.last_points = if working.is_empty() { 0 } else { points };
        if working.is_empty() || points == 0 {
            return;
        }
        let each = points / working.len() as u32;
        let mut extra = points % working.len() as u32;
        let people: Vec<u32> = self
            .seated(registry, &lab)
            .iter()
            .map(|&(n, _)| n)
            .collect();
        let mut finished = Vec::new();
        for project in working.clone() {
            let share = each + u32::from(extra > 0);
            extra = extra.saturating_sub(1);
            let Some(entry) = registry.research.get(&project) else {
                continue;
            };
            let need = u32::from(entry.spec.work_days) * POINTS_A_DAY;
            let done = self.research.progress.entry(project.clone()).or_insert(0);
            *done = done.saturating_add(share);
            if *done >= need {
                self.research.progress.remove(&project);
                self.research.active.retain(|p| *p != project);
                self.research.done.insert(project.clone());
                let name = registry.name_of(&project).unwrap_or_default().to_owned();
                self.tell(ground.date, "", &name, Event::ResearchDone);
                finished.push(project);
            }
        }
        self.log_research(ground.date, &people, &working, &finished);
    }
}
