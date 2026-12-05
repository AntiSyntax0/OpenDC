//! Looking after the power gear: scheduled servicing, test runs, repairs,
//! service contracts, and the faults that creep in when it is neglected. A
//! fault mostly hides until the gear is needed or looked at. See
//! docs/ELECTRICAL.md.

use opendc_data::defs::{CoolingRole, UnitRole};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Gear, Kind, Plant, Task};
use crate::Complexity;
use crate::command::CommandError as E;

const DAY: u64 = crate::TICKS_PER_DAY as u64;

/// A service contract's visits are this many days apart.
pub const VENDOR_EVERY_DAYS: u64 = 91;
/// How long a vendor takes to come and put a fault right, in minutes.
pub const VENDOR_FIX_MINUTES: u64 = 4 * 60;
/// How long a test of neglected gear cuts what it feeds, in minutes.
pub const TEST_DROP_MINUTES: u8 = 2;
/// Batteries start to wear out after this many days.
pub const BATTERY_LIFE_DAYS: u64 = 4 * 365;
/// What a faulty battery still holds, in percent.
pub const WEAK_BATTERY_PERCENT: u64 = 20;
/// The diesel a test run of a generator burns, in millilitres.
const TEST_RUN_ML: u64 = 3000;
/// Chances of a new fault in a day are out of this.
pub const CHANCE_OF: u32 = 100_000;

/// Cooling equipment is due for a service after this much wear, counted in
/// hundredths of a day of hard work.
pub const WEAR_DUE: u32 = 12_000;
/// For each this much wear beyond that, a unit loses a percent of what it can
/// do,
const WEAR_PER_PERCENT_LOST: u32 = 800;
/// and for each this much, draws a percent more.
const WEAR_PER_PERCENT_DRAWN: u32 = 1_200;
const MOST_LOST: u32 = 30;
const MOST_DRAWN: u32 = 20;
/// What a unit with a fault still does, in percent, until it stops.
pub(super) const FAULTY_PERCENT: u32 = 70;
/// The chance in a hundred that a unit with a fault stops on a given day.
const BREAK_PERCENT: u32 = 4;
/// What a cracked water tank loses each minute, in millilitres,
pub const WATER_LEAK_ML: u64 = 500;
/// and a leaking fuel tank.
pub const FUEL_LEAK_ML: u64 = 20;

/// How often our own technician services a piece of gear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Every {
    Off,
    Monthly,
    #[default]
    Quarterly,
    Yearly,
}

impl Every {
    pub const fn days(self) -> Option<u64> {
        match self {
            Self::Off => None,
            Self::Monthly => Some(30),
            Self::Quarterly => Some(91),
            Self::Yearly => Some(365),
        }
    }
}

/// A piece of upkeep that takes a technician.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Job {
    /// The scheduled inspection, which finds hidden faults.
    Service,
    /// A test run or load test, which finds them too, sooner done, and with
    /// neglected gear may cut what it feeds.
    Test,
    /// Puts a fault right. On gear with batteries it fits new ones.
    Repair,
    /// A quick look, which finds hidden faults and shows what condition the
    /// gear is in.
    Check,
}

fn monthly() -> Every {
    Every::Monthly
}

/// The upkeep of one piece of gear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Care {
    /// How often it is serviced,
    pub every: Every,
    /// and how often it is checked.
    #[serde(default = "monthly")]
    pub checks: Every,
    /// A vendor looks after it for a monthly fee.
    pub contract: bool,
    /// When it was last serviced. Unset until its first day in place.
    pub serviced: Option<u64>,
    /// When its batteries were new.
    pub batteries: Option<u64>,
    pub faulty: bool,
    /// Whether the fault has shown itself.
    pub known: bool,
    /// When a vendor will have put it right, or zero.
    pub vendor_due: u64,
    /// A cooling unit that has stopped for good until it is repaired.
    #[serde(default)]
    pub broken: bool,
    /// What a cooling unit has been through since its last service, in
    /// hundredths of a day of hard work.
    #[serde(default)]
    pub wear: u32,
    /// When it was last looked at,
    #[serde(default)]
    pub checked: Option<u64>,
    /// and the wear that was seen then.
    #[serde(default)]
    pub seen_wear: u32,
}

