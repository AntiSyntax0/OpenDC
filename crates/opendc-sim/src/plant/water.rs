//! Chilled water and the water it takes. What is joined by pipes, one out and
//! one back, is a loop: chillers, cooling towers and dry coolers make the
//! water cold, pumps drive it round, and CRAH units cool rooms with it.
//! Cooling towers and evaporative coolers use water from the water line, or
//! from the tanks while the line is out. See docs/COOLING.md.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::{CoolingRole, CoolingUnit};
use serde::{Deserialize, Serialize};

use super::{End, Kind, Plant, PowerFlow, UnitState};

/// Dry coolers cool as much as they can at this outdoor temperature and below,
const DRY_FULL: i32 = 8_000;
/// and nothing at this one and above.
const DRY_NONE: i32 = 20_000;
/// The same for cooling towers, going by the wet bulb.
const TOWER_FULL: i32 = 7_000;
const TOWER_NONE: i32 = 15_000;
/// Towers lose ground above this wet bulb, two percent for each degree.
const MUGGY_FROM: i32 = 24_000;
/// The heat a tower gets rid of for each hundred of a water cooled chiller's
/// cooling: the cooling and the chiller's own work.
const CHILLER_HEAT_PERCENT: u64 = 115;
/// A tower that cools without a chiller evaporates this share of its usual
/// water.
const FREE_WATER_PERCENT: u64 = 70;
/// The least a pump draws while its loop is wanted, in percent.
const PUMP_LEAST: u64 = 30;
/// What a unit draws with nothing to do, in percent of its most.
const IDLE: u64 = 5;
/// How much of the way from the air to the wet bulb wet pads get.
const PAD_PERCENT: i32 = 80;

/// The site's water: what the tanks hold and what has been used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Water {
    /// What is in the tanks, in millilitres.
    pub tank_ml: u64,
    /// Drawn from the water line since it was last paid for.
    pub drawn_ml: u64,
    /// How much of what is wanted can be had, in percent.
    pub supply_percent: u8,
    /// What was used in the last minute.
    pub used_ml: u64,
}

/// A chilled water loop and what it can do in the weather there is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loop {
    /// Everything joined together, in order.
    pub members: Vec<u32>,
    /// The heat the working pumps can carry round, in watts.
    pub pump_w: u64,
    /// What air cooled chillers can cool just now,
    pub air_chiller_w: u64,
    /// what water cooled ones can, with their towers,
    pub water_chiller_w: u64,
    /// what dry coolers can without any chiller,
    pub dry_w: u64,
    /// and what towers can.
    pub tower_free_w: u64,
    /// What the CRAH units could take away between them.
    pub crah_w: u64,
    /// What they asked for in the last minute.
    pub asked_w: u64,
}

impl Loop {
    pub fn free_w(&self) -> u64 {
        self.dry_w + self.tower_free_w
    }

    /// What can be made cold.
    pub fn cold_w(&self) -> u64 {
        self.free_w() + self.air_chiller_w + self.water_chiller_w
    }

    /// The most the loop can carry from its CRAH units.
    pub fn capacity_w(&self) -> u64 {
        self.cold_w().min(self.pump_w)
    }
}

/// From all at `full` and below to nothing at `none` and above.
fn share_below(temperature: i32, full: i32, none: i32) -> u64 {
    (i64::from(none - temperature) * 100 / i64::from(none - full)).clamp(0, 100) as u64
}

/// The wet bulb temperature that goes with the air's.
pub fn wet_bulb(registry: &Registry, region: &opendc_data::Id, dry: i32) -> i32 {
    let below = registry
        .region
        .get(region)
        .map_or(55, |r| i32::from(r.spec.climate.wet_bulb_below_tenths))
        * 100;
    // Cold air holds little water, so evaporation gains little.
    dry - (i64::from(below) * i64::from(dry.clamp(5_000, 35_000)) / 25_000) as i32
}

/// The temperature of air that has been through an evaporative cooler.
pub(super) fn through_wet_pads(outside: i32, wet: i32, water_percent: u8) -> i32 {
    outside - (outside - wet).max(0) * PAD_PERCENT / 100 * i32::from(water_percent) / 100
}

impl Plant {
    pub fn water(&self) -> &Water {
        &self.water
    }

    /// For tests: fills the water tanks.
    #[doc(hidden)]
    pub fn fill_water(&mut self, registry: &Registry) {
        self.water.tank_ml = u64::from(self.water_capacity(registry)) * 1000;
    }

