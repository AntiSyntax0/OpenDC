//! The people the company employs, and what each of them adds.

use opendc_data::defs::StaffJob;
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Ground};
use crate::plant::Stock;
use crate::server::Goods;
use crate::{CommandError as E, Money};
use crate::{Complexity, Skill};
use opendc_data::Date;

pub const MAX_STAFF: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Employee {
    pub number: u32,
    /// What they were hired as, from the content.
    pub role: Id,
    pub since: Date,
}

/// The most that people in one job can add between them. The desks have no
/// limit but [`MAX_STAFF`].
fn most(job: StaffJob) -> u32 {
    match job {
        StaffJob::Technician => 300,
        StaffJob::Logistics => 40,
        StaffJob::Sales => 60,
        StaffJob::Support | StaffJob::NightSupport | StaffJob::Researcher => u32::MAX,
    }
}

impl Business {
    /// Everyone employed, in the order they were hired.
    pub fn staff(&self) -> &[Employee] {
        &self.staff
    }

    /// What the people in one job add up to: a desk's speed, or percent more
    /// from the technician, off delivery times or on top of the shoppers.
    pub fn staff_power(&self, registry: &Registry, job: StaffJob) -> u32 {
        self.staff
            .iter()
            .filter_map(|e| registry.staff.get(&e.role))
            .filter(|s| s.spec.job == job)
            .fold(0u32, |sum, s| sum.saturating_add(s.spec.power.into()))
            .min(most(job))
    }

    /// The speed of each desk a job opens, in percent of the usual.
    pub(super) fn desks(&self, registry: &Registry, job: StaffJob) -> Vec<u16> {
        self.staff
            .iter()
            .filter_map(|e| registry.staff.get(&e.role))
            .filter(|s| s.spec.job == job)
            .map(|s| s.spec.power)
            .collect()
    }

    /// Wages for a month, as things stand.
    pub fn monthly_wages(&self, registry: &Registry) -> Money {
        self.staff
            .iter()
            .filter_map(|e| registry.staff.get(&e.role))
            .fold(Money::ZERO, |sum, s| {
                sum.plus(Money::from_units(s.spec.monthly))
            })
    }

    /// Takes someone on and returns the fee for finding them.
    pub(crate) fn hire(&mut self, ground: &mut Ground<'_>, role: &Id) -> Result<Money, E> {
        let entry = ground.registry.staff.get(role).ok_or(E::UnknownItem)?;
        if self.staff.len() >= MAX_STAFF {
            return Err(E::TooMuchAtOnce);
        }
        let number = self.next_number();
        self.staff.push(Employee {
            number,
            role: role.clone(),
            since: ground.date,
        });
        self.hurry_deliveries(ground);
        let fee = Money::from_units(entry.spec.hire_fee);
        self.books.today.wages = self.books.today.wages.plus(fee);
        Ok(fee)
    }

    pub(crate) fn dismiss(&mut self, ground: &mut Ground<'_>, number: u32) -> Result<(), E> {
        let at = self.staff.iter().position(|e| e.number == number);
        self.staff.remove(at.ok_or(E::NothingToDo)?);
        self.hurry_deliveries(ground);
        Ok(())
    }

    fn hurry_deliveries(&self, ground: &mut Ground<'_>) {
        let cut = self.staff_power(ground.registry, StaffJob::Logistics);
        ground.shop.set_haste(cut as u8);
    }

    /// Someone in logistics orders a spare for each dead drive that has none
    /// in the store or on the way, if there is the money for it.
    pub(super) fn restock(&mut self, ground: &mut Ground<'_>) {
        let free = self.level_of(Skill::Chores) == Complexity::Technician;
        if !free && self.staff_power(ground.registry, StaffJob::Logistics) == 0 {
            return;
        }
        let mut wanted: Vec<(Id, usize)> = Vec::new();
        for (&(gear, _), fault) in &self.failed {
            if fault.queued || fault.swapped || !self.members.contains_key(&gear) {
                continue;
            }
            match wanted.iter_mut().find(|(part, _)| *part == fault.part) {
                Some((_, count)) => *count += 1,
                None => wanted.push((fault.part.clone(), 1)),
            }
        }
        wanted.extend(self.supplies_wanted(ground));
        let reputation = self.trust(ground.registry);
        for (part, count) in wanted {
            let stock = Stock {
                part: part.clone(),
                length_m: 0,
            };
            let stored = ground
                .plant
                .spares()
                .filter(|&(s, _)| *s == stock)
                .map(|(_, n)| n as usize)
                .sum::<usize>();
            let coming = ground
                .shop
                .orders()
                .iter()
                .flat_map(|o| &o.lines)
                .filter(|l| matches!(&l.goods, Goods::Part { part: p, .. } if *p == part))
                .map(|l| usize::from(l.count))
                .sum::<usize>();
            let short = count.saturating_sub(stored + coming);
            if short == 0 {
                continue;
            }
            let mut shop = ground.shop.clone();
            let when = (ground.date, ground.now);
            let Ok(cost) = shop.order_parts(
                ground.registry,
                when,
                &part,
                0,
                short.min(usize::from(u16::MAX)) as u16,
                reputation,
            ) else {
                continue;
            };
            if ground.company.can_pay(cost) {
                *ground.shop = shop;
                ground.company.cash = ground.company.cash.minus(cost);
            }
        }
    }
}