impl Default for Care {
    fn default() -> Self {
        Self {
            every: Every::default(),
            checks: monthly(),
            contract: false,
            serviced: None,
            batteries: None,
            faulty: false,
            known: false,
            vendor_due: 0,
            broken: false,
            wear: 0,
            checked: None,
            seen_wear: 0,
        }
    }
}

/// What is left of what a cooling unit can do with so much wear, in percent.
pub fn worn_output(wear: u32) -> u32 {
    100 - (wear.saturating_sub(WEAR_DUE) / WEAR_PER_PERCENT_LOST).min(MOST_LOST)
}

/// What a cooling unit with so much wear draws, in percent of what it would.
pub fn worn_draw(wear: u32) -> u32 {
    100 + (wear.saturating_sub(WEAR_DUE) / WEAR_PER_PERCENT_DRAWN).min(MOST_DRAWN)
}

/// What kind of looking after a piece of gear wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Unit(UnitRole),
    /// A power strip with a battery.
    RackUps,
    /// A chilled water pump.
    Pump,
    /// Any other piece of cooling equipment.
    Cooler(CoolingRole),
}

impl Sort {
    pub fn has_batteries(self) -> bool {
        matches!(
            self,
            Self::RackUps | Self::Unit(UnitRole::Ups | UnitRole::BatteryCabinet)
        )
    }

    /// Tanks only hold what is in them: there is nothing to service.
    pub fn is_tank(self) -> bool {
        matches!(
            self,
            Self::Unit(UnitRole::FuelTank) | Self::Cooler(CoolingRole::WaterTank)
        )
    }

    /// Whether it is cooling equipment that wears as it works.
    pub fn wears(self) -> bool {
        matches!(self, Self::Pump | Self::Cooler(_)) && !self.is_tank()
    }

    /// Whether a job is ever done to such a thing.
    pub fn takes(self, job: Job) -> bool {
        match job {
            Job::Check | Job::Repair => true,
            Job::Service => !self.is_tank(),
            Job::Test => matches!(self, Self::RackUps | Self::Unit(_)) && !self.is_tank(),
        }
    }

    /// How long a job takes, in minutes.
    fn minutes(self, job: Job) -> u16 {
        let service = match self {
            Self::RackUps => 20,
            Self::Pump => 30,
            Self::Cooler(CoolingRole::Chiller | CoolingRole::WaterChiller) => 120,
            Self::Cooler(CoolingRole::Crac | CoolingRole::Crah | CoolingRole::Tower) => 60,
            Self::Cooler(_) => 30,
            Self::Unit(UnitRole::Generator) => 120,
            Self::Unit(UnitRole::Ups | UnitRole::Transformer) => 90,
            Self::Unit(_) => 60,
        };
        match job {
            Job::Service => service,
            Job::Test if self == Self::RackUps => 10,
            Job::Test => 20,
            Job::Repair => service + 30,
            Job::Check if self == Self::RackUps => 5,
            Job::Check => 10,
        }
    }
}

/// Something that has come of the upkeep, for the news.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CareNews {
    /// A fault has shown itself, in gear of this part.
    Found(Id),
    /// A cooling unit of this part has stopped.
    Broke(Id),
    /// A vendor has put it right.
    VendorFixed(Id),
}

impl Plant {
    /// What upkeep a piece of gear takes, if it takes any.
    pub fn care_sort(registry: &Registry, gear: &Gear) -> Option<Sort> {
        match &gear.kind {
            Kind::Unit(part) => {
                let role = registry.power_unit.get(part)?.spec.item.role;
                Some(Sort::Unit(role))
            }
            Kind::Cooler(part) => {
                let role = registry.cooling_unit.get(part)?.spec.item.role;
                Some(match role {
                    CoolingRole::Pump => Sort::Pump,
                    other => Sort::Cooler(other),
                })
            }
            Kind::Pdu(part) => {
                let spec = &registry.pdu.get(part)?.spec.item;
                (spec.battery_wh > 0).then_some(Sort::RackUps)
            }
            _ => None,
        }
    }

