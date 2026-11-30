//! What things in the store fetch when sold. A buyer pays a share of what the
//! shop asks today for the same thing, and less for what is worn or faulty.
//! The shares are listed in docs/DESIGN.md.

use opendc_data::defs::{Media, SlotKind};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{DriveWear, Gear, Kind, Place, Plant, Stock, WEAR_DUE};
use crate::server::{Design, Goods, Shop, Slot};
use crate::{CommandError as E, Money, TICKS_PER_DAY};

/// What a buyer pays for something that is as it should be, in percent of
/// today's price.
pub const RESALE_PERCENT: u32 = 75;
/// What is broken, or a drive on its way out, goes for scrap: this much of
/// today's price.
pub const SCRAP_PERCENT: u32 = 5;
/// What a fault leaves of an item's value, in percent,
const FAULTY_LEAVES: u32 = 40;
/// and a dead fan of a server's case.
const DEAD_FAN_LEAVES: u32 = 50;
/// Cooling equipment loses this much of its value, in percent, by the time it
/// is due for a service, and at most twice that.
const WEAR_COSTS: u32 = 20;
/// Batteries as old as they are meant to get leave this much of a unit's
/// value, in percent.
const OLD_BATTERIES_LEAVE: u32 = 70;
/// A spinning drive has lost all but a fifth of its value after this many
/// hours,
const HDD_HOURS: u32 = 60_000;
/// and a solid state drive loses a percent for each this many hours, besides
/// what has been written to it.
const SSD_HOURS_A_PERCENT: u32 = 2_000;
/// What a drive bought used has typically been through.
const TYPICAL_USED_HDD: DriveWear = DriveWear {
    hours: 27_500,
    written_ppm: 0,
    bad_sectors: 0,
    days_left: 0,
};
const TYPICAL_USED_SSD: DriveWear = DriveWear {
    hours: 25_000,
    written_ppm: 425_000,
    bad_sectors: 0,
    days_left: 0,
};

/// Something in the store to sell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaleItem {
    /// A rack, a piece of equipment or a whole server.
    Gear(u32),
    /// Spare parts other than drives.
    Spare { part: Id, count: u16 },
    /// A spare drive, by its place among those of its kind.
    Drive { part: Id, index: u32 },
}

/// How much is known of what is being valued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// What the company knows, for a quote. `live` is whether the condition of
    /// equipment is watched, and not only seen when it is checked.
    Quote { live: bool },
    /// What the buyer finds on testing it.
    Tested,
}

fn percent_of(amount: Money, percent: u32) -> Money {
    Money::from_cents(amount.cents().saturating_mul(percent.into()) / 100)
}

/// How good a drive is on a scale where a new one is 100.
fn drive_health(wear: DriveWear, media: Media) -> u32 {
    match media {
        Media::Hdd => 100u32
            .saturating_sub(wear.hours.saturating_mul(100) / HDD_HOURS)
            .max(20),
        Media::Ssd => {
            let age = 100u32
                .saturating_sub(wear.hours / SSD_HOURS_A_PERCENT)
                .max(70);
            (100u32.saturating_sub(wear.percent()) * age / 100).max(10)
        }
    }
}

/// What one drive fetches. A model sold as used is already priced as worn,
/// so only wear beyond what such a drive usually has counts against it.
fn drive_value(registry: &Registry, shop: &Shop, part: &Id, wear: DriveWear) -> Option<Money> {
    let price = price_today(registry, shop, part)?;
    if wear.failing() || wear.bad_sectors > 0 {
        return Some(percent_of(price, SCRAP_PERCENT));
    }
    let media = registry.drive.get(part)?.spec.item.media;
    let health = drive_health(wear, media);
    let used = registry.listing(part).is_some_and(|l| l.used);
    let share = if used {
        let typical = match media {
            Media::Hdd => TYPICAL_USED_HDD,
            Media::Ssd => TYPICAL_USED_SSD,
        };
        (health * 100 / drive_health(typical, media)).min(100)
    } else {
        health
    };
    Some(percent_of(price, RESALE_PERCENT * share / 100))
}

