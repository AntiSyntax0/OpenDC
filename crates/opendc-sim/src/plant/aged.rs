//! Equipment that was running for a while before the game began, as on a site
//! that was bought from someone else.

use opendc_data::Registry;
use opendc_data::defs::Media;

use super::{Component, DUST_LIMIT, Failing, Kind, Plant, WEAR_DUE};

/// Hours a day that drives are powered.
const HOURS_A_DAY: u32 = 24;
/// Of a solid state drive's rated writes, the millionths a day of ordinary
/// work uses up.
const WRITTEN_PPM_A_DAY: u32 = 250;
/// The most of its rated writes an old drive has used up.
const MOST_WRITTEN_PPM: u32 = 800_000;
/// Days for a server to gather a point of dust.
const DAYS_A_DUST_POINT: u16 = 25;
/// Days of a fault that is on its way, before the part gives out.
const FAILING_DAYS: u8 = 5;

impl Plant {
    /// Ages what is in place by some days of running: drives have their
    /// hours and writes, servers gather dust short of a cleaning and cooling
    /// units wear short of a service.
    pub(crate) fn age_at_start(&mut self, registry: &Registry, days: u16) {
        if days == 0 {
            return;
        }
        let servers: Vec<u32> = self
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Server { .. }))
            .map(|(id, _)| id)
            .collect();
        for gear in servers {
            for (slot, part) in self.drives_in(registry, gear) {
                let ssd = registry
                    .drive
                    .get(&part)
                    .is_some_and(|d| d.spec.item.media == Media::Ssd);
                let wear = self.drive_wear_mut(gear, slot);
                wear.hours = wear.hours.max(u32::from(days) * HOURS_A_DAY);
                if ssd {
                    let written = u32::from(days) * WRITTEN_PPM_A_DAY;
                    wear.written_ppm = wear.written_ppm.max(written.min(MOST_WRITTEN_PPM));
                }
            }
            if let Some(health) = self.health_mut(gear) {
                let dust = (days / DAYS_A_DUST_POINT).min(u16::from(DUST_LIMIT) - 10);
                health.dust = health.dust.max(dust as u8);
            }
        }
        for gear in self.gear.values_mut() {
            if matches!(gear.kind, Kind::Cooler(_)) {
                gear.care.wear = gear.care.wear.max(WEAR_DUE * 3 / 4);
            }
        }
    }

    /// Has a server's part start to fail: it gives out in a few days.
    pub(crate) fn start_failing(&mut self, gear: u32, part: Component) {
        if let Some(health) = self.health_mut(gear) {
            health.failing = Some(Failing {
                part,
                days_left: FAILING_DAYS,
            });
        }
    }

    /// Gives the first drive of a server bad sectors: it is on its way out.
    pub(crate) fn start_drive_failing(&mut self, registry: &Registry, gear: u32) -> bool {
        let Some((slot, _)) = self.drives_in(registry, gear).into_iter().next() else {
            return false;
        };
        let wear = self.drive_wear_mut(gear, slot);
        wear.bad_sectors = wear.bad_sectors.max(40);
        wear.days_left = FAILING_DAYS;
        true
    }

    /// Makes a cooling unit overdue for its service.
    pub(crate) fn wear_out_cooling(&mut self, gear: u32) {
        if let Some(item) = self.gear.get_mut(&gear) {
            item.care.wear = item.care.wear.max(WEAR_DUE + WEAR_DUE / 3);
        }
    }
}