    fn sort_of(&self, registry: &Registry, id: u32) -> Result<Sort, E> {
        let gear = self.item(id).ok_or(E::NoSuchGear)?;
        Self::care_sort(registry, gear).ok_or(E::NothingToDo)
    }

    /// The upkeep job that waits or is under way for a piece of gear.
    pub fn upkeep_job(&self, gear: u32) -> Option<Job> {
        self.jobs()
            .flat_map(|w| &w.tasks)
            .find_map(|&(task, _)| match task {
                Task::Upkeep { gear: g, job } if g == gear => Some(job),
                _ => None,
            })
    }

    /// What a job costs in materials, from the gear's price in whole units.
    pub fn upkeep_price(sort: Sort, job: Job, price: i64) -> i64 {
        match job {
            Job::Service => (price * 5 / 1000).max(20),
            Job::Test | Job::Check => 0,
            Job::Repair => {
                let percent = match sort {
                    Sort::RackUps => 40,
                    Sort::Pump => 25,
                    Sort::Cooler(_) => 10,
                    Sort::Unit(UnitRole::Ups) => 20,
                    Sort::Unit(UnitRole::BatteryCabinet) => 70,
                    Sort::Unit(_) => 8,
                };
                (price * percent / 100).max(60)
            }
        }
    }

    /// A service contract's fee a month, from the gear's price.
    pub fn contract_price(price: i64) -> i64 {
        (price / 100).max(10)
    }

    /// Whether a job can be ordered.
    pub fn check_upkeep(&self, registry: &Registry, id: u32, job: Job) -> Result<Sort, E> {
        let sort = self.sort_of(registry, id)?;
        let gear = self.item(id).ok_or(E::NoSuchGear)?;
        if !gear.installed {
            return Err(E::NotMounted);
        }
        if self.upkeep_job(id).is_some() {
            return Err(E::UpkeepWaiting);
        }
        if !sort.takes(job) {
            return Err(E::NothingToDo);
        }
        // Only batteries are changed before anything is wrong.
        if job == Job::Repair && !gear.care.known && !sort.has_batteries() {
            return Err(E::NothingToDo);
        }
        Ok(sort)
    }

    pub(crate) fn order_upkeep(&mut self, registry: &Registry, id: u32, job: Job) -> Result<(), E> {
        let sort = self.check_upkeep(registry, id, job)?;
        self.add_timed_work(Task::Upkeep { gear: id, job }, sort.minutes(job));
        Ok(())
    }

    pub(crate) fn set_upkeep(
        &mut self,
        registry: &Registry,
        id: u32,
        every: Every,
    ) -> Result<(), E> {
        self.sort_of(registry, id)?;
        let gear = self.gear.get_mut(&id).ok_or(E::NoSuchGear)?;
        if gear.care.every == every {
            return Err(E::NothingToDo);
        }
        gear.care.every = every;
        Ok(())
    }

    pub(crate) fn set_contract(&mut self, registry: &Registry, id: u32, on: bool) -> Result<(), E> {
        self.sort_of(registry, id)?;
        let gear = self.gear.get_mut(&id).ok_or(E::NoSuchGear)?;
        if gear.care.contract == on {
            return Err(E::NothingToDo);
        }
        gear.care.contract = on;
        gear.care.vendor_due = 0;
        Ok(())
    }

