//! The books: what comes in and goes out each day, and what happens when the
//! money runs out.

use std::collections::VecDeque;

use opendc_data::Registry;
use opendc_data::defs::{ProductKind, Service};
use serde::{Deserialize, Serialize};

use super::{Business, ClientState, Event, Ground, MONTHS_KEPT};
use crate::Money;
use crate::campus::Campus;
use crate::plant::PowerFlow;

/// Days in debt before the warning and before the utilities are cut off.
pub const DEBT_DAYS: (u16, u16) = (14, 28);
pub const RECONNECT_FEE: Money = Money::from_units(500);
const DAYS_PER_YEAR: u128 = 365;
/// Watt minutes in a kilowatt hour, times the thousandths in a price, over the
/// cents in a unit.
const POWER_DIVISOR: u128 = 60 * 1000 * 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    /// Monthly fees from clients, by the day.
    pub sales: Money,
    pub setup: Money,
    /// Traffic and power beyond what plans include.
    pub overage: Money,
    /// Pay from contracts.
    pub contracts: Money,
    /// What late clients paid on top.
    #[serde(default)]
    pub late_fees: Money,
    /// Payments that came back unpaid. Counted as sales again once paid.
    #[serde(default)]
    pub bounced: Money,
    /// Credits for missed agreements, penalties and fees for walking away.
    pub credits: Money,
    /// Electricity used.
    pub power: Money,
    /// Utility connection fees.
    pub utilities: Money,
    /// Operating system licences.
    pub licences: Money,
    /// What add-ons cost to provide.
    pub addons: Money,
    pub automation: Money,
    /// Pay, and the fees for finding people.
    pub wages: Money,
    pub interest: Money,
    /// What mods' scripts paid in, less what they took.
    #[serde(default)]
    pub mods: Money,
    /// Diesel delivered to the tanks.
    #[serde(default)]
    pub fuel: Money,
    /// Servicing and repairs of the power gear, and service contracts.
    #[serde(default)]
    pub upkeep: Money,
    /// Tax on the site's profit.
    #[serde(default)]
    pub tax: Money,
    /// Water from the water line.
    #[serde(default)]
    pub water: Money,
    /// What buyers paid for things sold out of the store.
    #[serde(default)]
    pub resale: Money,
    /// Fees for research, and the upkeep of the lab's desks and benches.
    #[serde(default)]
    pub lab: Money,
    /// Advertising.
    #[serde(default)]
    pub ads: Money,
}

impl Ledger {
    pub fn income(&self) -> Money {
        [
            self.sales,
            self.setup,
            self.overage,
            self.contracts,
            self.late_fees,
            self.mods,
            self.resale,
        ]
        .into_iter()
        .fold(Money::ZERO, Money::plus)
    }

    pub fn costs(&self) -> Money {
        [
            self.power,
            self.utilities,
            self.licences,
            self.addons,
            self.automation,
            self.wages,
            self.interest,
            self.credits,
            self.bounced,
            self.fuel,
            self.water,
            self.upkeep,
            self.lab,
            self.ads,
            self.tax,
        ]
        .into_iter()
        .fold(Money::ZERO, Money::plus)
    }

    /// What the day made before tax.
    pub fn profit(&self) -> Money {
        self.income().minus(self.costs().minus(self.tax))
    }

    pub fn net(&self) -> Money {
        self.income().minus(self.costs())
    }