    /// What the installed water tanks hold between them, in litres.
    pub fn water_capacity(&self, registry: &Registry) -> u32 {
        self.gear()
            .filter(|(_, g)| g.installed)
            .filter_map(|(_, g)| Self::cooler_of(registry, g))
            .fold(0, |sum, u| sum.saturating_add(u.tank_litres))
    }

    /// How many pairs of pipes are joined to a unit, or being.
    pub fn pipe_ports_used(&self, gear: u32) -> (u8, u8) {
        let mut used = (0, 0);
        for link in self.links.values() {
            for end in [link.a, link.b] {
                if let End::Pipe { gear: g, back, .. } = end
                    && g == gear
                {
                    if back {
                        used.1 += 1;
                    } else {
                        used.0 += 1;
                    }
                }
            }
        }
        used
    }

    /// What each unit is piped to, with whether the pipe out and the pipe back
    /// are there: planned at least, or with `working`, in and sound.
    pub fn pipe_joints(&self, working: bool) -> BTreeMap<(u32, u32), (bool, bool)> {
        let mut joints: BTreeMap<(u32, u32), (bool, bool)> = BTreeMap::new();
        for link in self.links.values().filter(|l| !working || l.works()) {
            let (End::Pipe { gear: a, back, .. }, End::Pipe { gear: b, .. }) = (link.a, link.b)
            else {
                continue;
            };
            let entry = joints.entry((a.min(b), a.max(b))).or_default();
            if back {
                entry.1 = true;
            } else {
                entry.0 = true;
            }
        }
        joints
    }

    /// Groups of units that are joined, by joints that have both pipes.
    pub(super) fn pipe_groups(&self, working: bool) -> Vec<Vec<u32>> {
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for ((a, b), pipes) in self.pipe_joints(working) {
            if pipes == (true, true)
                && [a, b]
                    .iter()
                    .all(|&g| self.item(g).is_some_and(|g| !working || g.installed))
            {
                next.entry(a).or_default().push(b);
                next.entry(b).or_default().push(a);
            }
        }
        let mut seen = BTreeSet::new();
        let mut groups = Vec::new();
        for &start in next.keys() {
            if !seen.insert(start) {
                continue;
            }
            let mut group = vec![start];
            let mut at = 0;
            while at < group.len() {
                for &to in &next[&group[at]] {
                    if seen.insert(to) {
                        group.push(to);
                    }
                }
                at += 1;
            }
            group.sort_unstable();
            groups.push(group);
        }
        groups
    }

    /// The chilled water loops, with what each can do. `derate` is what is
    /// left, in percent, of what gives heat to the air outside.
    pub fn water_loops(
        &self,
        registry: &Registry,
        flow: &PowerFlow,
        (outside, wet, derate): (i32, i32, u64),
    ) -> Vec<Loop> {
        let dry = share_below(outside, DRY_FULL, DRY_NONE);
        let tower = share_below(wet, TOWER_FULL, TOWER_NONE);
        let muggy = 100 - (((wet - MUGGY_FROM).max(0) / 1000) as u64 * 2).min(40);
        let supply = u64::from(self.water.supply_percent);
        self.pipe_groups(true)
            .into_iter()
            .map(|members| {
                let mut found = Loop::default();
                let (mut towers, mut water_chillers) = (0, 0);
                for &id in &members {
                    let Some(gear) = self.item(id) else {
                        continue;
                    };
                    let Some(unit) = Self::water_unit(registry, gear) else {
                        continue;
                    };
                    if !self.water_live(flow, id, unit) {
                        continue;
                    }
                    // Wear takes from what each can do.
                    let left = u64::from(Self::output_percent(registry, gear));
                    let rated = u64::from(unit.cooling_w) * left / 100;
                    let pumps = u64::from(unit.pump_w) * left / 100;
                    match unit.role {
                        CoolingRole::Pump => found.pump_w += pumps,
                        CoolingRole::Chiller => {
                            found.pump_w += pumps;
                            found.air_chiller_w += rated * derate / 100;
                        }
                        CoolingRole::WaterChiller => water_chillers += rated,
                        CoolingRole::Tower => towers += rated * supply / 100,
                        CoolingRole::DryCooler => found.dry_w += rated * dry / 100,
                        role if role.uses_chilled_water() => {
                            found.crah_w += rated;
                            found.asked_w += rated * u64::from(gear.climate.wanted) / 100;
                        }
                        _ => {}
                    }
                }
                // A tower does without a chiller as far as the weather lets
                // it, and carries a chiller's heat with the rest.
                found.tower_free_w = towers * tower / 100;
                let left = (towers - found.tower_free_w) * muggy / 100;
                found.water_chiller_w = water_chillers.min(left * 100 / CHILLER_HEAT_PERCENT);
                found.members = members;
                found
            })
            .collect()
    }

