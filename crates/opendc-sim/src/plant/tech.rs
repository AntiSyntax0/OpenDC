//! The technician who mounts equipment and runs cables, one task at a time, in
//! the order the jobs were given. Anything still waiting for parts, for the
//! builders or for a provider is passed over.

use opendc_data::Registry;
use opendc_data::defs::CoolingRole;
use opendc_data::geom::Tile;
use serde::{Deserialize, Serialize};

use super::{Component, End, Job, Kind, Link, Place, Plant, Stock, replacement};
use crate::campus::{
    CREW_ARRIVAL_MINUTES, CREW_DRIVE_MINUTES, CREW_LEAVING_MINUTES, Caller, Campus, CrewPhase,
    Piece, Street,
};
use crate::server::Slot;

pub const INSTALL_MINUTES_RACK: u16 = 45;
pub const INSTALL_MINUTES_PANEL: u16 = 3 * 60;
/// Setting down and connecting something heavy in the yard.
pub const INSTALL_MINUTES_YARD: u16 = 8 * 60;
const INSTALL_MINUTES_DEVICE: u16 = 10;
const SWAP_MINUTES: u16 = 20;
const RESTART_MINUTES: u16 = 15;
/// For each module that goes into a modular device.
const MODULE_MINUTES: u16 = 3;
const REPAIR_MINUTES: u16 = 20;
/// Shutting a server down before work inside it, and starting it again.
const SHUTDOWN_MINUTES: u16 = 15;
const CABLE_MINUTES: u16 = 4;
const CORD_MINUTES: u16 = 2;
const FEED_MINUTES: u16 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    /// Putting a piece of gear where it is to go.
    Install(u32),
    /// Running a cable.
    Cable(u32),
    /// A support ticket that needs hands on a machine.
    Ticket { number: u32, gear: u32 },
    /// Fitting a new drive in place of a dead one.
    Swap { gear: u32, slot: Slot },
    /// Looking after a piece of the power gear.
    Upkeep { gear: u32, job: Job },
    /// Putting a new cable where one is.
    Replace(u32),
    /// Testing a cable.
    TestCable(u32),
    /// Changing over to a cable that is waiting to take another's place.
    Recable(u32),
    /// Restarting a hung server by hand.
    Restart(u32),
    /// Changing a power supply or a fan.
    Repair { gear: u32, part: Component },
    /// Changing the modules of a modular switch or router.
    Refit(u32),
}

/// Something the technician finished that others need to hear of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    Ticket(u32),
    Swap { gear: u32, slot: Slot },
    Upkeep { gear: u32, job: Job },
    Tested(u32),
    Repair { gear: u32, part: Component },
}

/// One job: what the player asked for at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub number: u32,
    /// What is left to do, with the minutes each part of it still takes.
    pub tasks: Vec<(Task, u16)>,
}

/// What a hired technician can be good at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Trade {
    /// Mounting, drives, repairs and hands-on tickets.
    Hardware,
    /// Cables, switches and routers.
    Network,
    /// Power and cooling upkeep.
    Power,
    /// Answering clients.
    Support,
}

impl Trade {
    pub const ALL: [Self; 4] = [Self::Hardware, Self::Network, Self::Power, Self::Support];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The most a skill can reach.
pub const MAX_LEVEL: u8 = 5;

/// What a task asks of someone hired: the trade and the least level.
pub fn demand(task: Task) -> (Trade, u8) {
    match task {
        Task::Install(_) | Task::Ticket { .. } | Task::Swap { .. } | Task::Restart(_) => {
            (Trade::Hardware, 1)
        }
        Task::Repair { .. } => (Trade::Hardware, 2),
        Task::Cable(_) | Task::TestCable(_) => (Trade::Network, 1),
        Task::Replace(_) | Task::Recable(_) => (Trade::Network, 2),
        Task::Refit(_) => (Trade::Network, 3),
        Task::Upkeep { .. } => (Trade::Power, 2),
    }
}

/// A hired technician who can work this minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hand {
    pub number: u32,
    /// The level in each trade.
    pub levels: [u8; 4],
    /// What is left of their pace after tiredness, in thousandths.
    pub pace: u16,
}

/// A minute of work by a hired technician.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Worked {
    pub number: u32,
    pub trade: Trade,
}

