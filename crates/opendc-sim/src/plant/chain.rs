//! The power chain between the utility lines and the panels: transformers,
//! transfer switches, UPS units with their batteries, generators and the fuel
//! they burn. See docs/ELECTRICAL.md for what is simplified.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::{PowerUnit, UnitRole};
use serde::{Deserialize, Serialize};

use super::{CareNews, End, Gear, Kind, Link, Plant, PowerFlow, WEAK_BATTERY_PERCENT};
use crate::campus::Campus;

/// Minutes from calling for a generator to it carrying the load.
pub const GENERATOR_START_MINUTES: u8 = 1;
/// Minutes the first input must have been good before a transfer switch goes
/// back to it,
pub const RETRANSFER_MINUTES: u8 = 5;
/// and that a generator runs on, unused, to cool.
pub const COOLDOWN_MINUTES: u8 = 5;
/// Minutes to fill an empty battery.
pub const RECHARGE_MINUTES: u64 = 4 * 60;
/// How long a server or switch takes to come back after losing power.
pub const BOOT_MINUTES: u8 = 5;
/// No chain is longer than this.
const MAX_DEPTH: u8 = 8;

/// What a generator's engine is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Engine {
    #[default]
    Off,
    /// With the minutes left until it can take the load.
    Starting(u8),
    /// With the minutes it has run without being wanted.
    Running(u8),
}

/// What changes in a piece of gear as the power comes and goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Energy {
    /// A UPS: the watt minutes taken out of its batteries and not yet put
    /// back.
    pub drained: u64,
    /// A transfer switch: whether it is on its second input,
    pub standby: bool,
    /// and for how many minutes the first has been good again.
    pub calm: u8,
    pub engine: Engine,
    /// Minutes a test or a failing part still cuts what it puts out.
    #[serde(default)]
    pub dropped: u8,
    /// A server or switch: whether it was running a minute ago,
    pub up: bool,
    /// and the minutes it still needs to come back.
    pub boot: u8,
}

/// Where the power at some point of the chain comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Supply {
    pub live: bool,
    /// The most that can be drawn, in watts.
    pub limit_w: u64,
    /// The units it passes through, the nearest first.
    pub through: Vec<u32>,
    /// The utility lines it comes from. Empty on battery or generator.
    pub lines: Vec<u32>,
    /// The floor UPS whose battery carries it, if one does.
    pub battery: Option<u32>,
}

/// A transformer, transfer switch, UPS, battery cabinet, generator or tank as
/// things stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitLoad {
    /// Whether power comes out of it.
    pub live: bool,
    pub watts: u32,
    /// The most it carries, in watts.
    pub rating_w: u32,
    /// A UPS: whether the battery is carrying the load,
    pub on_battery: bool,
    /// what is in its batteries and what they hold, in watt minutes.
    pub charge: u64,
    pub capacity: u64,
}

