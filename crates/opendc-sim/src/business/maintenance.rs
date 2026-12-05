//! Maintenance plans: rules that have the technicians service or check a kind
//! of equipment, or everything in a room, so many days apart, in a shift and
//! by a person or team. They are tools of the Engineer level of chores and
//! above; the Technician level keeps its upkeep automatic. Equipment that no
//! plan covers keeps the schedule of its own that 0.4.0 gave it.

use opendc_data::Registry;
use opendc_data::defs::{CoolingRole, UnitRole};
use opendc_data::geom::Tile;
use serde::{Deserialize, Serialize};

use super::Business;
use super::staff::{Assignee, Shift};
use crate::campus::Campus;
use crate::plant::{Care, Job, Plant, Sort, Task, room_of};
use crate::{CommandError as E, Complexity, Skill};

const DAY: u64 = crate::TICKS_PER_DAY as u64;

/// How long a job a plan gives to a person or a team waits for them before
/// anyone else may take it.
pub const PLAN_WAIT_MINUTES: u64 = 8 * 60;
/// The most plans there can be.
pub const MAX_MAINTENANCE_PLANS: usize = 32;
/// The shortest and longest time between jobs, in days.
pub const PLAN_DAYS: (u16, u16) = (7, 730);

/// A kind of equipment that wants looking after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Equipment {
    Generators,
    /// UPS units, battery cabinets and rack strips with batteries.
    Batteries,
    /// Transformers and transfer switches.
    Switchgear,
    /// Fuel and water tanks.
    Tanks,
    /// What cools a room or a row: computer room units, wall and in-row units
    /// and the like.
    RoomCooling,
    /// Chillers, towers, condensers and dry coolers.
    PlantCooling,
    Pumps,
}

impl Equipment {
    pub const ALL: [Self; 7] = [
        Self::Generators,
        Self::Batteries,
        Self::Switchgear,
        Self::Tanks,
        Self::RoomCooling,
        Self::PlantCooling,
        Self::Pumps,
    ];

    /// The kind that a piece of gear's upkeep makes it.
    pub fn of(sort: Sort) -> Self {
        match sort {
            Sort::Unit(UnitRole::Generator) => Self::Generators,
            Sort::Unit(UnitRole::Ups | UnitRole::BatteryCabinet) | Sort::RackUps => Self::Batteries,
            Sort::Unit(UnitRole::Transformer | UnitRole::TransferSwitch) => Self::Switchgear,
            Sort::Unit(UnitRole::FuelTank) | Sort::Cooler(CoolingRole::WaterTank) => Self::Tanks,
            Sort::Pump => Self::Pumps,
            Sort::Cooler(
                CoolingRole::Condenser
                | CoolingRole::Chiller
                | CoolingRole::WaterChiller
                | CoolingRole::Tower
                | CoolingRole::DryCooler,
            ) => Self::PlantCooling,
            Sort::Cooler(_) => Self::RoomCooling,
        }
    }
}

/// What a plan looks after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// Every piece of a kind, wherever it is.
    Kind(Equipment),
    /// Everything in the walled room that a tile is in.
    Room(Tile),
}

/// What a plan asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub target: Target,
    /// A service or a check.
    pub job: Job,
    /// Days between one and the next.
    pub every_days: u16,
    /// The shift in which the work is given out, or any time.
    pub shift: Option<Shift>,
    pub assignee: Assignee,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaintenancePlan {
    pub number: u32,
    pub rule: Rule,
}

/// A job that a plan gave out, until it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Given {
    gear: u32,
    job: Job,
    plan: u32,
    at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Maintenance {
    plans: Vec<MaintenancePlan>,
    given: Vec<Given>,
}

impl Maintenance {
    /// Someone has left: what was given to them goes to anyone.
    pub(super) fn forget_person(&mut self, number: u32) {
        for plan in &mut self.plans {
            if plan.rule.assignee == Assignee::Person(number) {
                plan.rule.assignee = Assignee::Anyone;
            }
        }
    }
}

/// When a job was last done to a piece of gear.
pub fn last_done(care: &Care, job: Job) -> Option<u64> {
    match job {
        Job::Service => care.serviced,
        _ => care.checked,
    }
}

/// What a plan's look at a moment comes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanReading {
    /// The gear it covers.
    pub gear: Vec<u32>,
    /// The soonest that its job is next due, in ticks. None if it covers
    /// nothing that has been in place a day.
    pub next_due: Option<u64>,
    /// How many are more than a day past due.
    pub overdue: u32,
}

impl Business {
    /// The maintenance plans, in the order they were made.
    pub fn maintenance_plans(&self) -> &[MaintenancePlan] {
        &self.maintenance.plans
    }

    /// Whether the plans are used: from the Engineer level of chores.
    pub fn plans_in_use(&self) -> bool {
        self.level_of(Skill::Chores) != Complexity::Technician
    }

