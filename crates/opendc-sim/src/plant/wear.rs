//! Cables that fail. All of them can, rarely: patch cords most and heavy
//! feeders hardly ever. A data cable may only start dropping its link now and
//! then.

use opendc_data::Registry;
use opendc_data::defs::Medium;
use serde::{Deserialize, Serialize};

use super::{Link, MAX_RUN, Plant, Stock, Task};
use crate::Money;
use crate::campus::Campus;
use crate::command::CommandError as E;
use crate::server::Shop;
use opendc_data::Date;

/// Chances of a cable failing in a day are out of this.
pub const WEAR_OF: u32 = 1_000_000;
/// A flapping link is down this many minutes of each period.
const FLAP_DOWN: u64 = 5;
const FLAP_PERIOD: u64 = 30;
const TEST_MINUTES: u16 = 15;
/// How long a circuit or link is out while its good cable is changed or moved.
pub const SWAP_PAUSE_MINUTES: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CableFault {
    /// Whether it comes and goes.
    pub flapping: bool,
    pub since: u64,
    /// Whether nothing gets through at the moment.
    pub down: bool,
}

/// What a technician found when testing a cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub at: u64,
    pub good: bool,
}

impl Link {
    /// Whether it is in and getting through.
    pub fn works(&self) -> bool {
        self.installed && self.pause == 0 && !self.fault.is_some_and(|f| f.down)
    }
}

/// The spare that replacing a cable takes. Its transceivers and breaker stay.
pub(super) fn replacement(link: &Link) -> Stock {
    Stock {
        part: link.cable.clone(),
        length_m: link.length_m,
    }
}

/// The chance, out of [`WEAR_OF`], that a cable of a kind fails in a day.
pub fn wear_chance(medium: Medium) -> u32 {
    match medium {
        Medium::Copper => 100,
        Medium::Multimode | Medium::Singlemode => 70,
        Medium::Dac => 50,
        Medium::Cord => 35,
        Medium::Feed => 8,
        Medium::Feeder => 3,
        Medium::Refrigerant | Medium::Pipe => 4,
    }
}

impl Plant {
    /// A day of wear on every cable that is in. `roll` gives a number below
    /// its bound.
    pub(crate) fn wear_cables(
        &mut self,
        registry: &Registry,
        (now, percent): (u64, u32),
        mut roll: impl FnMut(u32) -> u32,
    ) {
        for link in self.links.values_mut() {
            if !link.installed || link.fault.is_some() || percent == 0 {
                continue;
            }
            let Some(cable) = registry.cable.get(&link.cable) else {
                continue;
            };
            let medium = cable.spec.item.medium;
            if roll(WEAR_OF) >= wear_chance(medium) * percent / 100 {
                continue;
            }
            let data = !matches!(
                medium,
                Medium::Cord | Medium::Feed | Medium::Feeder | Medium::Refrigerant | Medium::Pipe
            );
            // One data fault in three only comes and goes.
            let flapping = data && roll(3) == 0;
            link.fault = Some(CableFault {
                flapping,
                since: now,
                down: true,
            });
            link.checked = None;
        }
    }

    /// One minute of flapping links and of cables held out of use.
    pub(crate) fn step_cables(&mut self, now: u64) {
        for gear in self.gear.values_mut() {
            gear.restart = gear.restart.saturating_sub(1);
            gear.settling = gear.settling.saturating_sub(1);
            gear.takeover = gear.takeover.saturating_sub(1);
        }
        for link in self.links.values_mut() {
            link.pause = link.pause.saturating_sub(1);
            if let Some(fault) = &mut link.fault
                && fault.flapping
            {
                fault.down = now.saturating_sub(fault.since) % FLAP_PERIOD < FLAP_DOWN;
            }
        }
    }

    /// For tests: breaks a cable.
    #[doc(hidden)]
    pub fn break_cable(&mut self, link: u32, flapping: bool, now: u64) {
        if let Some(link) = self.links.get_mut(&link) {
            link.fault = Some(CableFault {
                flapping,
                since: now,
                down: true,
            });
        }
    }

    /// The installed cables that have failed, oldest first.
    pub fn failed_cables(&self) -> impl Iterator<Item = (u32, &Link)> {
        self.links().filter(|(_, l)| l.fault.is_some())
    }

    /// Whether a technician is due to test a cable.
    pub fn testing_cable(&self, link: u32) -> bool {
        self.jobs()
            .flat_map(|w| &w.tasks)
            .any(|&(task, _)| task == Task::TestCable(link))
    }

    pub(crate) fn test_cable(&mut self, link: u32) -> Result<(), E> {
        let found = self.links.get(&link).ok_or(E::UnknownLink)?;
        if !found.installed {
            return Err(E::NotMounted);
        }
        if self.testing_cable(link) {
            return Err(E::UpkeepWaiting);
        }
        self.add_timed_work(Task::TestCable(link), TEST_MINUTES);
        Ok(())
    }

    /// The cables that wait to be replaced.
    pub(super) fn replacements(&self) -> impl Iterator<Item = &Link> {
        self.jobs()
            .flat_map(|w| &w.tasks)
            .filter_map(|&(task, _)| match task {
                Task::Replace(id) => self.link(id),
                _ => None,
            })
    }

    /// Whether a new cable is on order for a run.
    pub fn replacing_cable(&self, link: u32) -> bool {
        self.jobs()
            .flat_map(|w| &w.tasks)
            .any(|&(task, _)| task == Task::Replace(link))
    }

    /// Orders a new cable for a run, and the technician to put it in. The old
    /// one stays in use until then. Returns what a new one costs, if there is
    /// no spare.
    pub(crate) fn replace_cable(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        link: u32,
    ) -> Result<Money, E> {
        self.replace_cables(registry, campus, shop, when, &[link])
    }

    /// Has new cables put in where some are, as one job with one order for
    /// what it needs.
    pub(crate) fn replace_cables(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        links: &[u32],
    ) -> Result<Money, E> {
        if links.is_empty() {
            return Err(E::NothingToDo);
        }
        if links.len() > MAX_RUN {
            return Err(E::TooMuchAtOnce);
        }
        let mut tasks = Vec::new();
        for &link in links {
            let found = self.links.get(&link).ok_or(E::UnknownLink)?;
            if !found.installed {
                return Err(E::NotMounted);
            }
            let task = Task::Replace(link);
            if self.replacing_cable(link) || tasks.contains(&task) {
                return Err(E::UpkeepWaiting);
            }
            tasks.push(task);
        }
        self.add_work(registry, tasks);
        self.order_missing(registry, campus, shop, when)
    }

    /// The technician has put the new cable in.
    pub(super) fn cable_replaced(&mut self, id: u32) {
        let Some(stock) = self.links.get(&id).map(replacement) else {
            return;
        };
        self.take_spare(&stock);
        if let Some(link) = self.links.get_mut(&id) {
            // Pulling a good cable interrupts it for a moment.
            if link.fault.take().is_none() {
                link.pause = SWAP_PAUSE_MINUTES;
            }
            link.checked = None;
        }
    }

    pub(crate) fn cable_tested(&mut self, link: u32, now: u64) {
        if let Some(link) = self.links.get_mut(&link) {
            let good = link.fault.is_none();
            link.checked = Some(Checked { at: now, good });
        }
    }
}
