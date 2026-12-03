//! Servers that hang, and the power supplies and fans that die in them. With a
//! management controller that can be reached, a hung server is restarted at
//! once, and a part that is going gives a few days' notice. Without one it
//! waits for the technician, and a dead part is only found on the morning
//! round.

use opendc_data::Id;

use super::{Business, Event, Ground};
use crate::Money;
use crate::plant::{
    CPU_ERRORS, CPU_PRICE, Component, DUST_LIMIT, DUST_MOST, FAN_PRICE, Failing, Kind,
    MEMORY_ERRORS, MEMORY_PRICE, PowerFlow, SAG_ERRORS, SAG_PRICE, Stock, psus_of,
};

/// The chance that a running server hangs in a day, out of [`CHANCES`].
const HANG_A_DAY: u32 = 300;
/// The same for each of its power supplies dying, and for one of its fans.
const PSU_A_DAY: u32 = 14;
const FAN_A_DAY: u32 = 16;
const CHANCES: u32 = 100_000;
/// The same for a server starting to give memory errors, and for a processor
/// to.
const MEMORY_A_DAY: u32 = 3;
const CPU_A_DAY: u32 = 2;
/// And for a power supply to start to sag, which trips its server.
const SAG_A_DAY: u32 = 2;
/// How many times as likely a server with errors is to hang: memory errors
/// crash it, and a failing processor does now and then.
const MEMORY_CRASH_TIMES: u32 = 12;
const CPU_CRASH_TIMES: u32 = 4;
const SAG_TRIP_TIMES: u32 = 8;
/// How long a part that has given notice has: the least, and how many days
/// above it.
const NOTICE: (u32, u32) = (4, 8);
/// When the morning round finds what nothing reported.
const ROUND_HOUR: u32 = 8;

fn name_of(ground: &Ground<'_>, gear: u32) -> String {
    ground
        .plant
        .item(gear)
        .map_or_else(String::new, |g| g.name.clone())
}

/// What a part is called in the news: a supply by its name.
fn part_name(ground: &Ground<'_>, gear: u32, part: Component) -> String {
    psu_in(ground, gear, part)
        .and_then(|id| ground.registry.name_of(&id).map(str::to_owned))
        .unwrap_or_default()
}

/// The kind of power supply that feeds a socket.
fn psu_in(ground: &Ground<'_>, gear: u32, part: Component) -> Option<Id> {
    let Component::Psu(socket) = part else {
        return None;
    };
    let item = ground.plant.item(gear)?;
    psus_of(ground.registry, &item.kind)
        .get(usize::from(socket))
        .cloned()
}

/// The company's own servers that are in place.
fn servers(ground: &Ground<'_>) -> Vec<u32> {
    ground
        .plant
        .gear()
        .filter(|(_, g)| g.installed && matches!(g.kind, Kind::Server { .. }))
        .map(|(id, _)| id)
        .collect()
}

impl Business {
    /// Restarts the hung servers whose management controllers can now be
    /// reached.
    pub(super) fn reach_controllers(
        &mut self,
        ground: &mut Ground<'_>,
        managed: &std::collections::BTreeSet<u32>,
    ) {
        for gear in ground.plant.note_managed(managed) {
            let server = name_of(ground, gear);
            self.tell(ground.date, &server, "", Event::RemoteRestart);
        }
    }

    /// An hour in which any running server may stop answering.
    pub(super) fn hang_servers(&mut self, ground: &mut Ground<'_>, power: &PowerFlow) {
        let chance = HANG_A_DAY * u32::from(self.failure_percent) / 100;
        if chance == 0 {
            return;
        }
        let running: Vec<u32> = self
            .members
            .keys()
            .copied()
            .filter(|&g| power.running(g))
            .collect();
        for gear in running {
            let Some(item) = ground.plant.item(gear) else {
                continue;
            };
            let mut times = 1;
            if item.health.errors & MEMORY_ERRORS != 0 {
                times = times.max(MEMORY_CRASH_TIMES);
            }
            if item.health.errors & CPU_ERRORS != 0 {
                times = times.max(CPU_CRASH_TIMES);
            }
            if item.health.errors & SAG_ERRORS != 0 {
                times = times.max(SAG_TRIP_TIMES);
            }
            if item.health.hung || ground.rng.below(CHANCES * 24) >= chance * times {
                continue;
            }
            let server = name_of(ground, gear);
            let Some(health) = ground.plant.health_mut(gear) else {
                continue;
            };
            if health.managed {
                // Restarted before anyone has had to walk.
                self.tell(ground.date, &server, "", Event::RemoteRestart);
            } else {
                health.hung = true;
                // A crash is when the errors are noticed.
                let found = std::mem::take(&mut health.unseen_errors);
                ground.plant.add_restart_work(gear);
                self.tell(ground.date, &server, "", Event::ServerHung);
                self.tell_errors(ground, gear, found);
            }
        }
    }

