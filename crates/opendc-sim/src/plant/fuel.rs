//! Diesel for the generators. All the tanks on the site are one store.

use opendc_data::Registry;
use serde::{Deserialize, Serialize};

use super::Plant;
use crate::{CommandError as E, Money};

/// How long a delivery takes in ordinary times,
pub const FUEL_LEAD_MINUTES: u64 = 24 * 60;
/// and while the power is out far and wide.
pub const FUEL_RUSH_MINUTES: u64 = 3 * 24 * 60;
/// The smallest delivery that can be ordered, in litres.
pub const MIN_FUEL_LITRES: u32 = 100;
/// The fee for coming out at all, in whole currency units.
const CALL_OUT: i64 = 60;
/// The price of fuel stays within these percentages of the usual.
const PRICE_RANGE: (u16, u16) = (80, 135);

/// A delivery on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuelOrder {
    pub litres: u32,
    pub arrives_tick: u64,
    pub paid: Money,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fuel {
    /// What is in the tanks, in millilitres.
    pub level_ml: u64,
    pub order: Option<FuelOrder>,
    /// Order a fill whenever the tanks are below this percentage.
    pub top_up_below: Option<u8>,
    /// What fuel costs today, in percent of the usual price.
    pub price_percent: u16,
}

impl Default for Fuel {
    fn default() -> Self {
        Self {
            level_ml: 0,
            order: None,
            top_up_below: None,
            price_percent: 100,
        }
    }
}

impl Fuel {
    /// Lets the price wander for a day. `roll` is a number from 0 to 6.
    pub(crate) fn drift(&mut self, roll: u32) {
        let moved = i32::from(self.price_percent) + roll as i32 - 3;
        let (low, high) = PRICE_RANGE;
        self.price_percent = moved.clamp(low.into(), high.into()) as u16;
    }
}

impl Plant {
    pub fn fuel(&self) -> &Fuel {
        &self.fuel
    }

    /// What the installed tanks hold between them, in litres.
    pub fn fuel_capacity(&self, registry: &Registry) -> u32 {
        self.gear()
            .filter(|(_, g)| g.installed)
            .filter_map(|(_, g)| Self::unit_of(registry, g))
            .fold(0, |sum, u| sum.saturating_add(u.tank_litres))
    }

    /// What a delivery would cost today.
    pub fn fuel_price(&self, registry: &Registry, litres: u32) -> Money {
        let per_litre = registry
            .region
            .get(self.region())
            .map_or(100, |r| i64::from(r.spec.diesel_cents));
        let cents = i64::from(litres) * per_litre * i64::from(self.fuel.price_percent) / 100;
        Money::from_units(CALL_OUT).plus(Money::from_cents(cents))
    }

    /// Room for more fuel, allowing for what is on its way, in litres.
    pub fn fuel_room(&self, registry: &Registry) -> u32 {
        let coming = self.fuel.order.map_or(0, |o| o.litres);
        let held = u32::try_from(self.fuel.level_ml.div_ceil(1000)).unwrap_or(u32::MAX);
        self.fuel_capacity(registry)
            .saturating_sub(held)
            .saturating_sub(coming)
    }

    /// Orders a delivery and returns what it costs.
    pub(crate) fn order_fuel(
        &mut self,
        registry: &Registry,
        arrives_tick: u64,
        litres: u32,
    ) -> Result<Money, E> {
        if self.fuel.order.is_some() {
            return Err(E::FuelOnTheWay);
        }
        if litres < MIN_FUEL_LITRES {
            return Err(E::TooLittleFuel);
        }
        if litres > self.fuel_room(registry) {
            return Err(E::NoTankRoom);
        }
        let paid = self.fuel_price(registry, litres);
        self.fuel.order = Some(FuelOrder {
            litres,
            arrives_tick,
            paid,
        });
        Ok(paid)
    }

    pub(crate) fn set_top_up(&mut self, below: Option<u8>) -> Result<(), E> {
        if self.fuel.top_up_below == below || below.is_some_and(|b| !(1..=95).contains(&b)) {
            return Err(E::NothingToDo);
        }
        self.fuel.top_up_below = below;
        Ok(())
    }

    /// Pours in a delivery that has arrived, and says how many litres it was.
    pub(crate) fn receive_fuel(&mut self, registry: &Registry, now: u64) -> Option<u32> {
        let order = self.fuel.order.filter(|o| now >= o.arrives_tick)?;
        self.fuel.order = None;
        let most = u64::from(self.fuel_capacity(registry)) * 1000;
        self.fuel.level_ml = (self.fuel.level_ml + u64::from(order.litres) * 1000).min(most);
        Some(order.litres)
    }

    /// The litres an automatic top-up would order now, if it is due.
    pub(crate) fn top_up_due(&self, registry: &Registry) -> Option<u32> {
        let below = u64::from(self.fuel.top_up_below?);
        let capacity = u64::from(self.fuel_capacity(registry));
        let room = self.fuel_room(registry);
        let low = self.fuel.level_ml < capacity * 1000 * below / 100;
        (self.fuel.order.is_none() && low && room >= MIN_FUEL_LITRES).then_some(room)
    }

    /// Fuel cannot outlast the tanks it was in.
    pub(crate) fn spill_over(&mut self, registry: &Registry) {
        let most = u64::from(self.fuel_capacity(registry)) * 1000;
        self.fuel.level_ml = self.fuel.level_ml.min(most);
    }
}