/// A hired technician at a task, for as long as it is theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Helper {
    pub task: Task,
    pub at: Tile,
    pub from: Tile,
    pub moved_tick: u64,
}

/// The technician, while on or near the site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tech {
    /// Where they are going, working, or last worked.
    pub at: Tile,
    /// Where they walked there from. On the way in, the same as `at`.
    pub from: Tile,
    pub moved_tick: u64,
    pub phase: CrewPhase,
    /// Minutes spent arriving or leaving. Zero while working.
    pub minutes: u16,
}

impl Plant {
    /// The technician's jobs, oldest first.
    pub fn jobs(&self) -> impl Iterator<Item = &Work> {
        self.jobs.iter()
    }

    pub fn tech(&self) -> Option<&Tech> {
        self.tech.as_ref()
    }

    /// The hired technicians who are at work, by employee number.
    pub fn helpers(&self) -> impl Iterator<Item = (u32, &Helper)> {
        self.helpers.iter().map(|(&n, h)| (n, h))
    }

    fn has_task(&self, task: Task) -> bool {
        self.jobs
            .iter()
            .flat_map(|w| &w.tasks)
            .any(|&(t, _)| t == task)
    }

    pub(super) fn add_work(&mut self, registry: &Registry, tasks: Vec<super::Task>) {
        let tasks = tasks
            .into_iter()
            .map(|task| (task, self.minutes_for(registry, task)))
            .collect();
        let number = self.next_number();
        self.jobs.push_back(Work { number, tasks });
    }

    /// Adds a job of one task that comes with its own length.
    pub(super) fn add_timed_work(&mut self, task: Task, minutes: u16) {
        let number = self.next_number();
        self.jobs.push_back(Work {
            number,
            tasks: vec![(task, minutes)],
        });
    }

    fn minutes_for(&self, registry: &Registry, task: Task) -> u16 {
        match task {
            // These come with their own lengths.
            Task::Ticket { .. } | Task::Upkeep { .. } | Task::TestCable(_) => 0,
            Task::Swap { gear, .. } => {
                let live = self.changes_live(registry, gear, None);
                SWAP_MINUTES + if live { 0 } else { SHUTDOWN_MINUTES }
            }
            Task::Restart(_) => RESTART_MINUTES,
            // Reckoned before the work is queued, from what is to change.
            Task::Refit(gear) => {
                let adds = u16::try_from(self.refit_adds(gear).len()).unwrap_or(u16::MAX);
                SWAP_MINUTES.saturating_add(adds.saturating_mul(MODULE_MINUTES))
            }
            Task::Repair { gear, part } => {
                let live = self.changes_live(registry, gear, Some(part));
                REPAIR_MINUTES + if live { 0 } else { SHUTDOWN_MINUTES }
            }
            Task::Install(id) => match self.item(id).map(|g| &g.kind) {
                Some(Kind::Rack(_)) => INSTALL_MINUTES_RACK,
                Some(Kind::Panel(_)) => INSTALL_MINUTES_PANEL,
                Some(Kind::Unit(part)) => {
                    registry
                        .power_unit
                        .get(part)
                        .map_or(INSTALL_MINUTES_PANEL, |u| {
                            if u.spec.item.role.outdoors() {
                                INSTALL_MINUTES_YARD
                            } else {
                                INSTALL_MINUTES_PANEL
                            }
                        })
                }
                Some(Kind::Cooler(part)) => {
                    registry
                        .cooling_unit
                        .get(part)
                        .map_or(INSTALL_MINUTES_PANEL, |u| match u.spec.item.role {
                            CoolingRole::ExhaustFan => INSTALL_MINUTES_DEVICE,
                            // A rack's fittings are never installed by
                            // themselves.
                            CoolingRole::Manifold | CoolingRole::RearDoor => INSTALL_MINUTES_DEVICE,
                            CoolingRole::Humidifier
                            | CoolingRole::Dehumidifier
                            | CoolingRole::WallUnit
                            | CoolingRole::IndoorUnit
                            | CoolingRole::Evaporative => INSTALL_MINUTES_PANEL,
                            CoolingRole::Crac
                            | CoolingRole::InRow
                            | CoolingRole::InRowWater
                            | CoolingRole::Cdu
                            | CoolingRole::Condenser
                            | CoolingRole::Rooftop
                            | CoolingRole::Chiller
                            | CoolingRole::WaterChiller
                            | CoolingRole::Tower
                            | CoolingRole::DryCooler
                            | CoolingRole::Pump
                            | CoolingRole::Crah
                            | CoolingRole::WaterTank => INSTALL_MINUTES_YARD,
                        })
                }
                _ => INSTALL_MINUTES_DEVICE,
            },
            Task::Cable(id) | Task::Replace(id) | Task::Recable(id) => {
                let medium = self
                    .link(id)
                    .or_else(|| self.staged.get(&id).map(|s| &s.link))
                    .and_then(|l| registry.cable.get(&l.cable))
                    .map(|c| super::LinkClass::of(c.spec.item.medium));
                match medium {
                    Some(
                        super::LinkClass::Feed | super::LinkClass::Feeder | super::LinkClass::Pipe,
                    ) => FEED_MINUTES,
                    Some(super::LinkClass::Cord) => CORD_MINUTES,
                    _ => CABLE_MINUTES,
                }
            }
        }
    }