/// What the shop asks today for one of a part.
fn price_today(registry: &Registry, shop: &Shop, part: &Id) -> Option<Money> {
    let goods = Goods::Part {
        part: part.clone(),
        length_m: 0,
    };
    shop.goods_price(registry, &goods)
}

impl Plant {
    /// What something in the store fetches. `dead` are the slots of a
    /// server's drives that have died.
    pub(crate) fn resale(
        &self,
        registry: &Registry,
        shop: &Shop,
        item: &SaleItem,
        look: Look,
        now: u64,
        dead: &[Slot],
    ) -> Result<Money, E> {
        match item {
            &SaleItem::Gear(id) => {
                let gear = self.item(id).ok_or(E::NoSuchGear)?;
                if gear.place != Place::Store {
                    return Err(E::NotInStore);
                }
                match &gear.kind {
                    Kind::Client(_) => Err(E::ClientEquipment),
                    Kind::Server { design, .. } => {
                        self.server_value(registry, shop, (id, gear), design, look, dead)
                    }
                    kind => {
                        let part = kind.part().ok_or(E::CannotSell)?;
                        let price = price_today(registry, shop, part).ok_or(E::CannotSell)?;
                        let mut value = percent_of(price, condition(gear, look, now));
                        let fitted = gear.fitting.as_ref();
                        if let Some(price) = fitted.and_then(|f| price_today(registry, shop, f)) {
                            value = value.plus(percent_of(price, RESALE_PERCENT));
                        }
                        Ok(value)
                    }
                }
            }
            SaleItem::Spare { part, count } => {
                // A cable has been cut to length, and nobody wants it.
                if registry.cable.contains_key(part) || registry.drive.contains_key(part) {
                    return Err(E::CannotSell);
                }
                let stock = Stock {
                    part: part.clone(),
                    length_m: 0,
                };
                if *count == 0 || self.spare_count(&stock) < u32::from(*count) {
                    return Err(E::NoSuchSpare);
                }
                let price = price_today(registry, shop, part).ok_or(E::CannotSell)?;
                let each = percent_of(price, RESALE_PERCENT);
                Ok(Money::from_cents(
                    each.cents().saturating_mul((*count).into()),
                ))
            }
            SaleItem::Drive { part, index } => {
                let wear = usize::try_from(*index)
                    .ok()
                    .and_then(|i| self.spare_drives(part).get(i))
                    .ok_or(E::NoSuchDrive)?;
                drive_value(registry, shop, part, *wear).ok_or(E::CannotSell)
            }
        }
    }

    /// A server fetches what its parts would, each as it is.
    fn server_value(
        &self,
        registry: &Registry,
        shop: &Shop,
        (id, gear): (u32, &Gear),
        design: &Design,
        look: Look,
        dead: &[Slot],
    ) -> Result<Money, E> {
        let nodes = registry
            .chassis
            .get(&design.chassis)
            .map_or(1, |c| i64::from(c.spec.item.nodes.max(1)));
        let charged = |part: &Id| {
            let listing = crate::server::part_listing(registry, part).ok_or(E::CannotSell)?;
            Ok::<_, E>(shop.charged(Money::from_units(listing.price)))
        };
        let many =
            |value: Money, count: i64| Money::from_cents(value.cents().saturating_mul(count));
        let health = &gear.health;
        let tested = look == Look::Tested;
        let fan_dead = health.dead_fan && (tested || !health.unseen_fan);
        let case = if fan_dead {
            RESALE_PERCENT * DEAD_FAN_LEAVES / 100
        } else {
            RESALE_PERCENT
        };
        let mut value = percent_of(charged(&design.chassis)?, case).plus(many(
            percent_of(charged(&design.board)?, RESALE_PERCENT),
            nodes,
        ));
        for fit in design.parts() {
            let psu = fit.slot.kind == SlotKind::Psu;
            let count = if psu { 1 } else { nodes };
            let drive = registry.drive.contains_key(&fit.part);
            let one = if drive && dead.contains(&fit.slot) {
                percent_of(charged(&fit.part)?, SCRAP_PERCENT)
            } else if drive {
                let wear = self.drive_wear(id, fit.slot);
                drive_value(registry, shop, &fit.part, wear).ok_or(E::CannotSell)?
            } else if psu && dead_supply(health, fit.slot, tested) {
                percent_of(charged(&fit.part)?, SCRAP_PERCENT)
            } else {
                percent_of(charged(&fit.part)?, RESALE_PERCENT)
            };
            value = value.plus(many(one, count));
        }
        Ok(value)
    }