    pub fn add(&mut self, other: &Self) {
        let sum = |a: &mut Money, b: Money| *a = a.plus(b);
        sum(&mut self.sales, other.sales);
        sum(&mut self.setup, other.setup);
        sum(&mut self.overage, other.overage);
        sum(&mut self.contracts, other.contracts);
        sum(&mut self.late_fees, other.late_fees);
        sum(&mut self.bounced, other.bounced);
        sum(&mut self.credits, other.credits);
        sum(&mut self.power, other.power);
        sum(&mut self.utilities, other.utilities);
        sum(&mut self.licences, other.licences);
        sum(&mut self.addons, other.addons);
        sum(&mut self.automation, other.automation);
        sum(&mut self.mods, other.mods);
        sum(&mut self.wages, other.wages);
        sum(&mut self.interest, other.interest);
        sum(&mut self.fuel, other.fuel);
        sum(&mut self.water, other.water);
        sum(&mut self.resale, other.resale);
        sum(&mut self.upkeep, other.upkeep);
        sum(&mut self.tax, other.tax);
        sum(&mut self.lab, other.lab);
        sum(&mut self.ads, other.ads);
        sum(&mut self.late_fees, other.late_fees);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonthSummary {
    pub year: i32,
    pub month: u8,
    pub ledger: Ledger,
    /// Clients at the end of it.
    pub clients: u32,
    pub reputation: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Books {
    pub today: Ledger,
    month: Ledger,
    months: VecDeque<MonthSummary>,
    /// Electricity used today.
    watt_minutes: u64,
    /// Parts of a cent still owed: electricity, licences, add-ons,
    /// automation and wages.
    owed: [u64; 5],
    days_in_debt: u16,
    /// Whether today is already counted in a filed month.
    filed: bool,
}

/// Takes whole cents from an amount with a remainder carried over.
fn settle(owed: &mut u64, amount: u128, divisor: u128) -> Money {
    let total = amount + u128::from(*owed);
    *owed = (total % divisor) as u64;
    Money::from_cents(i64::try_from(total / divisor).unwrap_or(i64::MAX))
}

/// The price of a kilowatt hour in thousandths, across the power connections
/// in service by how much each can carry.
pub(super) fn kwh_price(registry: &Registry, campus: &Campus) -> u64 {
    let (mut sum, mut capacity) = (0u64, 0u64);
    for (_, hookup) in campus.hookups() {
        let Some(line) = &hookup.active else {
            continue;
        };
        if line.service != Service::Power {
            continue;
        }
        let Some(plan) = registry.utility_plan.get(&line.plan) else {
            continue;
        };
        sum += u64::from(plan.spec.kwh_price_mills) * u64::from(line.capacity);
        capacity += u64::from(line.capacity);
    }
    let usual = sum.checked_div(capacity).unwrap_or(0);
    usual * u64::from(campus.power_percent()) / 100
}

impl Business {
    pub(crate) fn record_mod_money(&mut self, amount: Money) {
        self.books.today.mods = self.books.today.mods.plus(amount);
    }

    /// What has come in and gone out so far today.
    pub fn today(&self) -> &Ledger {
        &self.books.today
    }

    /// This month before today.
    pub fn this_month(&self) -> &Ledger {
        &self.books.month
    }

    /// Past months, oldest first.
    pub fn months(&self) -> impl DoubleEndedIterator<Item = &MonthSummary> {
        self.books.months.iter()
    }

    pub fn days_in_debt(&self) -> u16 {
        self.books.days_in_debt
    }

    /// Reads the electricity meter.
    pub(super) fn meter(&mut self, power: &PowerFlow) {
        let watts = power.utility_watts;
        self.books.watt_minutes += u64::from(watts) * u64::from(super::SAMPLE_MINUTES);
    }

    /// Takes a day's fees from the clients in service.
    pub(super) fn bill_clients(&mut self, ground: &mut Ground<'_>) {
        let mut sales = Money::ZERO;
        for client in self.clients.values_mut() {
            if client.state != ClientState::Active {
                continue;
            }
            // Nobody pays for the time their service was down.
            let up = u128::from(24 * 60 - client.down_minutes.min(24 * 60));
            let premium = if client.redundant {
                100 + u128::from(super::clients::REDUNDANT_PREMIUM)
            } else {
                100
            };
            let amount = client.price_today().cents().max(0) as u128 * 12 * up * premium / 100;
            let mut owed = u64::from(client.pay_remainder);
            let fee = settle(&mut owed, amount, DAYS_PER_YEAR * 24 * 60);
            match &mut client.arrears {
                Some(arrears) => arrears.owed = arrears.owed.plus(fee),
                None => sales = sales.plus(fee),
            }
            client.pay_remainder = owed as u32;
        }
        self.books.today.sales = self.books.today.sales.plus(sales);
        ground.company.cash = ground.company.cash.plus(sales);
    }

    /// Pays the day's own costs: electricity, licences, add-ons and tools.
    pub(super) fn pay_costs(&mut self, ground: &mut Ground<'_>) {
        let registry = ground.registry;
        let price = kwh_price(registry, ground.campus);
        let used = std::mem::take(&mut self.books.watt_minutes);
        let power = settle(
            &mut self.books.owed[0],
            u128::from(used) * u128::from(price),
            POWER_DIVISOR,
        );
        let monthly = |cents: i64| cents.max(0) as u128 * 12;
        let licences: u128 = self
            .members
            .keys()
            .map(|&gear| monthly(self.licence_fee(registry, gear).cents()))
            .sum();
        let licences = settle(&mut self.books.owed[1], licences, DAYS_PER_YEAR);
        let addons: u128 = self
            .clients
            .values()
            .filter(|c| c.state == ClientState::Active)
            .flat_map(|c| &c.addons)
            .filter_map(|a| registry.addon.get(a))
            .map(|a| monthly(a.spec.cost_cents))
            .sum();
        let addons = settle(&mut self.books.owed[2], addons, DAYS_PER_YEAR);
        let tools: u128 = self
            .automated
            .iter()
            .filter_map(|id| registry.ticket.get(id))
            .map(|t| monthly(t.spec.automate_monthly * 100))
            .sum();
        let suspending = self
            .auto_suspend
            .map_or(0, |_| monthly(super::AUTO_SUSPEND_MONTHLY.cents()));
        let tools = settle(&mut self.books.owed[3], tools + suspending, DAYS_PER_YEAR);
        let wages =
            monthly(self.monthly_wages(registry).cents()) * u128::from(ground.wage_percent) / 100;
        let wages = settle(&mut self.books.owed[4], wages, DAYS_PER_YEAR);
        let today = &mut self.books.today;
        today.power = today.power.plus(power);
        today.licences = today.licences.plus(licences);
        today.addons = today.addons.plus(addons);
        today.automation = today.automation.plus(tools);
        today.wages = today.wages.plus(wages);
        let total = [power, licences, addons, tools, wages]
            .into_iter()
            .fold(Money::ZERO, Money::plus);
        ground.company.cash = ground.company.cash.minus(total);
    }

    /// Notes charges that were taken elsewhere.
    pub(crate) fn record_fuel(&mut self, cost: Money) {
        self.books.today.fuel = self.books.today.fuel.plus(cost);
    }

    pub(crate) fn record_water(&mut self, cost: Money) {
        self.books.today.water = self.books.today.water.plus(cost);
    }

    pub(crate) fn record_resale(&mut self, paid: Money) {
        self.books.today.resale = self.books.today.resale.plus(paid);
    }

    pub(crate) fn record_licences(&mut self, cost: Money) {
        self.books.today.licences = self.books.today.licences.plus(cost);
    }

    pub(crate) fn record_tax(&mut self, cost: Money) {
        self.books.today.tax = self.books.today.tax.plus(cost);
    }

    /// Notes what links to other sites cost, among the utilities.
    pub(crate) fn record_links(&mut self, cost: Money) {
        self.books.today.utilities = self.books.today.utilities.plus(cost);
    }

    pub(crate) fn record_upkeep(&mut self, cost: Money) {
        self.books.today.upkeep = self.books.today.upkeep.plus(cost);
    }

    pub(crate) fn record_charges(&mut self, interest: Money, utilities: Money) {
        let today = &mut self.books.today;
        today.interest = today.interest.plus(interest);
        today.utilities = today.utilities.plus(utilities);
    }

    pub(super) fn count_debt(&mut self, ground: &mut Ground<'_>) {
        if ground.company.cash >= Money::ZERO || ground.company.unlimited {
            self.books.days_in_debt = 0;
            return;
        }
        self.books.days_in_debt = self.books.days_in_debt.saturating_add(1);
        if self.books.days_in_debt >= DEBT_DAYS.1 && !ground.campus.suspended() {
            ground.campus.set_suspended(true);
            self.tell(ground.date, "", "", Event::CutOff);
        }
    }

    /// Utilities come back once there is money for the fee.
    pub(super) fn settle_debt(&mut self, ground: &mut Ground<'_>) {
        if ground.campus.suspended() && ground.company.cash >= RECONNECT_FEE {
            ground.company.cash = ground.company.cash.minus(RECONNECT_FEE);
            self.books.today.utilities = self.books.today.utilities.plus(RECONNECT_FEE);
            self.books.days_in_debt = 0;
            ground.campus.set_suspended(false);
            self.tell(ground.date, "", "", Event::Reconnected);
        }
    }

    /// Charges for what went over this month's allowances.
    fn bill_overage(&mut self, ground: &mut Ground<'_>) {
        let mut total = Money::ZERO;
        for client in self.clients.values_mut() {
            let before = total;
            let terms = &client.terms;
            let allowed = u64::from(terms.size.traffic_gb) * 1000;
            let over = client.month_traffic_mb.saturating_sub(allowed);
            if allowed > 0 {
                let cents = u128::from(over) * terms.overage_tb.cents().max(0) as u128 / 1_000_000;
                total = total.plus(Money::from_cents(cents as i64));
            }
            let commit = u64::from(terms.size.commit_mbps) * 1000;
            if commit > 0 {
                let over = u64::from(client.percentile_95()).saturating_sub(commit);
                let each = terms.overage_mbps.cents().max(0) as u128;
                let cents = u128::from(over) * each / 1000;
                total = total.plus(Money::from_cents(cents as i64));
            }
            if terms.product == ProductKind::Colo {
                let included = u64::from(terms.size.watts) * u64::from(client.month_minutes);
                let over = client.month_watt_minutes.saturating_sub(included);
                let cents =
                    u128::from(over) * terms.overage_kwh.cents().max(0) as u128 / (60 * 1000);
                total = total.plus(Money::from_cents(cents as i64));
            }
            // Those who are behind owe this too.
            if let Some(arrears) = &mut client.arrears {
                arrears.owed = arrears.owed.plus(total.minus(before));
                total = before;
            }
            client.month_traffic_mb = 0;
            client.samples = 0;
            client.peaks.clear();
            client.month_watt_minutes = 0;
            client.month_minutes = 0;
            client.month_down = 0;
        }
        self.books.today.overage = self.books.today.overage.plus(total);
        ground.company.cash = ground.company.cash.plus(total);
    }

    /// Hands over the day's ledger and starts a new one.
    pub(crate) fn close_day(&mut self) -> Ledger {
        let day = std::mem::take(&mut self.books.today);
        self.hours.day_closed(day.net());
        if !std::mem::take(&mut self.books.filed) {
            self.books.month.add(&day);
        }
        day
    }

    /// The last day of a month: overage is billed, and the month is filed once
    /// the day itself is closed.
    pub(super) fn close_month(&mut self, ground: &mut Ground<'_>) {
        self.bill_overage(ground);
        let mut ledger = std::mem::take(&mut self.books.month);
        ledger.add(&self.books.today);
        if self.books.months.len() == MONTHS_KEPT {
            self.books.months.pop_front();
        }
        self.books.months.push_back(MonthSummary {
            year: ground.date.year(),
            month: ground.date.month(),
            ledger,
            clients: self.clients.len() as u32,
            reputation: self.reputation(),
        });
        self.books.filed = true;
        self.lost.clear();
        self.no_backup = 0;
    }
}
