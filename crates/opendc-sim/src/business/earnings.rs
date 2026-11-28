//! What one server brings in and what it costs, as things stand. The books
//! add these up for the whole company; this is for looking at one machine.

use opendc_data::Registry;
use opendc_data::defs::ContractKind;

use super::money::kwh_price;
use super::{ClientState, ContractState};
use crate::plant::PowerFlow;
use crate::{GameState, Money};

/// The hours in a month, taken as a twelfth of a year.
const HOURS_A_MONTH: u64 = 730;

/// A month at today's prices and today's draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Earnings {
    /// What the clients and contracts on it pay.
    pub income: Money,
    /// The electricity it draws.
    pub power: Money,
    /// The licences of its system.
    pub licences: Money,
    /// What the add-ons of its clients cost to provide.
    pub addons: Money,
    /// Whether it does work whose pay cannot be shared out by server: batch
    /// jobs of its pool, or keeping backups.
    pub other_work: bool,
}

impl Earnings {
    pub fn costs(&self) -> Money {
        self.power.plus(self.licences).plus(self.addons)
    }

    pub fn net(&self) -> Money {
        self.income.minus(self.costs())
    }
}

impl GameState {
    pub fn earnings(&self, registry: &Registry, flow: &PowerFlow, gear: u32) -> Earnings {
        let business = self.business();
        let mut earnings = Earnings {
            licences: business.licence_fee(registry, gear),
            ..Earnings::default()
        };
        for client in business.hosted(gear) {
            if client.state != ClientState::Active {
                continue;
            }
            earnings.income = earnings.income.plus(client.price_today());
            for addon in &client.addons {
                let cost = registry.addon.get(addon).map_or(0, |a| a.spec.cost_cents);
                earnings.addons = earnings.addons.plus(Money::from_cents(cost));
            }
        }
        let pool = business.member(gear).map(|m| m.pool);
        for contract in business.contracts() {
            if contract.job.kind == ContractKind::Batch {
                earnings.other_work |= pool == Some(contract.pool);
                continue;
            }
            let here = contract.places.iter().filter(|u| u.host == Some(gear));
            let units = i64::try_from(here.count()).unwrap_or(0);
            if units > 0 && contract.state == ContractState::Active {
                let share = contract.job.pay.cents().saturating_mul(units)
                    / i64::from(contract.job.units.max(1));
                earnings.income = earnings.income.plus(Money::from_cents(share));
            }
        }
        let backs = |backup: Option<(u32, u32, bool)>| backup.is_some_and(|(g, ..)| g == gear);
        earnings.other_work |= business.clients().any(|c| backs(c.backup))
            || business
                .contracts()
                .any(|c| c.places.iter().any(|u| backs(u.backup)));
        let watts = flow.devices.get(&gear).map_or(0, |d| d.watts);
        // The price is in thousandths of a unit for each kilowatt hour.
        let price = kwh_price(registry, self.campus());
        let cents = u64::from(watts) * HOURS_A_MONTH * price / 10_000;
        earnings.power = Money::from_cents(i64::try_from(cents).unwrap_or(i64::MAX));
        earnings
    }
}
