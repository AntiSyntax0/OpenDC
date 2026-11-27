//! Saved designs, servers on order and servers waiting to be installed.

use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Design, part_listing, report, unavailable};
use crate::command::valid_name;
use crate::{CommandError, Money};

pub const MAX_DESIGNS: usize = 100;
/// Orders on the way at once.
pub const MAX_ORDERS: usize = 100;
pub const MAX_STORED: usize = 1000;
/// Servers in one order.
pub const MAX_ORDER_COUNT: u8 = 20;
/// Putting a server together, once its parts are in.
pub const ASSEMBLY_MINUTES: u64 = 2 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDesign {
    pub number: u32,
    pub name: String,
    pub design: Design,
}

/// Servers that have been paid for and not yet delivered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub number: u32,
    pub name: String,
    pub design: Design,
    pub count: u8,
    /// What was paid for all of them.
    pub paid: Money,
    pub ordered_tick: u64,
    pub arrives_tick: u64,
}

/// A delivered server, waiting in storage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub number: u32,
    pub name: String,
    pub design: Design,
    pub delivered_tick: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shop {
    designs: Vec<SavedDesign>,
    orders: Vec<Order>,
    storage: Vec<Server>,
    /// The last number given to a design, an order or a server.
    numbered: u32,
}

/// What every part of a design costs together, if all of them exist.
pub fn price(registry: &Registry, design: &Design) -> Option<Money> {
    parts_of(design).try_fold(Money::ZERO, |sum, id| {
        let listing = part_listing(registry, id)?;
        Some(sum.plus(Money::from_units(listing.price)))
    })
}

/// How long from ordering to delivery. The part that takes longest to come
/// sets the date.
pub fn delivery_minutes(registry: &Registry, design: &Design) -> u64 {
    let slowest = parts_of(design)
        .filter_map(|id| part_listing(registry, id))
        .map(|listing| listing.lead_hours)
        .max()
        .unwrap_or(0);
    u64::from(slowest) * 60 + ASSEMBLY_MINUTES
}

fn parts_of(design: &Design) -> impl Iterator<Item = &Id> {
    [&design.chassis, &design.board]
        .into_iter()
        .chain(design.parts().iter().map(|fit| &fit.part))
}

impl Shop {
    /// Saved designs, oldest first.
    pub fn designs(&self) -> &[SavedDesign] {
        &self.designs
    }

    pub fn design(&self, number: u32) -> Option<&SavedDesign> {
        self.designs.iter().find(|d| d.number == number)
    }

    /// Orders on the way, oldest first.
    pub fn orders(&self) -> &[Order] {
        &self.orders
    }

    /// Delivered servers, oldest first.
    pub fn storage(&self) -> &[Server] {
        &self.storage
    }

    fn next_number(&mut self) -> u32 {
        self.numbered += 1;
        self.numbered
    }

    /// Saves a new design, or replaces the one with the given number. A design
    /// need not be finished to be saved.
    pub(crate) fn save(
        &mut self,
        number: Option<u32>,
        name: &str,
        design: &Design,
    ) -> Result<(), CommandError> {
        if !valid_name(name) {
            return Err(CommandError::InvalidName);
        }
        // More lines than any server has slots would only bloat the state.
        if !design.is_tidy() || design.parts().len() > 512 {
            return Err(CommandError::BadDesign);
        }
        match number {
            Some(number) => {
                let saved = self.designs.iter_mut().find(|d| d.number == number);
                let saved = saved.ok_or(CommandError::UnknownDesign)?;
                name.clone_into(&mut saved.name);
                saved.design.clone_from(design);
            }
            None => {
                if self.designs.len() >= MAX_DESIGNS {
                    return Err(CommandError::TooManyDesigns);
                }
                let number = self.next_number();
                self.designs.push(SavedDesign {
                    number,
                    name: name.to_owned(),
                    design: design.clone(),
                });
            }
        }
        Ok(())
    }

    pub(crate) fn delete(&mut self, number: u32) -> Result<(), CommandError> {
        let before = self.designs.len();
        self.designs.retain(|d| d.number != number);
        if self.designs.len() == before {
            return Err(CommandError::UnknownDesign);
        }
        Ok(())
    }

    /// Places an order and returns what it costs.
    pub(crate) fn order(
        &mut self,
        registry: &Registry,
        (date, now): (Date, u64),
        name: &str,
        design: &Design,
        count: u8,
    ) -> Result<Money, CommandError> {
        if !valid_name(name) {
            return Err(CommandError::InvalidName);
        }
        if count == 0 {
            return Err(CommandError::NothingToDo);
        }
        let waiting: usize = self.orders.iter().map(|o| usize::from(o.count)).sum();
        if count > MAX_ORDER_COUNT || self.orders.len() >= MAX_ORDERS {
            return Err(CommandError::TooMuchAtOnce);
        }
        if self.storage.len() + waiting + usize::from(count) > MAX_STORED {
            return Err(CommandError::StorageFull);
        }
        if !design.is_tidy() || !report(registry, design).complete() {
            return Err(CommandError::BadDesign);
        }
        if parts_of(design).any(|id| unavailable(registry, id, date).is_some()) {
            return Err(CommandError::NotSold);
        }
        let each = price(registry, design).ok_or(CommandError::UnknownItem)?;
        let paid = Money::from_cents(each.cents().saturating_mul(i64::from(count)));
        let number = self.next_number();
        self.orders.push(Order {
            number,
            name: name.to_owned(),
            design: design.clone(),
            count,
            paid,
            ordered_tick: now,
            arrives_tick: now.saturating_add(delivery_minutes(registry, design)),
        });
        Ok(paid)
    }

    /// Cancels an order and returns what had been paid for it.
    pub(crate) fn cancel(&mut self, number: u32) -> Result<Money, CommandError> {
        let found = self.orders.iter().position(|o| o.number == number);
        let index = found.ok_or(CommandError::UnknownOrder)?;
        Ok(self.orders.remove(index).paid)
    }

    /// Takes in whatever has arrived.
    pub(crate) fn step(&mut self, now: u64) {
        while let Some(index) = self.orders.iter().position(|o| o.arrives_tick <= now) {
            let order = self.orders.remove(index);
            for _ in 0..order.count {
                let number = self.next_number();
                self.storage.push(Server {
                    number,
                    name: order.name.clone(),
                    design: order.design.clone(),
                    delivered_tick: now,
                });
            }
        }
    }
}