    /// A day in the life of every power supply and fan.
    pub(super) fn age_hardware(&mut self, ground: &mut Ground<'_>) {
        for gear in servers(ground) {
            let Some(item) = ground.plant.item(gear) else {
                continue;
            };
            let supplies = psus_of(ground.registry, &item.kind).len().min(8) as u8;
            // Heat and bad air are as hard on these as on drives.
            let heat = item.climate.stress_percent() as u32;
            let health = item.health;
            self.age_inside(ground, gear, heat);
            if let Some(failing) = health.failing {
                let left = failing.days_left.saturating_sub(1);
                if left == 0 {
                    self.part_dies(ground, gear, failing.part);
                } else if let Some(health) = ground.plant.health_mut(gear) {
                    health.failing = Some(Failing {
                        days_left: left,
                        ..failing
                    });
                }
                continue;
            }
            let percent = u32::from(self.failure_percent) * heat / 100;
            let parts = (0..supplies)
                .map(|i| (Component::Psu(i), PSU_A_DAY))
                .chain([(Component::Fan, FAN_A_DAY)]);
            for (part, rate) in parts {
                let chance = rate * percent / 100;
                if chance == 0 || health.dead(part) || ground.rng.below(CHANCES) >= chance {
                    continue;
                }
                let notice = NOTICE.0 + ground.rng.below(NOTICE.1);
                if health.managed {
                    let what = part_name(ground, gear, part);
                    if let Some(health) = ground.plant.health_mut(gear) {
                        health.failing = Some(Failing {
                            part,
                            days_left: notice as u8,
                        });
                    }
                    let event = if matches!(part, Component::Psu(_)) {
                        Event::SupplyFailing
                    } else {
                        Event::FanFailing
                    };
                    let server = name_of(ground, gear);
                    self.tell(ground.date, &server, &what, event);
                } else {
                    self.part_dies(ground, gear, part);
                }
                // One thing at a time.
                break;
            }
        }
    }

    /// A day of dust gathering in a server, and of memory and processors
    /// starting to give errors.
    fn age_inside(&mut self, ground: &mut Ground<'_>, gear: u32, heat: u32) {
        if self.failure_percent == 0 {
            return;
        }
        let Some(item) = ground.plant.item(gear) else {
            return;
        };
        let (health, hot) = (item.health, item.climate.hot_today > 0);
        // A day's dust, more where it runs hot and the fans work hard.
        let before = health.dust;
        let dust = before.saturating_add(1 + u8::from(hot)).min(DUST_MOST);
        let mut started = 0;
        for (bit, rate) in [
            (MEMORY_ERRORS, MEMORY_A_DAY),
            (CPU_ERRORS, CPU_A_DAY),
            (SAG_ERRORS, SAG_A_DAY),
        ] {
            let chance = rate * u32::from(self.failure_percent) * heat / 100 / 100;
            if health.errors & bit == 0 && chance > 0 && ground.rng.below(CHANCES) < chance {
                started |= bit;
            }
        }
        let managed = health.managed;
        if let Some(health) = ground.plant.health_mut(gear) {
            health.dust = dust;
            health.errors |= started;
            // A management controller reads them out; otherwise they wait to
            // be noticed.
            if !managed {
                health.unseen_errors |= started;
            }
        }
        let server = name_of(ground, gear);
        if before < DUST_LIMIT && dust >= DUST_LIMIT {
            self.tell(ground.date, &server, "", Event::Dusty);
        }
        if managed {
            self.tell_errors(ground, gear, started);
        }
    }

    /// Says what has been found to give errors.
    fn tell_errors(&mut self, ground: &Ground<'_>, gear: u32, found: u8) {
        let server = name_of(ground, gear);
        for (bit, event) in [
            (MEMORY_ERRORS, Event::MemoryErrors),
            (CPU_ERRORS, Event::CpuErrors),
            (SAG_ERRORS, Event::SupplySags),
        ] {
            if found & bit != 0 {
                self.tell(ground.date, &server, "", event);
            }
        }
    }

    /// A power supply or a fan stops for good.
    pub(crate) fn part_dies(&mut self, ground: &mut Ground<'_>, gear: u32, part: Component) {
        let Some(item) = ground.plant.item(gear) else {
            return;
        };
        let health = item.health;
        if health.dead(part) {
            return;
        }
        // A server that loses its last supply goes dark, and that is noticed.
        let supplies = psus_of(ground.registry, &item.kind).len().min(8) as u8;
        let dark = matches!(part, Component::Psu(_))
            && (0..supplies).all(|i| Component::Psu(i) == part || health.psu_dead(i));
        let seen = health.managed || dark;
        if let Some(health) = ground.plant.health_mut(gear) {
            health.kill(part, seen);
        }
        if seen {
            self.tell_dead(ground, gear, part);
        }
    }