    /// Adds a job to see to a ticket at a machine.
    pub(crate) fn add_ticket_work(&mut self, number: u32, gear: u32, minutes: u16) {
        let task = Task::Ticket { number, gear };
        let job = self.next_number();
        self.jobs.push_back(Work {
            number: job,
            tasks: vec![(task, minutes)],
        });
    }

    /// Adds a job to fit a new drive.
    pub(crate) fn add_swap_work(&mut self, registry: &Registry, gear: u32, slot: Slot) {
        let task = Task::Swap { gear, slot };
        self.add_work(registry, vec![task]);
    }

    /// Adds a job to change a power supply or a fan.
    pub(crate) fn add_repair_work(&mut self, registry: &Registry, gear: u32, part: Component) {
        self.add_work(registry, vec![Task::Repair { gear, part }]);
    }

    pub fn has_repair_work(&self, gear: u32, part: Component) -> bool {
        let wanted = Task::Repair { gear, part };
        self.jobs
            .iter()
            .any(|w| w.tasks.iter().any(|&(t, _)| t == wanted))
    }

    /// Adds a job to restart a hung server, ahead of everything else.
    pub(crate) fn add_restart_work(&mut self, gear: u32) {
        let number = self.next_number();
        self.jobs.push_front(Work {
            number,
            tasks: vec![(Task::Restart(gear), RESTART_MINUTES)],
        });
    }

    pub(crate) fn has_swap_work(&self, gear: u32, slot: Slot) -> bool {
        let wanted = Task::Swap { gear, slot };
        self.jobs
            .iter()
            .any(|w| w.tasks.iter().any(|&(t, _)| t == wanted))
    }

    /// Calls off the job of fitting a drive.
    pub(crate) fn drop_swap_work(&mut self, gear: u32, slot: Slot) {
        self.drop_task(Task::Swap { gear, slot });
    }