    /// Makes a plan, or changes the one with the given number.
    pub(crate) fn save_maintenance_plan(
        &mut self,
        number: Option<u32>,
        rule: Rule,
    ) -> Result<(), E> {
        if !self.plans_in_use() {
            return Err(E::NothingToDo);
        }
        let days = PLAN_DAYS.0..=PLAN_DAYS.1;
        if !days.contains(&rule.every_days) || matches!(rule.job, Job::Repair | Job::Test) {
            return Err(E::BadPlan);
        }
        if let Assignee::Person(n) = rule.assignee
            && self.staff.iter().all(|e| e.number != n)
        {
            return Err(E::NothingToDo);
        }
        match number {
            Some(number) => {
                let plan = self
                    .maintenance
                    .plans
                    .iter_mut()
                    .find(|p| p.number == number);
                let plan = plan.ok_or(E::NothingToDo)?;
                if plan.rule == rule {
                    return Err(E::NothingToDo);
                }
                plan.rule = rule;
            }
            None => {
                if self.maintenance.plans.len() >= MAX_MAINTENANCE_PLANS {
                    return Err(E::TooMuchAtOnce);
                }
                let number = self.next_number();
                self.maintenance
                    .plans
                    .push(MaintenancePlan { number, rule });
            }
        }
        Ok(())
    }

    pub(crate) fn delete_maintenance_plan(&mut self, number: u32) -> Result<(), E> {
        let at = self
            .maintenance
            .plans
            .iter()
            .position(|p| p.number == number);
        self.maintenance.plans.remove(at.ok_or(E::NothingToDo)?);
        self.maintenance.given.retain(|g| g.plan != number);
        Ok(())
    }

