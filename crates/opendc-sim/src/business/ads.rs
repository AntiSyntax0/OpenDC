//! Advertising: a daily budget for each kind of client, which brings more
//! shoppers of that kind, less and less for each coin.

use opendc_data::Id;

use super::{Business, Ground};
use crate::{CommandError as E, Money};

/// The most that can be spent on one kind of client in a day, in whole units.
pub const MOST_DAILY: u32 = 2_000;
/// Spending this much a day on one kind draws the occasional large client.
pub const BIG_BUDGET: u32 = 500;
/// The most extra shoppers a budget can bring, in percent.
const MOST_EXTRA: u64 = 150;
/// The budget at which half of that comes.
const HALF_AT: u64 = 200;

/// How many more shoppers a daily budget brings, in percent of usual.
pub fn extra_percent(daily: u32) -> u64 {
    let b = u64::from(daily);
    MOST_EXTRA * b / (b + HALF_AT)
}

impl Business {
    /// A kind of client's daily advertising budget, in whole units.
    pub fn ad_budget(&self, segment: &Id) -> u32 {
        self.ads.get(segment).copied().unwrap_or(0)
    }

    /// What all the budgets come to in a day.
    pub fn ad_spending(&self) -> Money {
        Money::from_units(self.ads.values().map(|&b| i64::from(b)).sum())
    }

    pub(crate) fn set_ad_budget(
        &mut self,
        registry: &opendc_data::Registry,
        segment: &Id,
        daily: u32,
    ) -> Result<(), E> {
        if !registry.segment.contains_key(segment) {
            return Err(E::NothingToDo);
        }
        if daily > MOST_DAILY {
            return Err(E::TooMuchAtOnce);
        }
        if daily == 0 {
            self.ads.remove(segment);
        } else {
            self.ads.insert(segment.clone(), daily);
        }
        Ok(())
    }

    /// A day of advertising is paid for.
    pub(super) fn ads_day(&mut self, ground: &mut Ground<'_>) {
        let cost = self.ad_spending();
        if cost > Money::ZERO {
            ground.company.cash = ground.company.cash.minus(cost);
            self.books.today.ads = self.books.today.ads.plus(cost);
        }
    }
}
