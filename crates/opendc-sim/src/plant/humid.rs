//! The humidity of the air indoors. It moves far more slowly than the
//! temperature, so it is worked out once an hour. See docs/COOLING.md.

use std::collections::BTreeMap;

use opendc_data::Registry;
use opendc_data::defs::{CoolingRole, CoolingUnit};
use opendc_data::geom::Tile;

use super::{GearClimate, Kind, Plant, UnitState, rooms};
use crate::Complexity;
use crate::campus::Campus;

/// The humidity of air nothing has touched yet, in tenths of a percent.
const NEW_DAMP: u16 = 450;
/// Outside this, in tenths of a percent, the air is hard on equipment.
pub const HARMLESS_DAMP: std::ops::RangeInclusive<u16> = 250..=700;
/// So many minutes of it in a day, and things fail more often.
pub const DAMP_MINUTES: u16 = 360;
/// So bad air makes them fail half as often again.
const DAMP_PERCENT: u64 = 150;
/// A room of this many tiles moves as the equipment's figures say.
const ROOM: i64 = 80;
/// How far a room goes towards the weather in an hour by itself, in percent
/// of the gap.
const LEAKS: i64 = 4;
/// And with a full-sized room's worth of wet pads flat out.
const PADS: i64 = 25;
/// What wet pads take the air towards.
const PAD_DAMP: i64 = 900;
/// A cold coil wrings water out of air damper than this.
const COIL_DAMP: i64 = 450;
const COILS: i64 = 20;
/// The most of a gap that closes in an hour, in percent.
const MOST: i64 = 50;
/// What a humidifier or dehumidifier draws with nothing to do, in percent.
const IDLE: u32 = 10;

/// The air of a room going so far towards something, in percent of the gap.
fn towards(from: i64, to: i64, percent: i64) -> i64 {
    from + (to - from) * percent.clamp(0, MOST) / 100
}

/// Whether the air was too dry or too damp this hour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DampNews {
    pub dry: bool,
    pub damp: bool,
}

/// So many days without it, and bad air is news again.
const QUIET_DAYS: u64 = 3;

impl GearClimate {
    /// How often a machine's parts fail after the day it had yesterday, in
    /// percent of the usual.
    pub fn stress_percent(&self) -> u64 {
        let heat = match self.hot_yesterday {
            0..60 => 100,
            60..360 => 200,
            _ => 300,
        };
        if self.damp_yesterday >= DAMP_MINUTES {
            heat.max(DAMP_PERCENT)
        } else {
            heat
        }
    }
}

impl Plant {
    /// The humidity on an indoor tile, in tenths of a percent.
    pub fn damp_at(&self, tile: Tile) -> u16 {
        self.damp.get(&tile).copied().unwrap_or(NEW_DAMP)
    }

    /// For tests: sets the humidity everywhere indoors.
    pub fn set_damp(&mut self, campus: &Campus, tenths: u16) {
        self.damp = campus.floors().map(|(tile, _)| (tile, tenths)).collect();
    }

    /// What of an hour's bad air is news: only what had stayed away a few
    /// days, so that a dry winter is told once.
    pub(crate) fn damp_news(&mut self, found: DampNews, day: u64) -> DampNews {
        let [dry, damp] = &mut self.damp_seen;
        let fresh = |seen: &mut Option<u64>, bad: bool| {
            if !bad {
                return false;
            }
            let new = seen.is_none_or(|last| day >= last + QUIET_DAYS);
            *seen = Some(day);
            new
        };
        DampNews {
            dry: fresh(dry, found.dry),
            damp: fresh(damp, found.damp),
        }
    }