    /// The gear that a rule covers: installed, looked after by our own
    /// technicians, and of a sort that takes its job.
    pub fn rule_gear(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        rule: &Rule,
    ) -> Vec<u32> {
        let room = match rule.target {
            Target::Room(tile) => Some(room_of(registry, campus, tile)),
            Target::Kind(_) => None,
        };
        plant
            .gear()
            .filter(|(_, g)| g.installed && !g.care.contract)
            .filter_map(|(id, g)| Some((id, Plant::care_sort(registry, g)?)))
            .filter(|&(_, sort)| sort.takes(rule.job))
            .filter(|&(id, sort)| match (&rule.target, &room) {
                (Target::Kind(kind), _) => Equipment::of(sort) == *kind,
                (Target::Room(_), Some(room)) => {
                    plant.tile_of(id).is_some_and(|t| room.contains(&t))
                }
                (Target::Room(_), None) => false,
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// Each plan in use, with the gear it covers.
    fn planned(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
    ) -> Vec<(&MaintenancePlan, Vec<u32>)> {
        if !self.plans_in_use() {
            return Vec::new();
        }
        self.maintenance
            .plans
            .iter()
            .map(|p| (p, self.rule_gear(registry, plant, campus, &p.rule)))
            .collect()
    }

    /// The pieces of gear, and the jobs, that plans look after. Their own
    /// schedules give way to the plans.
    pub fn planned_jobs(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
    ) -> Vec<(u32, Job)> {
        self.planned(registry, plant, campus)
            .into_iter()
            .flat_map(|(p, gear)| gear.into_iter().map(move |g| (g, p.rule.job)))
            .collect()
    }

    /// Where a plan stands at a moment.
    pub fn plan_reading(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        rule: &Rule,
        now: u64,
    ) -> PlanReading {
        let gear = self.rule_gear(registry, plant, campus, rule);
        let every = u64::from(rule.every_days) * DAY;
        let mut reading = PlanReading::default();
        for &id in &gear {
            let Some(last) = plant.item(id).and_then(|g| last_done(&g.care, rule.job)) else {
                continue;
            };
            let due = last + every;
            reading.next_due = Some(reading.next_due.map_or(due, |d| d.min(due)));
            if now > due + DAY {
                reading.overdue += 1;
            }
        }
        reading.gear = gear;
        reading
    }

    /// The jobs the plans give out now: what is due, in each plan's shift.
    /// The plan's number comes with each.
    pub(crate) fn maintenance_due(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        now: u64,
    ) -> Vec<(u32, Job, u32)> {
        let minute = (now % DAY) as u32;
        let mut due: Vec<(u32, Job, u32)> = Vec::new();
        for (plan, gear) in self.planned(registry, plant, campus) {
            let rule = &plan.rule;
            if rule.shift.is_some_and(|s| !s.covers(minute)) {
                continue;
            }
            let every = u64::from(rule.every_days) * DAY;
            for id in gear {
                if plant.upkeep_job(id).is_some() || due.iter().any(|&(g, ..)| g == id) {
                    continue;
                }
                let last = plant.item(id).and_then(|g| last_done(&g.care, rule.job));
                if last.is_some_and(|at| now.saturating_sub(at) >= every) {
                    due.push((id, rule.job, plan.number));
                }
            }
        }
        due
    }

    /// A plan's job has been given to the technicians.
    pub(crate) fn note_given(&mut self, gear: u32, job: Job, plan: u32, now: u64) {
        self.maintenance.given.retain(|g| g.gear != gear);
        self.maintenance.given.push(Given {
            gear,
            job,
            plan,
            at: now,
        });
    }

    /// The tasks kept this minute for some of the hired people: tickets of a
    /// pinned kind that need hands on a machine, and the jobs of plans given
    /// to a person or a team, each for as long as it waits for them. Jobs
    /// that are done are forgotten.
    pub(crate) fn work_holds(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        now: u64,
    ) -> Vec<(Task, Vec<u32>)> {
        let tasks: Vec<Task> = plant
            .jobs()
            .flat_map(|w| &w.tasks)
            .map(|&(t, _)| t)
            .collect();
        self.maintenance.given.retain(|g| {
            tasks.contains(&Task::Upkeep {
                gear: g.gear,
                job: g.job,
            })
        });
        let mut held = Vec::new();
        for task in tasks {
            let to = match task {
                Task::Ticket { number, .. } => self
                    .tickets
                    .iter()
                    .find(|t| t.number == number)
                    .filter(|t| now < t.opened + super::staff::PIN_WAIT_MINUTES)
                    .map(|t| self.pin(&t.kind)),
                Task::Upkeep { gear, job } => self
                    .maintenance
                    .given
                    .iter()
                    .find(|g| g.gear == gear && g.job == job)
                    .filter(|g| now < g.at + PLAN_WAIT_MINUTES)
                    .and_then(|g| self.maintenance.plans.iter().find(|p| p.number == g.plan))
                    .map(|p| p.rule.assignee),
                _ => None,
            };
            if let Some(to) = to.filter(|&to| to != Assignee::Anyone) {
                held.push((task, self.assigned(registry, to)));
            }
        }
        held
    }

    /// Makes plans out of the schedules that pieces of gear have of their
    /// own: one for each kind of equipment and job, at the shortest interval
    /// among them, given to anyone at any time. Returns how many were made.
    pub(crate) fn import_schedules(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
    ) -> Result<u32, E> {
        if !self.plans_in_use() {
            return Err(E::NothingToDo);
        }
        let covered = self.planned_jobs(registry, plant, campus);
        let mut wanted: Vec<(Equipment, Job, u16)> = Vec::new();
        for (id, gear) in plant
            .gear()
            .filter(|(_, g)| g.installed && !g.care.contract)
        {
            let Some(sort) = Plant::care_sort(registry, gear) else {
                continue;
            };
            for (job, every) in [
                (Job::Service, gear.care.every),
                (Job::Check, gear.care.checks),
            ] {
                let Some(days) = every.days() else {
                    continue;
                };
                if !sort.takes(job) || covered.contains(&(id, job)) {
                    continue;
                }
                let (kind, days) = (Equipment::of(sort), days as u16);
                match wanted.iter_mut().find(|w| w.0 == kind && w.1 == job) {
                    // Pieces of a kind that differ go by the most careful.
                    Some(one) => one.2 = one.2.min(days),
                    None => wanted.push((kind, job, days)),
                }
            }
        }
        if wanted.is_empty() {
            return Err(E::NothingToDo);
        }
        if self.maintenance.plans.len() + wanted.len() > MAX_MAINTENANCE_PLANS {
            return Err(E::TooMuchAtOnce);
        }
        for &(kind, job, every_days) in &wanted {
            let number = self.next_number();
            self.maintenance.plans.push(MaintenancePlan {
                number,
                rule: Rule {
                    target: Target::Kind(kind),
                    job,
                    every_days,
                    shift: None,
                    assignee: Assignee::Anyone,
                },
            });
        }
        Ok(wanted.len() as u32)
    }
}

impl Business {
    /// Whether a piece of gear that plans cover is more than a week behind
    /// with what they ask for. None if no plan covers it.
    pub fn plans_behind(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        (id, now): (u32, u64),
    ) -> Option<bool> {
        let planned = self.planned(registry, plant, campus);
        behind_plans(plant, &planned, (id, now))
    }

    /// How many pieces of gear are more than a week behind with their
    /// upkeep, by the plans that cover them or else by their own schedules.
    pub fn count_behind(
        &self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        now: u64,
    ) -> u32 {
        let planned = self.planned(registry, plant, campus);
        plant
            .gear()
            .filter(|&(id, _)| {
                behind_plans(plant, &planned, (id, now))
                    .unwrap_or_else(|| plant.upkeep_overdue(registry, id, now))
            })
            .count() as u32
    }
}

fn behind_plans(
    plant: &Plant,
    planned: &[(&MaintenancePlan, Vec<u32>)],
    (id, now): (u32, u64),
) -> Option<bool> {
    let care = &plant.item(id)?.care;
    let mut covered = false;
    let mut behind = false;
    for (plan, gear) in planned {
        if !gear.contains(&id) {
            continue;
        }
        covered = true;
        let every = (u64::from(plan.rule.every_days) + 7) * DAY;
        behind |= last_done(care, plan.rule.job).is_some_and(|at| now.saturating_sub(at) > every);
    }
    covered.then_some(behind)
}