    /// Takes something sold out of the store, and returns what it was, with
    /// the name a server goes by.
    pub(crate) fn hand_over(
        &mut self,
        registry: &Registry,
        item: &SaleItem,
    ) -> Result<(Goods, String, u16), E> {
        let part = |part: &Id| Goods::Part {
            part: part.clone(),
            length_m: 0,
        };
        let named = |id: &Id| registry.name_of(id).unwrap_or_default().to_owned();
        match item {
            &SaleItem::Gear(id) => {
                let gear = self.item(id).ok_or(E::NoSuchGear)?;
                let sold = match &gear.kind {
                    Kind::Server { design, .. } => (
                        Goods::Server(Box::new(design.clone())),
                        gear.name.clone(),
                        1,
                    ),
                    kind => {
                        let of = kind.part().ok_or(E::CannotSell)?;
                        (part(of), named(of), 1)
                    }
                };
                self.take_out(id);
                self.forget_gear(id);
                Ok(sold)
            }
            SaleItem::Spare { part: of, count } => {
                let stock = Stock {
                    part: of.clone(),
                    length_m: 0,
                };
                for _ in 0..*count {
                    if !self.take_spare(&stock) {
                        return Err(E::NoSuchSpare);
                    }
                }
                Ok((part(of), named(of), *count))
            }
            SaleItem::Drive { part: of, index } => {
                let index = usize::try_from(*index).map_err(|_| E::NoSuchDrive)?;
                self.unshelve_drive(of, index).ok_or(E::NoSuchDrive)?;
                Ok((part(of), named(of), 1))
            }
        }
    }
}

/// Whether the supply in a slot is dead, as far as this look can tell.
fn dead_supply(health: &super::Health, slot: Slot, tested: bool) -> bool {
    let socket = slot.index;
    health.psu_dead(socket) && (tested || health.unseen_psus & (1u8 << socket.min(7)) == 0)
}

/// What a piece of equipment other than a server fetches, in percent of
/// today's price.
fn condition(gear: &Gear, look: Look, now: u64) -> u32 {
    let care = &gear.care;
    if care.broken {
        return SCRAP_PERCENT;
    }
    let (faulty, wear) = match look {
        Look::Tested => (care.faulty, care.wear),
        Look::Quote { live } => (
            care.faulty && care.known,
            if live { care.wear } else { care.seen_wear },
        ),
    };
    let mut share = RESALE_PERCENT * 100;
    if matches!(gear.kind, Kind::Cooler(_)) {
        let lost = (u64::from(wear) * u64::from(WEAR_COSTS) / u64::from(WEAR_DUE))
            .min(u64::from(WEAR_COSTS) * 2) as u32;
        share = share * (100 - lost) / 100;
    }
    if let Some(since) = care.batteries {
        let days = now.saturating_sub(since) / u64::from(TICKS_PER_DAY);
        let lost = (days.min(super::BATTERY_LIFE_DAYS) * u64::from(100 - OLD_BATTERIES_LEAVE)
            / super::BATTERY_LIFE_DAYS) as u32;
        share = share * (100 - lost) / 100;
    }
    if faulty {
        share = share * FAULTY_LEAVES / 100;
    }
    share / 100
}