    /// The most each CRAH unit can take away just now, in watts: its rating,
    /// or its share of what its loop can carry. One that is on no loop with
    /// pumps and cold water is not here.
    pub(super) fn crah_limits(&self, registry: &Registry, loops: &[Loop]) -> BTreeMap<u32, u64> {
        let mut limits = BTreeMap::new();
        for found in loops {
            let capacity = found.capacity_w();
            for &id in &found.members {
                let Some(unit) = self.item(id).and_then(|g| Self::water_unit(registry, g)) else {
                    continue;
                };
                if !unit.role.uses_chilled_water() || capacity == 0 {
                    continue;
                }
                let left = self
                    .item(id)
                    .map_or(0, |g| u64::from(Self::output_percent(registry, g)));
                let rated = u64::from(unit.cooling_w) * left / 100;
                let share = if found.asked_w > capacity {
                    rated * capacity / found.asked_w
                } else {
                    rated.min(capacity)
                };
                limits.insert(id, share);
            }
        }
        limits
    }

    /// Settles what everything on the loops did in a minute in which the CRAH
    /// units took away what their figures now say. Returns the water the
    /// towers evaporated, in millilitres.
    pub(super) fn work_loops(
        &mut self,
        registry: &Registry,
        flow: &PowerFlow,
        loops: &[Loop],
        (outside, wet): (i32, i32),
    ) -> u64 {
        // A compressor works harder to give its heat to something warmer.
        let air_effort = (100 + i64::from(outside - 20_000) * 2 / 1000).clamp(65, 125) as u64;
        let water_effort = (100 + i64::from(wet - 18_000) * 2 / 1000).clamp(70, 120) as u64;
        // What each unit carried, how hard it worked in percent, and how hard
        // that was for its motor.
        let mut done: BTreeMap<u32, (u64, u64, u64)> = BTreeMap::new();
        let mut water = 0;
        for found in loops {
            let units: Vec<(u32, CoolingUnit, bool)> = found
                .members
                .iter()
                .filter_map(|&id| {
                    let gear = self.item(id)?;
                    let unit = Self::water_unit(registry, gear)?.clone();
                    let works = self.water_live(flow, id, &unit);
                    Some((id, unit, works))
                })
                .collect();
            let load: u64 = units
                .iter()
                .filter(|u| u.1.role.uses_chilled_water())
                .map(|u| self.item(u.0).map_or(0, |g| u64::from(g.climate.cooling_w)))
                .sum();
            // The free coolers go first, and the chillers share the rest.
            let by_dry = load.min(found.dry_w);
            let by_tower = (load - by_dry).min(found.tower_free_w);
            let rest = load - by_dry - by_tower;
            let mechanical = (found.air_chiller_w + found.water_chiller_w).max(1);
            let by_air = rest * found.air_chiller_w / mechanical;
            let by_water = rest - by_air;
            let part = |of: u64, total: u64| of * 100 / total.max(1);
            let rated = |role: CoolingRole| -> u64 {
                units
                    .iter()
                    .filter(|u| u.2 && u.1.role == role)
                    .map(|u| u64::from(u.1.cooling_w))
                    .sum()
            };
            let air_busy = part(by_air, found.air_chiller_w);
            let water_busy = part(by_water, rated(CoolingRole::WaterChiller));
            let rejected_free = by_tower;
            let rejected_heat = by_water * CHILLER_HEAT_PERCENT / 100;
            let towers = rated(CoolingRole::Tower);
            let tower_busy = part(rejected_free + rejected_heat, towers);
            let dry_busy = part(by_dry, rated(CoolingRole::DryCooler));
            let pumping = part(load, found.pump_w);
            for (id, unit, works) in &units {
                if !works || unit.role.uses_chilled_water() {
                    continue;
                }
                let its = |busy: u64| u64::from(unit.cooling_w) * busy.min(100) / 100;
                let entry = match unit.role {
                    CoolingRole::Chiller => {
                        let busy = air_busy.min(100);
                        (its(busy), busy, busy.max(IDLE) * air_effort / 100)
                    }
                    CoolingRole::WaterChiller => {
                        let busy = water_busy.min(100);
                        (its(busy), busy, busy.max(IDLE) * water_effort / 100)
                    }
                    CoolingRole::Tower => {
                        let busy = tower_busy.min(100);
                        (its(busy), busy, busy.max(IDLE))
                    }
                    CoolingRole::DryCooler => {
                        let busy = dry_busy.min(100);
                        (its(busy), busy, busy.max(IDLE))
                    }
                    CoolingRole::Pump => {
                        let busy = pumping.min(100);
                        let motor = if found.asked_w == 0 {
                            IDLE
                        } else {
                            busy.max(PUMP_LEAST)
                        };
                        (u64::from(unit.pump_w) * busy / 100, busy, motor)
                    }
                    _ => continue,
                };
                done.insert(*id, entry);
                if unit.role == CoolingRole::Tower {
                    // Watts and millilitres a kilowatt hour make millilitres a
                    // minute when divided by sixty thousand.
                    let share = u64::from(unit.cooling_w);
                    let heat = (rejected_free * FREE_WATER_PERCENT / 100 + rejected_heat) * share
                        / towers.max(1);
                    water += heat * u64::from(unit.water_ml_per_kwh) / 60_000;
                }
            }
        }
        let piped: BTreeSet<u32> = self.pipe_groups(true).into_iter().flatten().collect();
        let flowing: BTreeSet<u32> = loops
            .iter()
            .filter(|l| l.pump_w > 0)
            .flat_map(|l| l.members.iter().copied())
            .collect();
        let no_water = self.water.supply_percent == 0;
        let ids: Vec<u32> = self.gear.keys().copied().collect();
        for id in ids {
            let Some(gear) = self.gear.get(&id).filter(|g| g.installed) else {
                continue;
            };
            let Some(unit) = Self::cooler_of(registry, gear).filter(|u| {
                u.role.on_water_loop() && !u.role.uses_chilled_water() && !u.role.fits_a_rack()
            }) else {
                continue;
            };
            let (role, power_w) = (unit.role, u64::from(unit.power_w));
            let powered = flow.coolers.get(&id).is_some_and(|c| c.live);
            let (carried, busy, motor) = done.get(&id).copied().unwrap_or((0, 0, IDLE));
            let state = if !powered {
                UnitState::NoPower
            } else if !piped.contains(&id) {
                UnitState::NoLines
            } else if !flowing.contains(&id) {
                UnitState::NoFlow
            } else if role == CoolingRole::Tower && no_water {
                UnitState::NoWater
            } else if busy >= 100 {
                UnitState::Full
            } else if carried > 0 {
                UnitState::Working
            } else {
                UnitState::Idle
            };
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            gear.climate.cooling_w = u32::try_from(carried).unwrap_or(u32::MAX);
            gear.climate.load = busy.min(100) as u8;
            gear.climate.draw_w = (power_w * motor / 100).min(power_w) as u32;
            gear.climate.state = state;
        }
        water
    }