impl Plant {
    /// What a piece of gear is, if it belongs to the power chain.
    pub fn unit_of<'a>(registry: &'a Registry, gear: &Gear) -> Option<&'a PowerUnit> {
        match &gear.kind {
            Kind::Unit(part) => registry.power_unit.get(part).map(|e| &e.spec.item),
            _ => None,
        }
    }

    /// The installed units of one role, in the order they were delivered.
    pub(super) fn units_of(&self, registry: &Registry, role: UnitRole) -> Vec<u32> {
        self.gear()
            .filter(|(_, g)| g.installed)
            .filter(|(_, g)| Self::unit_of(registry, g).is_some_and(|u| u.role == role))
            .map(|(id, _)| id)
            .collect()
    }

    /// The feeder into an input, once it has been run.
    fn fed_from(&self, gear: u32, input: u8) -> Option<End> {
        self.feeder_into(gear, input).map(|l| l.a)
    }

    fn feeder_into(&self, gear: u32, input: u8) -> Option<&Link> {
        let end = End::PowerIn { gear, input };
        self.links.values().find(|l| l.installed && l.b == end)
    }

    /// The floor UPS a battery cabinet stands behind.
    pub(super) fn ups_backed_by(&self, cabinet: u32) -> Option<u32> {
        let from = End::PowerOut { gear: cabinet };
        self.links.values().find_map(|l| match l.b {
            End::PowerIn { gear, input: 1 } if l.installed && l.a == from => Some(gear),
            _ => None,
        })
    }

    /// The batteries behind a floor UPS, its own and its cabinets', in watt
    /// minutes.
    fn battery_capacity(&self, registry: &Registry, ups: u32) -> u64 {
        let wh = |id: u32| {
            let Some(gear) = self.item(id).filter(|g| g.installed) else {
                return 0;
            };
            let full = Self::unit_of(registry, gear).map_or(0, |u| u64::from(u.battery_wh));
            // Worn batteries hold little, which shows once it is known.
            if gear.care.faulty && gear.care.known {
                full * WEAK_BATTERY_PERCENT / 100
            } else {
                full
            }
        };
        let cabinet = match self.feeder_into(ups, 1) {
            Some(l) if l.works() => match l.a {
                End::PowerOut { gear } => wh(gear),
                _ => 0,
            },
            _ => 0,
        };
        (wh(ups) + cabinet) * 60
    }

    /// What is left in a floor UPS's batteries, in watt minutes.
    fn charge_of(&self, registry: &Registry, ups: u32) -> u64 {
        let drained = self.item(ups).map_or(0, |g| g.energy.drained);
        self.battery_capacity(registry, ups).saturating_sub(drained)
    }

    /// What the live utility lines bring, of the kind that can be taken
    /// without a transformer, or of any kind.
    fn from_lines(
        registry: &Registry,
        campus: &Campus,
        only: Option<u32>,
        transformer: bool,
    ) -> Supply {
        let mut supply = Supply::default();
        for (number, kilowatts, medium_voltage) in campus.live_power_lines(registry) {
            if only.is_some_and(|o| o != number) || (medium_voltage && !transformer) {
                continue;
            }
            supply.live = true;
            supply.limit_w += kilowatts * 1000;
            supply.lines.push(number);
        }
        supply
    }

    /// What arrives at an input of a piece of gear. The first input of
    /// anything with no feeder takes whatever the utility lines bring.
    pub fn supply_in(&self, registry: &Registry, campus: &Campus, gear: u32, input: u8) -> Supply {
        self.supply_in_at(registry, campus, gear, input, 0)
    }

    fn supply_in_at(
        &self,
        registry: &Registry,
        campus: &Campus,
        gear: u32,
        input: u8,
        depth: u8,
    ) -> Supply {
        let transformer = self
            .item(gear)
            .and_then(|g| Self::unit_of(registry, g))
            .is_some_and(|u| u.role == UnitRole::Transformer);
        // A feeder that has failed leaves its input dead, not free to take
        // the lines directly.
        if self.feeder_into(gear, input).is_some_and(|l| !l.works()) {
            return Supply::default();
        }
        match self.fed_from(gear, input) {
            Some(End::Utility { hookup }) => {
                Self::from_lines(registry, campus, Some(hookup), transformer)
            }
            Some(End::PowerOut { gear }) if depth < MAX_DEPTH => {
                self.supply_out(registry, campus, gear, depth + 1)
            }
            Some(_) => Supply::default(),
            None if input == 0 => Self::from_lines(registry, campus, None, transformer),
            None => Supply::default(),
        }
    }

    /// What a unit puts out.
    fn supply_out(&self, registry: &Registry, campus: &Campus, id: u32, depth: u8) -> Supply {
        let dead = Supply::default();
        let Some(gear) = self
            .item(id)
            .filter(|g| g.installed && !g.main.tripped && g.energy.dropped == 0)
        else {
            return dead;
        };
        let Some(unit) = Self::unit_of(registry, gear) else {
            return dead;
        };
        let rating = u64::from(unit.kw) * 1000;
        let passed = |mut supply: Supply| {
            supply.limit_w = supply.limit_w.min(rating);
            supply.through.insert(0, id);
            supply
        };
        let own = |battery| Supply {
            live: true,
            limit_w: rating,
            through: vec![id],
            lines: Vec::new(),
            battery,
        };
        match unit.role {
            // A transformer that has failed passes nothing.
            UnitRole::Transformer if gear.care.faulty => dead,
            UnitRole::Transformer => passed(self.supply_in_at(registry, campus, id, 0, depth)),
            UnitRole::TransferSwitch => {
                let input = u8::from(gear.energy.standby);
                passed(self.supply_in_at(registry, campus, id, input, depth))
            }
            UnitRole::Ups => {
                let behind = self.supply_in_at(registry, campus, id, 0, depth);
                if behind.live {
                    passed(behind)
                } else if self.charge_of(registry, id) > 0 {
                    own(Some(id))
                } else {
                    dead
                }
            }
            UnitRole::Generator => {
                let running = matches!(gear.energy.engine, Engine::Running(_));
                if running && self.fuel.level_ml > 0 {
                    own(None)
                } else {
                    dead
                }
            }
            UnitRole::BatteryCabinet | UnitRole::FuelTank => dead,
        }
    }

    /// Fills in what each unit carries, given what is drawn through each and
    /// which batteries are doing the carrying.
    pub(super) fn unit_loads(
        &self,
        registry: &Registry,
        campus: &Campus,
        watts: &BTreeMap<u32, u64>,
        on_battery: &BTreeSet<u32>,
    ) -> BTreeMap<u32, UnitLoad> {
        let mut loads = BTreeMap::new();
        for (id, gear) in self.gear() {
            let Some(unit) = Self::unit_of(registry, gear).filter(|_| gear.installed) else {
                continue;
            };
            let mut load = UnitLoad {
                live: self.supply_out(registry, campus, id, 0).live,
                watts: u32::try_from(watts.get(&id).copied().unwrap_or(0)).unwrap_or(u32::MAX),
                rating_w: unit.kw.saturating_mul(1000),
                ..UnitLoad::default()
            };
            if unit.role == UnitRole::Ups {
                // A UPS with nothing drawn from it still runs on its battery.
                load.on_battery = on_battery.contains(&id)
                    || (load.live && !self.supply_in(registry, campus, id, 0).live);
                load.capacity = self.battery_capacity(registry, id);
                load.charge = self.charge_of(registry, id);
            }
            loads.insert(id, load);
        }
        loads
    }

    /// One minute of the engines and transfer switches. Returns the faults
    /// that showed because the gear was wanted.
    pub(crate) fn step_switches(&mut self, registry: &Registry, campus: &Campus) -> Vec<CareNews> {
        let mut failed = Vec::new();
        let switches = self.units_of(registry, UnitRole::TransferSwitch);
        // A generator is wanted while a switch it can feed has lost its first
        // input.
        let wanted: BTreeSet<u32> = switches
            .iter()
            .filter(|&&id| !self.supply_in(registry, campus, id, 0).live)
            .filter_map(|&id| match self.fed_from(id, 1) {
                Some(End::PowerOut { gear }) => Some(gear),
                _ => None,
            })
            .collect();
        let fuelled = self.fuel.level_ml > 0;
        for id in self.units_of(registry, UnitRole::Generator) {
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let wanted = wanted.contains(&id) && !gear.main.tripped;
            let care = gear.care;
            // One that would not start waits to be put right.
            let dud = care.faulty && care.known;
            if care.faulty && wanted && matches!(gear.energy.engine, Engine::Starting(0 | 1)) {
                gear.energy.engine = Engine::Off;
                if !care.known {
                    failed.push(id);
                }
                continue;
            }
            gear.energy.engine = match gear.energy.engine {
                _ if !fuelled => Engine::Off,
                Engine::Off if wanted && !dud => Engine::Starting(GENERATOR_START_MINUTES),
                Engine::Off => Engine::Off,
                Engine::Starting(_) if !wanted => Engine::Off,
                Engine::Starting(0 | 1) => Engine::Running(0),
                Engine::Starting(left) => Engine::Starting(left - 1),
                Engine::Running(_) if wanted => Engine::Running(0),
                Engine::Running(idle) if idle + 1 >= COOLDOWN_MINUTES => Engine::Off,
                Engine::Running(idle) => Engine::Running(idle + 1),
            };
        }
        for id in switches {
            let first = self.supply_in(registry, campus, id, 0).live;
            let second = self.supply_in(registry, campus, id, 1).live;
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let care = gear.care;
            let energy = &mut gear.energy;
            if !energy.standby {
                if !first && second && !care.faulty {
                    (energy.standby, energy.calm) = (true, 0);
                } else if !first && second && !care.known {
                    failed.push(id);
                }
            } else if first {
                energy.calm = energy.calm.saturating_add(1);
                if energy.calm >= RETRANSFER_MINUTES || !second {
                    (energy.standby, energy.calm) = (false, 0);
                }
            } else {
                energy.calm = 0;
            }
        }
        self.reveal_all(failed)
    }

    /// Shows the faults of some gear, and returns the news of them.
    fn reveal_all(&mut self, ids: Vec<u32>) -> Vec<CareNews> {
        ids.into_iter()
            .filter_map(|id| {
                self.reveal(id);
                self.item(id)?.kind.part().cloned().map(CareNews::Found)
            })
            .collect()
    }

    /// One minute of what flows: batteries empty and fill, and engines burn
    /// fuel. Returns the worn batteries that showed in carrying a load.
    pub(crate) fn step_stores(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        flow: &PowerFlow,
    ) -> Vec<CareNews> {
        let mut worn = Vec::new();
        let hidden = |plant: &Self, id: u32| {
            plant
                .item(id)
                .is_some_and(|g| g.care.faulty && !g.care.known)
        };
        let mut burnt = 0;
        for (&id, load) in &flow.units {
            let Some(gear) = self.gear.get(&id) else {
                continue;
            };
            let Some(unit) = Self::unit_of(registry, gear) else {
                continue;
            };
            match unit.role {
                UnitRole::Ups => {
                    if load.on_battery {
                        let cabinet = match self.fed_from(id, 1) {
                            Some(End::PowerOut { gear }) => Some(gear),
                            _ => None,
                        };
                        worn.extend(
                            [Some(id), cabinet]
                                .into_iter()
                                .flatten()
                                .filter(|&b| hidden(self, b)),
                        );
                    }
                    let charging = self.supply_in(registry, campus, id, 0).live;
                    let Some(gear) = self.gear.get_mut(&id) else {
                        continue;
                    };
                    let drained = &mut gear.energy.drained;
                    if load.on_battery {
                        *drained = (*drained + u64::from(load.watts)).min(load.capacity);
                    } else if charging {
                        let back = load.capacity.div_ceil(RECHARGE_MINUTES);
                        *drained = drained.saturating_sub(back);
                    }
                }
                UnitRole::Generator if matches!(gear.energy.engine, Engine::Running(_)) => {
                    let spare = u64::from(unit.full_ml_per_hour - unit.idle_ml_per_hour);
                    let rating = u64::from(load.rating_w.max(1));
                    let by_load = spare * u64::from(load.watts).min(rating) / rating;
                    burnt += (u64::from(unit.idle_ml_per_hour) + by_load).div_ceil(60);
                }
                _ => {}
            }
        }
        self.fuel.level_ml = self.fuel.level_ml.saturating_sub(burnt);
        // Rack UPS units carry their own battery.
        for (&id, circuit) in &flow.circuits {
            if circuit.on_battery && hidden(self, id) {
                worn.push(id);
            }
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            if circuit.battery_capacity == 0 {
                continue;
            }
            let drained = &mut gear.energy.drained;
            if circuit.on_battery {
                *drained = (*drained + u64::from(circuit.watts)).min(circuit.battery_capacity);
            } else if circuit.live {
                let back = circuit.battery_capacity.div_ceil(RECHARGE_MINUTES);
                *drained = drained.saturating_sub(back);
            }
        }
        self.reveal_all(worn)
    }
}