    /// Takes one of a kind of spare, if there is one.
    pub(crate) fn take_spare(&mut self, stock: &Stock) -> bool {
        let Some(count) = self.spares.get_mut(stock) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            self.spares.remove(stock);
        }
        true
    }

    /// Calls off the work on a ticket.
    pub(crate) fn drop_ticket_work(&mut self, number: u32) {
        for work in &mut self.jobs {
            work.tasks
                .retain(|&(t, _)| !matches!(t, Task::Ticket { number: n, .. } if n == number));
        }
        self.jobs.retain(|w| !w.tasks.is_empty());
    }

    pub(super) fn drop_task(&mut self, task: Task) {
        for work in &mut self.jobs {
            work.tasks.retain(|&(t, _)| t != task);
        }
        self.jobs.retain(|w| !w.tasks.is_empty());
    }

    /// Why a task cannot be done yet, if something stands in its way.
    pub fn waits_for(&self, campus: &Campus, task: Task) -> Option<Wait> {
        // What is in a rack that is being moved waits for the rack.
        let up = |id: u32| self.item(id).is_some_and(|g| g.installed);
        let installed = |id: u32| up(id) && self.rack_of(id).is_none_or(up);
        match task {
            Task::Ticket { gear, .. }
            | Task::Swap { gear, .. }
            | Task::Upkeep { gear, .. }
            | Task::Restart(gear)
            | Task::Repair { gear, .. } => (!installed(gear)).then_some(Wait::Equipment),
            Task::TestCable(_) => None,
            Task::Refit(gear) => {
                if !installed(gear) {
                    Some(Wait::Equipment)
                } else {
                    let ready = self.refit_of(gear).is_some_and(|r| r.has_parts);
                    (!ready).then_some(Wait::Parts)
                }
            }
            Task::Replace(id) => {
                let spare = self.spares.contains_key(&replacement(self.link(id)?));
                (!spare).then_some(Wait::Parts)
            }
            Task::Install(id) => match self.item(id)?.place {
                Place::Floor { tile, .. } => {
                    let built = campus.floor(tile).is_some_and(|f| f.todo == 0);
                    (!built).then_some(Wait::Builders)
                }
                Place::Wall { tile, side } => {
                    let edge = side.edge_of(tile);
                    let built = campus.wall(edge).is_some_and(|w| w.todo == 0)
                        && campus.todo(Piece::Floor(tile)) == 0;
                    (!built).then_some(Wait::Builders)
                }
                Place::Rack { rack, .. } | Place::Side { rack, .. } => {
                    (!installed(rack)).then_some(Wait::Equipment)
                }
                Place::Roof { tile, .. } => {
                    let built = campus.floor(tile).is_some_and(|f| f.todo == 0);
                    (!built).then_some(Wait::Builders)
                }
                Place::Yard { .. } | Place::Store => None,
            },
            Task::Cable(id) => self.cable_wait(campus, self.link(id)?),
            Task::Recable(id) => self.recable_wait(campus, id),
        }
    }

    /// What a cable that is to be run is waiting for.
    pub(super) fn cable_wait(&self, campus: &Campus, link: &Link) -> Option<Wait> {
        // What is in a rack that is being moved waits for the rack.
        let up = |id: u32| self.item(id).is_some_and(|g| g.installed);
        let installed = |id: u32| up(id) && self.rack_of(id).is_none_or(up);
        if !link.has_parts {
            return Some(Wait::Parts);
        }
        for end in [link.a, link.b] {
            match end {
                End::Uplink { hookup, .. } | End::Utility { hookup } => {
                    if campus.hookup(hookup).is_none_or(|h| h.active.is_none()) {
                        return Some(Wait::Provider);
                    }
                }
                _ => {
                    if !end.gear().is_some_and(installed) {
                        return Some(Wait::Equipment);
                    }
                }
            }
        }
        (!Self::trays_built(campus, link)).then_some(Wait::Builders)
    }

    /// The first task that can be done now, that no hired technician has.
    fn next_task(&self, campus: &Campus) -> Option<Task> {
        self.next_where(campus, None, |_| true)
    }

    /// Keeps tasks for some of the hired people, by employee number, until
    /// [`Plant::release_work`]. Nobody else takes them, the owner's own
    /// technician included.
    pub(crate) fn hold_work(&mut self, held: Vec<(Task, Vec<u32>)>) {
        self.held = held;
    }

    pub(crate) fn release_work(&mut self) {
        self.held.clear();
    }

    /// Whether someone may take a task: anyone, unless it is held for others.
    /// `None` is the owner's technician.
    fn may_take(&self, task: Task, who: Option<u32>) -> bool {
        self.held
            .iter()
            .find(|(t, _)| *t == task)
            .is_none_or(|(_, people)| who.is_some_and(|n| people.contains(&n)))
    }

    fn next_where(
        &self,
        campus: &Campus,
        who: Option<u32>,
        fits: impl Fn(Task) -> bool,
    ) -> Option<Task> {
        let ready = || {
            self.jobs
                .iter()
                .flat_map(|w| &w.tasks)
                .map(|&(task, _)| task)
                .filter(|&task| {
                    fits(task)
                        && self.may_take(task, who)
                        && !self.helpers.values().any(|h| h.task == task)
                        && self.waits_for(campus, task).is_none()
                })
        };
        // A cable that was pulled early for a change is out until the one to
        // take over from it is in, so that comes before anything.
        let urgency = |task| match task {
            Task::Recable(id) => Some(self.recable_urgency(id)),
            _ => None,
        };
        if let Some(task) = ready().find(|&t| urgency(t) == Some(0)) {
            return Some(task);
        }
        let first = ready().next()?;
        if urgency(first).is_none() {
            return Some(first);
        }
        // Among changes of cable, the order is the one with least time out.
        ready()
            .filter(|&t| urgency(t).is_some())
            .min_by_key(|&t| urgency(t))
    }

    /// Where the work of a task is done.
    pub fn task_tile(&self, campus: &Campus, task: Task) -> Option<Tile> {
        match task {
            Task::Install(id)
            | Task::Ticket { gear: id, .. }
            | Task::Swap { gear: id, .. }
            | Task::Upkeep { gear: id, .. }
            | Task::Restart(id)
            | Task::Repair { gear: id, .. }
            | Task::Refit(id) => self.tile_of(id),
            Task::Cable(id) | Task::Replace(id) | Task::TestCable(id) | Task::Recable(id) => {
                let link = self
                    .link(id)
                    .or_else(|| self.staged.get(&id).map(|s| &s.link))?;
                [link.a, link.b].into_iter().find_map(|end| match end {
                    End::Uplink { hookup, .. } => campus.indoor_end(hookup),
                    // A feed is wired in at the panel.
                    _ => end.gear().and_then(|g| self.tile_of(g)),
                })
            }
        }
    }

    /// The task in hand, while the technician is working.
    pub fn current_task(&self, campus: &Campus) -> Option<Task> {
        self.tech
            .filter(|t| t.phase == CrewPhase::Working)
            .and_then(|_| self.next_task(campus))
    }

    pub(crate) fn call_truck(&mut self, campus: &Campus, now: u64, street: &mut Street) {
        street.retain(now, |truck| {
            truck.caller != Caller::Technician || self.tech.is_some()
        });
        let Some(tile) = self
            .next_task(campus)
            .and_then(|task| self.task_tile(campus, task))
        else {
            return;
        };
        match &mut self.tech {
            None => {
                self.tech = Some(Tech {
                    at: tile,
                    from: tile,
                    moved_tick: now,
                    phase: CrewPhase::Arriving,
                    minutes: 0,
                });
                street.call(Caller::Technician);
            }
            Some(tech) if tech.phase == CrewPhase::Leaving => {
                if street.recall(Caller::Technician, now) {
                    tech.phase = CrewPhase::Arriving;
                    tech.minutes = CREW_ARRIVAL_MINUTES.saturating_sub(tech.minutes);
                    (tech.at, tech.from) = (tile, tile);
                }
            }
            Some(_) => {}
        }
    }

    /// One minute of the technician's time, after the trucks have moved.
    /// Returns anything finished in it that others need to hear of.
    pub(crate) fn step_tech(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        (now, hands): (u64, &[Hand]),
        street: &mut Street,
    ) -> (Vec<Done>, Vec<Worked>) {
        let mut done = Vec::new();
        let mut worked = Vec::new();
        let kept: Vec<u32> = self
            .helpers
            .iter()
            .filter(|(n, h)| {
                hands.iter().any(|x| x.number == **n) && self.has_task_now(campus, h.task)
            })
            .map(|(&n, _)| n)
            .collect();
        self.helpers.retain(|n, _| kept.contains(n));
        for hand in hands {
            let held = self.helpers.get(&hand.number).map(|h| h.task);
            let task = match held {
                Some(task) => task,
                None => {
                    let fits = |t: Task| {
                        let (trade, least) = demand(t);
                        hand.levels[trade.index()] >= least
                    };
                    let Some(task) = self.next_where(campus, Some(hand.number), fits) else {
                        continue;
                    };
                    let Some(tile) = self.task_tile(campus, task) else {
                        continue;
                    };
                    self.helpers.insert(
                        hand.number,
                        Helper {
                            task,
                            at: tile,
                            from: tile,
                            moved_tick: now,
                        },
                    );
                    task
                }
            };
            if let Some(tile) = self.task_tile(campus, task)
                && let Some(helper) = self.helpers.get_mut(&hand.number)
                && helper.at != tile
            {
                (helper.from, helper.at) = (helper.at, tile);
                helper.moved_tick = now;
            }
            let (trade, _) = demand(task);
            let level = u64::from(hand.levels[trade.index()].clamp(1, MAX_LEVEL));
            let pace = (100 + 25 * (level - 1)) * u64::from(hand.pace) / 1000;
            let minutes = now * pace / 100 - now.saturating_sub(1) * pace / 100;
            worked.push(Worked {
                number: hand.number,
                trade,
            });
            if let Some(finished) = self.work_on(registry, task, minutes as u16) {
                done.push(finished);
            }
        }
        done.extend(self.step_owner(registry, campus, now, street));
        (done, worked)
    }

    fn has_task_now(&self, campus: &Campus, task: Task) -> bool {
        self.has_task(task) && self.waits_for(campus, task).is_none()
    }

    /// One minute of the one technician who comes by truck.
    fn step_owner(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        now: u64,
        street: &mut Street,
    ) -> Option<Done> {
        let task = self.next_task(campus);
        let tile = task.and_then(|t| self.task_tile(campus, t));
        let Some(tech) = &mut self.tech else {
            return None;
        };
        if tech.phase == CrewPhase::Leaving {
            tech.minutes += 1;
            if tech.minutes >= CREW_LEAVING_MINUTES {
                self.tech = None;
            }
            return None;
        }
        let (Some(task), Some(tile)) = (task, tile) else {
            let not_there = street
                .truck(Caller::Technician)
                .is_none_or(|t| t.driven < CREW_DRIVE_MINUTES)
                || street.is_waiting(Caller::Technician);
            if tech.phase == CrewPhase::Arriving && not_there {
                street.remove(Caller::Technician, now);
                self.tech = None;
                return None;
            }
            let been = match tech.phase {
                CrewPhase::Arriving => CREW_ARRIVAL_MINUTES - tech.minutes,
                _ => 0,
            };
            (tech.phase, tech.minutes) = (CrewPhase::Leaving, been + 1);
            street.leave(Caller::Technician, now.saturating_sub(u64::from(been) + 1));
            return None;
        };
        if tech.phase == CrewPhase::Arriving {
            (tech.at, tech.from) = (tile, tile);
            let parked = street
                .truck(Caller::Technician)
                .is_some_and(|t| t.space.is_some());
            tech.minutes = if parked && tech.minutes >= CREW_DRIVE_MINUTES {
                tech.minutes + 1
            } else {
                street.progress(Caller::Technician)
            };
            if tech.minutes >= CREW_ARRIVAL_MINUTES {
                (tech.phase, tech.minutes) = (CrewPhase::Working, 0);
                tech.moved_tick = now;
            }
            return None;
        }
        if tech.at != tile {
            (tech.from, tech.at) = (tech.at, tile);
            tech.moved_tick = now;
        }
        self.work_on(registry, task, 1)
    }

    fn work_on(&mut self, registry: &Registry, task: Task, minutes: u16) -> Option<Done> {
        let left = self
            .jobs
            .iter_mut()
            .flat_map(|w| &mut w.tasks)
            .find(|(t, _)| *t == task);
        let (_, left) = left?;
        *left = left.saturating_sub(minutes);
        if *left > 0 {
            return None;
        }
        if self.still_settling(task) {
            let found = self.jobs.iter_mut().flat_map(|w| &mut w.tasks);
            for (_, left) in found.filter(|(t, _)| *t == task) {
                *left = 1;
            }
            return None;
        }
        self.drop_task(task);
        match task {
            Task::Install(id) => {
                if let Some(gear) = self.gear.get_mut(&id) {
                    gear.installed = true;
                }
            }
            Task::Cable(id) => {
                if let Some(link) = self.links.get_mut(&id) {
                    link.installed = true;
                }
            }
            Task::Replace(id) => self.cable_replaced(id),
            Task::Refit(id) => self.refitted(registry, id),
            Task::Recable(id) => self.recabled(id),
            Task::TestCable(id) => return Some(Done::Tested(id)),
            Task::Upkeep { gear, job } => return Some(Done::Upkeep { gear, job }),
            Task::Ticket { number, .. } => return Some(Done::Ticket(number)),
            Task::Swap { gear, slot } => return Some(Done::Swap { gear, slot }),
            Task::Restart(id) => {
                if let Some(gear) = self.gear.get_mut(&id) {
                    gear.health.hung = false;
                }
            }
            Task::Repair { gear, part } => return Some(Done::Repair { gear, part }),
        }
        None
    }
}

/// What a task is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Parts that are on a truck.
    Parts,
    /// Other equipment that is not in yet.
    Equipment,
    /// Floors, walls or trays that are not built yet.
    Builders,
    /// An internet line that is not in service yet.
    Provider,
}