    /// One hour of humidity. `weather` is the humidity outdoors in percent.
    pub(crate) fn step_humidity(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        weather: u8,
        level: Complexity,
    ) -> DampNews {
        let flow = self.power_flow(registry, campus);
        let outdoors = i64::from(weather) * 10;
        let mut found = BTreeMap::new();
        let mut asked: Vec<(u32, u32)> = Vec::new();
        let mut room_of_tile: BTreeMap<Tile, usize> = BTreeMap::new();
        let all = rooms(registry, campus);
        for (i, room) in all.iter().enumerate() {
            room_of_tile.extend(room.iter().map(|&t| (t, i)));
        }
        // The cooling equipment standing or hanging in each room.
        let mut inside: Vec<Vec<(u32, &CoolingUnit)>> = vec![Vec::new(); all.len()];
        for (id, gear) in self.gear().filter(|(_, g)| g.installed) {
            if let Some(unit) = Self::cooler_of(registry, gear)
                && let Some(&room) = self.tile_of(id).and_then(|t| room_of_tile.get(&t))
            {
                inside[room].push((id, unit));
            }
        }
        for (room, units) in all.iter().zip(&inside) {
            let area = room.len().max(1) as i64;
            let sum: i64 = room.iter().map(|&t| i64::from(self.damp_at(t))).sum();
            let set = i64::from(self.setpoint(room, level).humidity) * 10;
            let mut damp = towards(sum / area, outdoors, LEAKS);
            // What the weather and the cooling do comes first, and then
            // what is there to hold the room.
            for &(id, unit) in units {
                let Some(gear) = self.item(id) else {
                    continue;
                };
                let load = i64::from(gear.climate.load);
                let share = |percent: i64| percent * load * ROOM / (100 * area);
                damp = match unit.role {
                    // A wall fan moves heat, and leaves the humidity be.
                    CoolingRole::ExhaustFan => damp,
                    CoolingRole::Evaporative => towards(damp, PAD_DAMP, share(PADS)),
                    role if role.moves_air() && damp > COIL_DAMP => {
                        towards(damp, COIL_DAMP, share(COILS))
                    }
                    _ => damp,
                };
            }
            for &(id, unit) in units {
                let left = self
                    .item(id)
                    .map_or(0, |g| i64::from(Self::output_percent(registry, g)));
                let points = i64::from(unit.humidity_points) * 10 * ROOM * left / (100 * area);
                if points == 0 {
                    continue;
                }
                let Some(gear) = self.item(id) else {
                    continue;
                };
                let gap = set - damp;
                match unit.role {
                    CoolingRole::Humidifier | CoolingRole::Dehumidifier => {
                        let powered = flow.coolers.get(&id).is_some_and(|c| c.live)
                            && !Self::resting(gear)
                            && left > 0;
                        let wanted = if unit.role == CoolingRole::Humidifier {
                            gap.max(0)
                        } else {
                            (-gap).max(0)
                        };
                        let moved = if powered { wanted.min(points) } else { 0 };
                        damp += moved * gap.signum();
                        let busy = (moved * 100 / points.max(1)) as u32;
                        asked.push((id, if powered { busy } else { u32::MAX }));
                    }
                    _ => {
                        let state = gear.climate.state;
                        let works = !matches!(
                            state,
                            UnitState::NoPower
                                | UnitState::NoLines
                                | UnitState::NoFlow
                                | UnitState::Broken
                                | UnitState::Standby
                                | UnitState::Off
                        ) && flow.coolers.get(&id).is_some_and(|c| c.live);
                        if works {
                            damp += gap.clamp(-points, points);
                        }
                    }
                }
            }
            // Where the cooling looks after itself, so does this.
            if level == Complexity::Technician {
                damp = set;
            }
            let damp = damp.clamp(10, 1000) as u16;
            found.extend(room.iter().map(|&t| (t, damp)));
        }
        self.damp = found;
        for (id, busy) in asked {
            let power_w = self
                .item(id)
                .and_then(|g| Self::cooler_of(registry, g))
                .map_or(0, |u| u.power_w);
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let powered = busy != u32::MAX;
            let busy = if powered { busy } else { 0 };
            gear.climate.load = busy as u8;
            gear.climate.wanted = busy as u8;
            gear.climate.draw_w = if powered {
                power_w * busy.max(IDLE) / 100
            } else {
                0
            };
            gear.climate.state = match busy {
                _ if !powered => UnitState::NoPower,
                0 => UnitState::Idle,
                100.. => UnitState::Full,
                _ => UnitState::Working,
            };
        }
        // Each machine that runs counts the hours of bad air it sits in.
        let mut news = DampNews::default();
        let machines: Vec<(u32, u16)> = flow
            .devices
            .keys()
            .filter_map(|&id| {
                let tile = self.tile_of(self.rack_of(id)?)?;
                Some((id, self.damp_at(tile)))
            })
            .collect();
        for (id, damp) in machines {
            if HARMLESS_DAMP.contains(&damp) {
                continue;
            }
            news.dry |= damp < *HARMLESS_DAMP.start();
            news.damp |= damp > *HARMLESS_DAMP.end();
            if let Some(gear) = self.gear.get_mut(&id)
                && matches!(
                    gear.kind,
                    Kind::Server { .. } | Kind::Switch(_) | Kind::Chassis(_)
                )
            {
                gear.climate.damp_today = gear.climate.damp_today.saturating_add(60);
            }
        }
        news
    }
}
