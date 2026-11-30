//! Figures kept hour by hour for the last days, for the Monitor's charts.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::traffic::LinkLoad;
use crate::Money;
use crate::plant::PowerFlow;

/// The hours that the charts show,
pub const HOURS_SHOWN: usize = 72;
/// and those kept: a day more, so that each hour shown has a whole day before
/// it to add up.
const HOURS_KEPT: usize = HOURS_SHOWN + 24;

/// How an hour went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourSummary {
    /// The money held as it ended.
    pub cash: Money,
    /// What it earned, less what it cost. Most bills and fees are settled at
    /// midnight, and so fall in the last hour of a day.
    pub net: Money,
    /// Power drawn from the supply for each watt the equipment used, over the
    /// whole hour, in hundredths. None if the equipment used none.
    pub pue: Option<u32>,
    /// The most power drawn at once,
    pub watts: u32,
    /// and the most of what the supply can carry that was in use, in percent.
    pub power_percent: u32,
    /// What the internet lines carried, in kilobits a second,
    pub internet_kbps: u64,
    /// and as a share of what they can carry.
    pub internet_percent: u32,
}

/// The hours that have passed, and what the one under way has seen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Hours {
    past: VecDeque<HourSummary>,
    /// What the day's ledger had netted when the last hour ended,
    net_mark: Money,
    /// and what a day closed since then added after that.
    carried: Money,
    /// The sums of the power readings: from the supply, and by the equipment.
    supply_watts: u64,
    it_watts: u64,
    watts: u32,
    power_percent: u32,
}

impl Hours {
    pub(super) fn past(&self) -> impl DoubleEndedIterator<Item = &HourSummary> + ExactSizeIterator {
        self.past.iter()
    }

    pub(super) fn meter(&mut self, power: &PowerFlow) {
        self.supply_watts += u64::from(power.panel_watts());
        self.it_watts += u64::from(power.it_watts());
        self.watts = self.watts.max(power.panel_watts());
        self.power_percent = self.power_percent.max(power.panel_percent());
    }

    /// A day's ledger is closed, having netted `net`.
    pub(super) fn day_closed(&mut self, net: Money) {
        self.carried = self.carried.plus(net.minus(self.net_mark));
        self.net_mark = Money::ZERO;
    }

    /// Ends an hour. `today` is what the day's ledger has netted so far.
    pub(super) fn close(&mut self, cash: Money, today: Money, internet: LinkLoad) {
        let net = std::mem::take(&mut self.carried).plus(today.minus(self.net_mark));
        self.net_mark = today;
        let supply = std::mem::take(&mut self.supply_watts);
        let it = std::mem::take(&mut self.it_watts);
        let pue = (supply * 100)
            .checked_div(it)
            .map(|p| u32::try_from(p).unwrap_or(u32::MAX));
        if self.past.len() == HOURS_KEPT {
            self.past.pop_front();
        }
        self.past.push_back(HourSummary {
            cash,
            net,
            pue,
            watts: std::mem::take(&mut self.watts),
            power_percent: std::mem::take(&mut self.power_percent),
            internet_kbps: internet.kbps,
            internet_percent: internet.percent(),
        });
    }
}