    fn tell_dead(&mut self, ground: &mut Ground<'_>, gear: u32, part: Component) {
        let event = if matches!(part, Component::Psu(_)) {
            Event::SupplyFailed
        } else {
            Event::FanFailed
        };
        let (server, what) = (name_of(ground, gear), part_name(ground, gear, part));
        self.tell(ground.date, &server, &what, event);
    }

    /// What nothing reported is found when someone walks past.
    pub(super) fn morning_round(&mut self, ground: &mut Ground<'_>, hour: u32) {
        if hour != ROUND_HOUR {
            return;
        }
        let mut found = Vec::new();
        let mut revealed = Vec::new();
        for gear in servers(ground) {
            let Some(health) = ground.plant.health_mut(gear) else {
                continue;
            };
            let supplies = (0..8).filter(|&i| health.unseen_psus & (1 << i) != 0);
            found.extend(supplies.map(|i| (gear, Component::Psu(i))));
            if health.unseen_fan {
                found.push((gear, Component::Fan));
            }
            (health.unseen_psus, health.unseen_fan) = (0, false);
            let errors = std::mem::take(&mut health.unseen_errors);
            if errors != 0 {
                revealed.push((gear, errors));
            }
        }
        for (gear, part) in found {
            self.tell_dead(ground, gear, part);
        }
        for (gear, errors) in revealed {
            self.tell_errors(ground, gear, errors);
        }
    }

    /// Gives the technician each part there is something to put in place of.
    /// Supplies come from the spares in the store, and fans from the
    /// technician's own box.
    pub(super) fn queue_repairs(&mut self, ground: &mut Ground<'_>) {
        // A job that is off the technician's list gives its spare back.
        let dropped: Vec<(u32, u8)> = self
            .supplies_out
            .keys()
            .copied()
            .filter(|&(gear, socket)| !ground.plant.has_repair_work(gear, Component::Psu(socket)))
            .collect();
        for at in dropped {
            if let Some(part) = self.supplies_out.remove(&at) {
                ground.plant.put_spare(Stock { part, length_m: 0 });
            }
        }
        for gear in servers(ground) {
            let Some(item) = ground.plant.item(gear) else {
                continue;
            };
            let wanting: Vec<Component> = item.health.wanting().collect();
            for part in wanting {
                if ground.plant.has_repair_work(gear, part) {
                    continue;
                }
                if let Component::Psu(socket) = part {
                    let Some(psu) = psu_in(ground, gear, part) else {
                        continue;
                    };
                    let stock = Stock {
                        part: psu.clone(),
                        length_m: 0,
                    };
                    if !ground.plant.take_spare(&stock) {
                        continue;
                    }
                    self.supplies_out.insert((gear, socket), psu);
                }
                ground.plant.add_repair_work(ground.registry, gear, part);
            }
        }
    }

    /// The supplies that dead or failing ones wait for, with how many.
    pub(super) fn supplies_wanted(&self, ground: &Ground<'_>) -> Vec<(Id, usize)> {
        let mut wanted: Vec<(Id, usize)> = Vec::new();
        for gear in servers(ground) {
            let Some(item) = ground.plant.item(gear) else {
                continue;
            };
            for part in item.health.wanting() {
                if ground.plant.has_repair_work(gear, part) {
                    continue;
                }
                let Some(psu) = psu_in(ground, gear, part) else {
                    continue;
                };
                match wanted.iter_mut().find(|(p, _)| *p == psu) {
                    Some((_, count)) => *count += 1,
                    None => wanted.push((psu, 1)),
                }
            }
        }
        wanted
    }

    /// The technician has changed a part.
    pub(crate) fn repair_done(&mut self, ground: &mut Ground<'_>, gear: u32, part: Component) {
        match part {
            // The old one is thrown away.
            Component::Psu(socket) => {
                self.supplies_out.remove(&(gear, socket));
            }
            Component::Fan | Component::Memory | Component::Cpu | Component::Sag => {
                let price = match part {
                    Component::Memory => MEMORY_PRICE,
                    Component::Cpu => CPU_PRICE,
                    Component::Sag => SAG_PRICE,
                    _ => FAN_PRICE,
                };
                let cost = Money::from_cents(price * 100);
                ground.company.cash = ground.company.cash.minus(cost);
                self.record_upkeep(cost);
            }
            // Cleaning out dust costs only the time.
            Component::Dust => {}
        }
        let what = part_name(ground, gear, part);
        if let Some(health) = ground.plant.health_mut(gear) {
            health.mend(part);
        }
        let server = name_of(ground, gear);
        self.tell(ground.date, &server, &what, Event::PartReplaced);
    }
}