    /// The technician has finished a job.
    pub(crate) fn upkeep_done(
        &mut self,
        registry: &Registry,
        id: u32,
        job: Job,
        (now, power): (u64, Complexity),
    ) -> Option<CareNews> {
        let sort = self.sort_of(registry, id).ok()?;
        let part = self.item(id)?.kind.part()?.clone();
        // A battery cabinet is tested by way of the UPS it backs.
        let feeds = self.ups_backed_by(id);
        let gear = self.gear.get_mut(&id)?;
        let care = &mut gear.care;
        match job {
            Job::Repair => {
                (care.faulty, care.known, care.vendor_due) = (false, false, 0);
                care.broken = false;
                care.checked = Some(now);
                care.seen_wear = care.wear;
                if !sort.wears() {
                    care.serviced = Some(now);
                }
                if sort.has_batteries() {
                    care.batteries = Some(now);
                    gear.energy.drained = 0;
                }
                None
            }
            Job::Service | Job::Test | Job::Check => {
                if job == Job::Service {
                    care.serviced = Some(now);
                    care.wear = 0;
                }
                care.checked = Some(now);
                care.seen_wear = care.wear;
                let found = care.faulty && !care.known;
                care.known = care.faulty;
                if job == Job::Test {
                    if sort == Sort::Unit(UnitRole::Generator) {
                        self.fuel.level_ml = self.fuel.level_ml.saturating_sub(TEST_RUN_ML);
                    } else if found && power != Complexity::Technician {
                        self.drop_for_test(sort, feeds.unwrap_or(id));
                    }
                }
                found.then_some(CareNews::Found(part))
            }
        }
    }

    /// Cuts what a piece of gear feeds for a moment.
    fn drop_for_test(&mut self, sort: Sort, id: u32) {
        let passes = matches!(
            sort,
            Sort::RackUps
                | Sort::Unit(UnitRole::Ups | UnitRole::TransferSwitch | UnitRole::BatteryCabinet)
        );
        if passes && let Some(gear) = self.gear.get_mut(&id) {
            gear.energy.dropped = TEST_DROP_MINUTES;
        }
    }

    /// For tests: a fault nobody knows of.
    #[doc(hidden)]
    pub fn spoil(&mut self, id: u32) {
        if let Some(gear) = self.gear.get_mut(&id) {
            (gear.care.faulty, gear.care.known) = (true, false);
        }
    }

    /// For tests: puts wear on a cooling unit.
    #[doc(hidden)]
    pub fn set_wear(&mut self, id: u32, wear: u32) {
        if let Some(gear) = self.gear.get_mut(&id) {
            gear.care.wear = wear;
        }
    }

    /// For tests: stops a cooling unit for good.
    #[doc(hidden)]
    pub fn wreck(&mut self, id: u32) {
        if let Some(gear) = self.gear.get_mut(&id) {
            (gear.care.faulty, gear.care.known, gear.care.broken) = (true, true, true);
        }
    }

    /// For tests: shows a fault.
    #[doc(hidden)]
    pub fn reveal_for_test(&mut self, id: u32) {
        self.reveal(id);
    }

    /// A fault shows itself because the gear was needed.
    pub(super) fn reveal(&mut self, id: u32) {
        if let Some(gear) = self.gear.get_mut(&id)
            && gear.care.faulty
        {
            gear.care.known = true;
        }
    }

    /// The chance, out of [`CHANCE_OF`], that a fault creeps in today.
    pub fn fault_chance(sort: Sort, care: &Care, now: u64) -> u32 {
        let since = care.serviced.map_or(0, |at| now.saturating_sub(at) / DAY);
        let mut chance = match since {
            0..=35 => 5,
            36..=100 => 8,
            101..=200 => 20,
            201..=400 => 60,
            _ => 150,
        };
        let age = care.batteries.map_or(0, |at| now.saturating_sub(at) / DAY);
        if sort.has_batteries() && age > BATTERY_LIFE_DAYS {
            chance += 150;
        }
        // A cooling unit goes by the work it has done since its last service.
        if let Sort::Cooler(_) = sort {
            return match care.wear {
                _ if sort.is_tank() => 20,
                0..=WEAR_DUE => 15,
                w if w <= 2 * WEAR_DUE => 60,
                w if w <= 3 * WEAR_DUE => 150,
                _ => 400,
            };
        }
        if sort == Sort::Unit(UnitRole::FuelTank) {
            return 10;
        }
        // A pump has bearings and seals that run all the time.
        if sort == Sort::Pump {
            chance *= 3;
        }
        // A transformer has next to nothing to go wrong.
        if sort == Sort::Unit(UnitRole::Transformer) {
            chance /= 8;
        }
        chance
    }