    /// One minute of the site's water: `wanted` is what the towers and wet
    /// coolers used, and `line` what the water line can bring in a minute,
    /// both in millilitres.
    pub(super) fn draw_water(&mut self, registry: &Registry, wanted: u64, line: u64) {
        let capacity = u64::from(self.water_capacity(registry)) * 1000;
        let from_line = wanted.min(line);
        let from_tank = (wanted - from_line).min(self.water.tank_ml);
        let refill =
            (line - from_line).min(capacity.saturating_sub(self.water.tank_ml - from_tank));
        let held = (self.water.tank_ml - from_tank + refill).min(capacity);
        // How much could be had of what would be used with no shortage.
        let before = u64::from(self.water.supply_percent);
        self.water.supply_percent = if held > 0 {
            100
        } else if line == 0 {
            0
        } else {
            // What the units would use if they had all they could.
            let full = wanted * 100 / before.max(1);
            if full <= line {
                100
            } else {
                (line * 100 / full).max(1) as u8
            }
        };
        self.water.tank_ml = held;
        self.water.used_ml = from_line + from_tank;
        self.water.drawn_ml += from_line + refill;
    }

    /// Takes the count of water drawn, to be paid for.
    pub(crate) fn take_water_drawn(&mut self) -> u64 {
        std::mem::take(&mut self.water.drawn_ml)
    }

    /// Whether anything here is a unit of a chilled water loop.
    pub fn has_water_plant(&self, registry: &Registry) -> bool {
        self.gear().any(|(_, g)| {
            matches!(g.kind, Kind::Cooler(_))
                && Self::cooler_of(registry, g).is_some_and(|u| u.role.on_water_loop())
        })
    }
}