    /// A day passes over the gear: new faults creep in, and now and then one
    /// shows itself in ordinary use. `roll` gives a number below its bound.
    pub(crate) fn age_gear(
        &mut self,
        registry: &Registry,
        (now, percent): (u64, u32),
        mut roll: impl FnMut(u32) -> u32,
    ) -> Vec<CareNews> {
        let mut news = Vec::new();
        let ids: Vec<(u32, Sort, Id)> = self
            .gear()
            .filter(|(_, g)| g.installed)
            .filter_map(|(id, g)| Some((id, Self::care_sort(registry, g)?, g.kind.part()?.clone())))
            .collect();
        for (id, sort, part) in ids {
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let care = &mut gear.care;
            care.serviced.get_or_insert(now);
            care.batteries.get_or_insert(now);
            care.checked.get_or_insert(now);
            if sort.wears() {
                // What rests wears little; what works hard, the most.
                let ran = u32::from(std::mem::take(&mut gear.climate.ran));
                let resting = gear.mode != super::RunMode::On && ran == 0;
                care.wear = care.wear.saturating_add(if resting {
                    10
                } else {
                    40 + 60 * ran.min(1440) / 1440
                });
            }
            if percent == 0 {
                continue;
            }
            if !care.faulty {
                let chance = Self::fault_chance(sort, care, now) * percent / 100;
                if roll(CHANCE_OF) < chance {
                    care.faulty = true;
                    // A dead transformer or pump is not something to miss.
                    if matches!(sort, Sort::Pump | Sort::Unit(UnitRole::Transformer)) {
                        care.known = true;
                        news.push(CareNews::Found(part));
                    }
                }
            } else if matches!(sort, Sort::Cooler(_))
                && sort.wears()
                && !care.broken
                && roll(100) < BREAK_PERCENT
            {
                (care.broken, care.known) = (true, true);
                news.push(CareNews::Broke(part));
            } else if !care.known && roll(100) == 0 {
                care.known = true;
                news.push(CareNews::Found(part));
                // Once in a while it takes the load with it as it goes.
                if roll(5) == 0 {
                    let id = self.ups_backed_by(id).unwrap_or(id);
                    self.drop_for_test(sort, id);
                }
            }
        }
        news
    }

    /// Sends vendors to what they look after: for their visits, and to put
    /// faults right.
    pub(crate) fn step_vendors(&mut self, registry: &Registry, now: u64) -> Vec<CareNews> {
        let mut news = Vec::new();
        let looked_after: Vec<(u32, Sort)> = self
            .gear()
            .filter(|(_, g)| g.installed && g.care.contract)
            .filter_map(|(id, g)| Some((id, Self::care_sort(registry, g)?)))
            .collect();
        for (id, sort) in looked_after {
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let part = gear.kind.part().cloned();
            let care = &mut gear.care;
            let due = care
                .serviced
                .is_some_and(|at| now.saturating_sub(at) >= VENDOR_EVERY_DAYS * DAY);
            if due {
                care.serviced = Some(now);
                care.checked = Some(now);
                (care.wear, care.seen_wear) = (0, 0);
                care.known = care.faulty;
                // The vendor changes old batteries as part of the fee.
                let old = care
                    .batteries
                    .is_some_and(|at| now.saturating_sub(at) >= BATTERY_LIFE_DAYS * DAY);
                if old && sort.has_batteries() {
                    care.batteries = Some(now);
                }
            }
            if care.faulty && care.known {
                if care.vendor_due == 0 {
                    care.vendor_due = now + VENDOR_FIX_MINUTES;
                } else if now >= care.vendor_due {
                    (care.faulty, care.known, care.vendor_due) = (false, false, 0);
                    care.broken = false;
                    if sort.has_batteries() {
                        care.batteries = Some(now);
                        gear.energy.drained = 0;
                    }
                    news.extend(part.map(CareNews::VendorFixed));
                }
            }
        }
        news
    }

    /// The jobs the schedules call for today. At the technician level every
    /// piece is checked each month and serviced each quarter, and what is
    /// found is put right.
    pub fn upkeep_due(&self, registry: &Registry, now: u64, chores: Complexity) -> Vec<(u32, Job)> {
        self.upkeep_due_but(registry, now, chores, &[])
    }

    /// The same, leaving out the jobs that maintenance plans look after.
    pub fn upkeep_due_but(
        &self,
        registry: &Registry,
        now: u64,
        chores: Complexity,
        planned: &[(u32, Job)],
    ) -> Vec<(u32, Job)> {
        let automatic = chores == Complexity::Technician;
        self.gear()
            .filter(|(_, g)| g.installed && !g.care.contract)
            .filter_map(|(id, g)| Some((id, g, Self::care_sort(registry, g)?)))
            .filter(|&(id, ..)| self.upkeep_job(id).is_none())
            .filter_map(|(id, g, sort)| {
                if automatic && g.care.faulty && g.care.known {
                    return Some((id, Job::Repair));
                }
                let (service, checks) = if automatic {
                    (Every::Quarterly, Every::Monthly)
                } else {
                    (g.care.every, g.care.checks)
                };
                let due = |every: Every, last: Option<u64>| {
                    every
                        .days()
                        .zip(last)
                        .is_some_and(|(days, at)| now.saturating_sub(at) >= days * DAY)
                };
                let own = |job| !planned.contains(&(id, job));
                if sort.takes(Job::Service) && own(Job::Service) && due(service, g.care.serviced) {
                    return Some((id, Job::Service));
                }
                (own(Job::Check) && due(checks, g.care.checked)).then_some((id, Job::Check))
            })
            .collect()
    }

    /// Whether our own technician is more than a week behind with a piece of
    /// gear.
    pub fn upkeep_overdue(&self, registry: &Registry, id: u32, now: u64) -> bool {
        let Some(gear) = self.item(id).filter(|g| g.installed && !g.care.contract) else {
            return false;
        };
        let Some(sort) = Self::care_sort(registry, gear) else {
            return false;
        };
        let behind = |every: Every, last: Option<u64>| {
            every
                .days()
                .zip(last)
                .is_some_and(|(days, at)| now.saturating_sub(at) > (days + 7) * DAY)
        };
        let care = &gear.care;
        sort.takes(Job::Service) && behind(care.every, care.serviced)
            || behind(care.checks, care.checked)
    }

    pub(crate) fn set_checks(
        &mut self,
        registry: &Registry,
        id: u32,
        every: Every,
    ) -> Result<(), E> {
        self.sort_of(registry, id)?;
        let gear = self.gear.get_mut(&id).ok_or(E::NoSuchGear)?;
        if gear.care.checks == every {
            return Err(E::NothingToDo);
        }
        gear.care.checks = every;
        Ok(())
    }

    /// For a game saved before cooling equipment and tanks wanted looking
    /// after: everything counts as just serviced.
    pub(crate) fn freshen_gear(&mut self, now: u64) {
        for gear in self.gear.values_mut() {
            gear.care.serviced = Some(now);
            gear.care.checked = Some(now);
            (gear.care.wear, gear.care.seen_wear) = (0, 0);
        }
    }

    /// What the cracked water tanks lose in a minute, and with them out of
    /// the fuel tanks goes what leaks of the diesel.
    pub(super) fn leaks(&mut self, registry: &Registry) -> u64 {
        let leaking: Vec<Sort> = self
            .gear()
            .filter(|(_, g)| g.installed && g.care.faulty)
            .filter_map(|(_, g)| Self::care_sort(registry, g))
            .filter(|s| s.is_tank())
            .collect();
        let mut water = 0;
        for sort in leaking {
            if sort == Sort::Unit(UnitRole::FuelTank) {
                self.fuel.level_ml = self.fuel.level_ml.saturating_sub(FUEL_LEAK_ML);
            } else {
                water += WATER_LEAK_ML;
            }
        }
        water
    }

    /// The monthly fees of the service contracts, given each part's price.
    pub fn contract_fees(&self, registry: &Registry, price: impl Fn(&Id) -> i64) -> i64 {
        self.gear()
            .filter(|(_, g)| g.installed && g.care.contract)
            .filter(|(_, g)| Self::care_sort(registry, g).is_some())
            .filter_map(|(_, g)| g.kind.part())
            .map(|part| Self::contract_price(price(part)))
            .sum()
    }
}
