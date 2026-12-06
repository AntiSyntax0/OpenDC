//! Where the electricity goes, and the breakers that stop it. The values are
//! simplified: see docs/ELECTRICAL.md.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::SlotKind;

use super::cooling::FAN_EXTRA_PERCENT;
use super::{
    BOOT_MINUTES, CareNews, End, HeatStage, Kind, Plant, Supply, Trip, UnitLoad,
    WEAK_BATTERY_PERCENT, device_inlets, device_outlets, spec_of, supply_watts,
};
use crate::campus::Campus;
use crate::server::from_the_wall;
use crate::{Complexity, Levels};

/// A breaker trips when this much heat has built up.
pub const TRIP_HEAT: u32 = 1200;
/// A load of this many percent of the rating trips at once.
const INSTANT_PERCENT: u64 = 500;
/// Heat lost each minute that a breaker is not overloaded.
const COOLING: u32 = 30;
/// At the expert level, a load above this percentage of the rating wears a
/// breaker out in the end,
pub const LONG_PERCENT: u64 = 80;
/// after this many minutes of it.
pub const STRAIN_MINUTES: u16 = 6 * 60;
/// A panel is badly unbalanced when its busiest phase is this many percent
/// above the average,
pub const UNBALANCED_PERCENT: u32 = 25;
/// and carries more than this percentage of what it may.
pub const UNBALANCED_FROM: u64 = 40;
/// Its main breaker then holds this percentage of its rating, at the expert
/// level.
const UNBALANCED_HOLDS: u32 = 90;
/// At the technician level, how long a tripped breaker takes to recover.
pub const RESET_MINUTES: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Running,
    /// It has power again and is starting up.
    Booting,
    /// No cord to a live outlet.
    NoPower,
    /// The supplies that have power cannot deliver what it needs.
    SupplyOverload,
    /// Switched off to keep a circuit within its rating.
    Shed,
    /// Switched off because the air it takes in is too hot.
    Overheated,
    /// Switched off because its owner's colocation service is suspended.
    SwitchedOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceLoad {
    pub state: DeviceState,
    /// Drawn from the outlets.
    pub watts: u32,
    /// Power sockets with a cord to a live outlet.
    pub live_inlets: u8,
}

/// A PDU and the circuit that feeds it. Currents are in milliamps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CircuitLoad {
    /// The cable from the panel.
    pub feed: Option<u32>,
    pub live: bool,
    pub watts: u32,
    /// The current in each phase. A one or two pole circuit has only the
    /// first.
    pub phase_ma: [u32; 3],
    /// What the breaker is rated for.
    pub rating_ma: u32,
    /// What the strip itself is rated for.
    pub strip_ma: u32,
    /// A rack UPS: whether its battery is carrying the load,
    pub on_battery: bool,
    /// what is left in it and what it holds, in watt minutes.
    pub battery_charge: u64,
    pub battery_capacity: u64,
}

impl CircuitLoad {
    /// The current of the busiest phase.
    pub fn peak_ma(&self) -> u32 {
        self.phase_ma.into_iter().max().unwrap_or(0)
    }
}

/// A fan or air conditioner and the circuit that feeds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoolerLoad {
    /// The cable from the panel.
    pub feed: Option<u32>,
    pub live: bool,
    pub watts: u32,
    pub current_ma: u32,
    /// What the breaker is rated for.
    pub rating_ma: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelLoad {
    pub panel: u32,
    pub live: bool,
    pub watts: u32,
    pub phase_ma: [u32; 3],
    /// What each phase may carry: the main breaker's rating, or less if the
    /// utility supply is smaller.
    pub rating_ma: u32,
}

impl PanelLoad {
    /// How far the busiest phase is above the average of the three, in
    /// percent of the average.
    pub fn imbalance_percent(&self) -> u32 {
        let total: u64 = self.phase_ma.iter().map(|&p| u64::from(p)).sum();
        let busiest = self.phase_ma.into_iter().max().unwrap_or(0);
        if total == 0 {
            return 0;
        }
        (u64::from(busiest) * 300 / total).saturating_sub(100) as u32
    }

    /// Whether the phases are badly out of balance on a panel that carries
    /// enough for it to matter.
    pub fn unbalanced(&self) -> bool {
        let busiest = self.phase_ma.into_iter().max().unwrap_or(0);
        self.imbalance_percent() > UNBALANCED_PERCENT
            && u64::from(busiest) * 100 > u64::from(self.rating_ma) * UNBALANCED_FROM
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerFlow {
    /// Installed servers and switches.
    pub devices: BTreeMap<u32, DeviceLoad>,
    /// Installed PDUs.
    pub circuits: BTreeMap<u32, CircuitLoad>,
    /// Installed fans and units that take power.
    pub coolers: BTreeMap<u32, CoolerLoad>,
    /// Installed panels, in the order they were delivered.
    pub panels: Vec<PanelLoad>,
    /// Installed transformers, transfer switches, UPS units, generators and
    /// the rest of the chain.
    pub units: BTreeMap<u32, UnitLoad>,
    /// What is being drawn from the utility lines, which is what the meter
    /// counts.
    pub utility_watts: u32,
}

impl PowerFlow {
    pub fn running(&self, gear: u32) -> bool {
        self.devices
            .get(&gear)
            .is_some_and(|d| d.state == DeviceState::Running)
    }

    pub fn panel(&self, gear: u32) -> Option<&PanelLoad> {
        self.panels.iter().find(|p| p.panel == gear)
    }

    /// What servers, switches and clients' equipment draw.
    pub fn it_watts(&self) -> u32 {
        self.devices
            .values()
            .fold(0, |sum, d| sum.saturating_add(d.watts))
    }

    /// Power from the utility for each watt that the equipment draws, in
    /// hundredths. None while nothing is being drawn.
    pub fn pue_hundredths(&self) -> Option<u32> {
        let (all, it) = (u64::from(self.panel_watts()), u64::from(self.it_watts()));
        (it > 0).then(|| u32::try_from(all * 100 / it).unwrap_or(u32::MAX))
    }

    /// What all the panels draw between them.
    pub fn panel_watts(&self) -> u32 {
        self.panels
            .iter()
            .fold(0, |sum, p| sum.saturating_add(p.watts))
    }

    /// The busiest phase of any panel, as a percentage of what it may carry.
    pub fn panel_percent(&self) -> u32 {
        self.panels
            .iter()
            .map(|p| {
                let busiest = p.phase_ma.into_iter().max().unwrap_or(0);
                let percent = u64::from(busiest) * 100 / u64::from(p.rating_ma.max(1));
                u32::try_from(percent).unwrap_or(u32::MAX)
            })
            .max()
            .unwrap_or(0)
    }
}

/// The heat a breaker gains in a minute under `percent` of its rating, if that
/// is more than it holds for ever.
pub fn heat_per_minute(percent: u64, hold_percent: u64) -> Option<u32> {
    if percent >= INSTANT_PERCENT {
        Some(TRIP_HEAT)
    } else if percent > hold_percent {
        let excess = (percent * percent - hold_percent * hold_percent) / 100;
        Some(excess.max(1) as u32)
    } else {
        None
    }
}

fn warm(trip: &mut Trip, current_ma: u32, rating_ma: u32, hold_percent: u64) {
    if trip.tripped {
        return;
    }
    let percent = u64::from(current_ma) * 100 / u64::from(rating_ma.max(1));
    match heat_per_minute(percent, hold_percent) {
        Some(heat) => {
            trip.heat = trip.heat.saturating_add(heat);
            trip.tripped = trip.heat >= TRIP_HEAT;
        }
        None => trip.heat = trip.heat.saturating_sub(COOLING),
    }
}

fn strain(trip: &mut Trip, current_ma: u32, rating_ma: u32, expert: bool) {
    if !expert {
        trip.strain = 0;
        return;
    }
    if trip.tripped {
        return;
    }
    if u64::from(current_ma) * 100 > u64::from(rating_ma) * LONG_PERCENT {
        trip.strain = trip.strain.saturating_add(1);
        trip.tripped = trip.strain >= STRAIN_MINUTES;
    } else {
        trip.strain = trip.strain.saturating_sub(1);
    }
}

fn milliamps(watts: u32, volts: u16) -> u32 {
    (u64::from(watts) * 1000 / u64::from(volts.max(1))) as u32
}

impl Plant {
    /// Works out what everything draws as things stand.
    pub fn power_flow(&self, registry: &Registry, campus: &Campus) -> PowerFlow {
        let mut flow = PowerFlow::default();
        let Some(region) = registry.region.get(&self.region) else {
            return flow;
        };
        let phase_volts = region.spec.phase_volts;

        // The panels, where each takes its power from, and the circuits.
        let panels: Vec<(u32, &super::Gear, u16, Supply)> = self
            .gear
            .iter()
            .filter(|(_, g)| g.installed)
            .filter_map(|(&id, g)| {
                let Kind::Panel(part) = &g.kind else {
                    return None;
                };
                let main = registry.panel.get(part)?.spec.item.main_amps;
                Some((id, g, main, self.supply_in(registry, campus, id, 0)))
            })
            .collect();
        let panel_live = |panel: u32| {
            panels
                .iter()
                .any(|(id, g, _, supply)| *id == panel && !g.main.tripped && supply.live)
        };
        // Circuits that draw from their panel, and not from a battery of
        // their own.
        let mut mains_fed: BTreeMap<u32, u32> = BTreeMap::new();
        for (&id, gear) in &self.gear {
            let Kind::Pdu(part) = &gear.kind else {
                continue;
            };
            if !gear.installed {
                continue;
            }
            let strip = registry.pdu.get(part).map(|p| &p.spec.item);
            let worn = gear.care.faulty && gear.care.known;
            let share = if worn { WEAK_BATTERY_PERCENT } else { 100 };
            let mut circuit = CircuitLoad {
                strip_ma: strip.map_or(0, |p| u32::from(p.amps) * 1000),
                battery_capacity: strip.map_or(0, |p| u64::from(p.battery_wh) * 60) * share / 100,
                ..CircuitLoad::default()
            };
            circuit.battery_charge = circuit.battery_capacity.saturating_sub(gear.energy.drained);
            let mut fed = false;
            if let Some((link_id, link)) = self.link_at(End::Input { pdu: id }) {
                circuit.feed = Some(link_id);
                circuit.rating_ma = link
                    .breaker
                    .as_ref()
                    .and_then(|b| registry.breaker.get(b))
                    .map_or(0, |b| u32::from(b.spec.item.amps) * 1000);
                if let End::Breaker { panel, .. } = link.a
                    && panel_live(panel)
                    && link.works()
                    && link.on
                    && !link.trip.tripped
                    && !gear.main.tripped
                {
                    fed = true;
                    mains_fed.insert(id, panel);
                }
            }
            // A UPS with no circuit to speak of still has what is in it.
            let held = gear.energy.dropped > 0;
            fed &= !held;
            circuit.on_battery = !fed && !held && !gear.main.tripped && circuit.battery_charge > 0;
            circuit.live = fed || circuit.on_battery;
            if circuit.on_battery && circuit.rating_ma == 0 {
                circuit.rating_ma = circuit.strip_ma;
            }
            flow.circuits.insert(id, circuit);
        }

        // What each device draws, and from which outlets.
        let mut phase_watts: BTreeMap<u32, [u32; 3]> = BTreeMap::new();
        let mut cords: BTreeMap<u32, Vec<(u8, u32, u16)>> = BTreeMap::new();
        for link in self.links.values().filter(|l| l.works()) {
            if let (End::Outlet { pdu, outlet }, End::Inlet { gear, inlet }) = (link.a, link.b)
                && flow.circuits.get(&pdu).is_some_and(|c| c.live)
            {
                cords.entry(gear).or_default().push((inlet, pdu, outlet));
            }
        }
        for (&id, gear) in &self.gear {
            if !gear.installed || !gear.kind.is_device() {
                continue;
            }
            let mut live = cords.remove(&id).unwrap_or_default();
            live.sort_unstable();
            // A dead supply draws nothing, whatever it is plugged into.
            live.retain(|&(inlet, ..)| !gear.health.psu_dead(inlet));
            let mut load = DeviceLoad {
                state: DeviceState::NoPower,
                watts: 0,
                live_inlets: live.len() as u8,
            };
            let stage = gear.climate.stage;
            if !live.is_empty() && gear.switched_off {
                load.state = DeviceState::SwitchedOff;
            } else if !live.is_empty() && gear.shed {
                load.state = DeviceState::Shed;
            } else if !live.is_empty() && stage == HeatStage::Off {
                load.state = DeviceState::Overheated;
            } else if !live.is_empty() {
                load.state = if gear.energy.boot > 0 {
                    DeviceState::Booting
                } else {
                    DeviceState::Running
                };
                load.watts = match &gear.kind {
                    Kind::Client(theirs) => theirs.watts,
                    Kind::Switch(_) | Kind::Chassis(_) => {
                        let wanted = spec_of(registry, &gear.kind).map_or(0, |s| {
                            u32::from(if gear.load_test { s.max_w } else { s.idle_w })
                        });
                        // A modular device needs enough of its supplies live
                        // to carry what is in it.
                        let short = match &gear.kind {
                            Kind::Chassis(build) => {
                                let each = supply_watts(registry, build);
                                each.saturating_mul(live.len() as u32) < wanted
                            }
                            _ => false,
                        };
                        if short {
                            load.state = DeviceState::SupplyOverload;
                            0
                        } else {
                            wanted
                        }
                    }
                    Kind::Server {
                        design,
                        idle_w,
                        max_w,
                    } => {
                        let supplies: Vec<_> = design
                            .parts()
                            .iter()
                            .filter(|f| f.slot.kind == SlotKind::Psu)
                            .filter_map(|f| registry.psu.get(&f.part))
                            .collect();
                        debug_assert_eq!(supplies.len(), device_inlets(registry, &gear.kind).len());
                        let fed: Vec<_> = live
                            .iter()
                            .filter_map(|&(inlet, ..)| supplies.get(usize::from(inlet)))
                            .collect();
                        let more = max_w.saturating_sub(*idle_w);
                        let mut wanted = if gear.load_test {
                            *max_w
                        } else {
                            idle_w + more * u32::from(gear.work.min(100)) / 100
                        };
                        // A processor that slows to stay cool draws less.
                        if stage == HeatStage::Throttled {
                            wanted -= wanted.saturating_sub(*idle_w) / 2;
                        }
                        let can: u32 = fed.iter().map(|p| u32::from(p.spec.item.watts)).sum();
                        match fed.first() {
                            Some(psu) if wanted <= can => {
                                from_the_wall(&psu.spec.item, fed.len() as u64, wanted.into())
                                    as u32
                            }
                            _ => {
                                load.state = DeviceState::SupplyOverload;
                                0
                            }
                        }
                    }
                    _ => 0,
                };
                if stage >= HeatStage::FastFans {
                    load.watts += load.watts * FAN_EXTRA_PERCENT / 100;
                }
                // Supplies with power share the load evenly.
                let count = live.len() as u32;
                for (i, &(_, pdu, outlet)) in live.iter().enumerate() {
                    let share = load.watts / count + u32::from((i as u32) < load.watts % count);
                    let phase = match self.item(pdu).map(|g| &g.kind) {
                        Some(Kind::Pdu(part)) => device_outlets(registry, &self.region, part)
                            .get(usize::from(outlet))
                            .map_or(0, |o| usize::from(o.phase)),
                        _ => 0,
                    };
                    phase_watts.entry(pdu).or_default()[phase] += share;
                }
            }
            flow.devices.insert(id, load);
        }

        // Add it up by circuit and by each panel's phases.
        let mut panel_watts: BTreeMap<u32, [u32; 3]> = BTreeMap::new();
        for (&pdu, circuit) in &mut flow.circuits {
            let watts = phase_watts.get(&pdu).copied().unwrap_or_default();
            circuit.watts = watts.iter().sum();
            let Some(Kind::Pdu(part)) = self.item(pdu).map(|g| &g.kind) else {
                continue;
            };
            let poles = registry.pdu.get(part).map_or(1, |p| p.spec.item.poles);
            let volts = device_outlets(registry, &self.region, part)
                .first()
                .map_or(phase_volts, |o| o.volts);
            circuit.phase_ma = if poles == 3 {
                watts.map(|w| milliamps(w, phase_volts))
            } else {
                [milliamps(circuit.watts, volts), 0, 0]
            };
            let Some(&panel) = mains_fed.get(&pdu) else {
                continue;
            };
            let slot = circuit.feed.and_then(|f| match self.links.get(&f)?.a {
                End::Breaker { slot, .. } => Some(usize::from(slot)),
                _ => None,
            });
            let Some(slot) = slot else {
                continue;
            };
            let phases = panel_watts.entry(panel).or_default();
            // Pole spaces take the three phases in turn.
            match poles {
                3 => {
                    for (i, w) in watts.into_iter().enumerate() {
                        phases[(slot + i) % 3] += w;
                    }
                }
                2 => {
                    phases[slot % 3] += circuit.watts / 2;
                    phases[(slot + 1) % 3] += circuit.watts - circuit.watts / 2;
                }
                _ => phases[slot % 3] += circuit.watts,
            }
        }

        for (&id, gear) in &self.gear {
            let Some(unit) = Plant::cooler_of(registry, gear).filter(|u| u.role.takes_power())
            else {
                continue;
            };
            if !gear.installed {
                continue;
            }
            let mut cooler = CoolerLoad::default();
            if let Some((link_id, link)) = self.link_at(End::Input { pdu: id })
                && let Some(breaker) = link.breaker.as_ref().and_then(|b| registry.breaker.get(b))
                && let End::Breaker { panel, slot } = link.a
            {
                let breaker = &breaker.spec.item;
                cooler.feed = Some(link_id);
                cooler.rating_ma = u32::from(breaker.amps) * 1000;
                cooler.live = panel_live(panel) && link.works() && link.on && !link.trip.tripped;
                if cooler.live {
                    // Before its first minute it draws as one standing by.
                    // What is off or has stopped draws only what it says.
                    let idle = if Plant::resting(gear) || gear.care.broken {
                        0
                    } else {
                        unit.power_w / 10
                    };
                    cooler.watts = gear.climate.draw_w.max(idle);
                    cooler.current_ma = self.cooler_current(registry, breaker.poles, cooler.watts);
                    let phases = panel_watts.entry(panel).or_default();
                    let slot = usize::from(slot);
                    let poles = usize::from(breaker.poles.clamp(1, 3));
                    let each = cooler.watts / poles as u32;
                    for pole in 0..poles {
                        phases[(slot + pole) % 3] += each;
                    }
                    phases[slot % 3] += cooler.watts - each * poles as u32;
                }
            }
            flow.coolers.insert(id, cooler);
        }

        let drawn = |panel: u32| -> u64 {
            panel_watts
                .get(&panel)
                .map_or(0, |p| p.iter().map(|&w| u64::from(w)).sum())
        };
        let mut through: BTreeMap<u32, u64> = BTreeMap::new();
        let mut on_battery: BTreeSet<u32> = BTreeSet::new();
        for (id, gear, main_amps, supply) in &panels {
            let watts = drawn(*id);
            let live = !gear.main.tripped && supply.live;
            if live {
                for &unit in &supply.through {
                    *through.entry(unit).or_default() += watts;
                }
                on_battery.extend(supply.battery);
                if !supply.lines.is_empty() {
                    flow.utility_watts = flow.utility_watts.saturating_add(watts as u32);
                }
            }
            let main = u64::from(*main_amps) * 1000;
            let rating = if supply.live {
                // Panels straight on the same lines share what they bring.
                let others: u64 = panels
                    .iter()
                    .filter(|(other, _, _, theirs)| {
                        other != id
                            && supply.through.is_empty()
                            && theirs.through.is_empty()
                            && theirs.lines == supply.lines
                    })
                    .map(|(other, ..)| drawn(*other))
                    .sum();
                let left = supply.limit_w.saturating_sub(others);
                main.min(left * 1000 / (3 * u64::from(phase_volts.max(1))))
            } else {
                main
            };
            let phases = panel_watts.get(id).copied().unwrap_or_default();
            flow.panels.push(PanelLoad {
                panel: *id,
                live,
                watts: watts as u32,
                phase_ma: phases.map(|w| milliamps(w, phase_volts)),
                rating_ma: u32::try_from(rating).unwrap_or(u32::MAX),
            });
        }
        flow.units = self.unit_loads(registry, campus, &through, &on_battery);
        flow
    }

    /// Sets how hard batch work drives each server. Those not named rest.
    pub(crate) fn set_work(&mut self, work: &BTreeMap<u32, u8>) {
        for (id, gear) in &mut self.gear {
            gear.work = work.get(id).copied().unwrap_or(0);
        }
    }

    /// One minute of heating and cooling in the breakers.
    pub(crate) fn step_power(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        complexity: Complexity,
    ) -> Vec<CareNews> {
        let flow = self.power_flow(registry, campus);
        let hold = registry
            .region
            .get(&self.region)
            .map_or(100, |r| u64::from(r.spec.hold_percent));
        let expert = complexity == Complexity::Expert;
        for (&pdu, circuit) in &flow.circuits {
            let current = if circuit.live { circuit.peak_ma() } else { 0 };
            if let Some(link) = circuit.feed.and_then(|f| self.links.get_mut(&f)) {
                warm(&mut link.trip, current, circuit.rating_ma, hold);
                strain(&mut link.trip, current, circuit.rating_ma, expert);
            }
            if let Some(gear) = self.gear.get_mut(&pdu) {
                strain(&mut gear.main, current, circuit.strip_ma, expert);
            }
        }
        for cooler in flow.coolers.values() {
            if let Some(link) = cooler.feed.and_then(|f| self.links.get_mut(&f)) {
                let current = if cooler.live { cooler.current_ma } else { 0 };
                warm(&mut link.trip, current, cooler.rating_ma, hold);
            }
        }
        for panel in &flow.panels {
            if let Some(gear) = self.gear.get_mut(&panel.panel) {
                let current = panel.phase_ma.into_iter().max().unwrap_or(0);
                let current = if panel.live { current } else { 0 };
                // At the expert level a badly balanced panel holds less.
                let rating = if expert && panel.unbalanced() {
                    panel.rating_ma / 100 * UNBALANCED_HOLDS
                } else {
                    panel.rating_ma
                };
                warm(&mut gear.main, current, rating, hold);
                strain(&mut gear.main, current, rating, expert);
            }
        }
        for (&id, unit) in &flow.units {
            if unit.rating_w > 0
                && let Some(gear) = self.gear.get_mut(&id)
            {
                let watts = if unit.live { unit.watts } else { 0 };
                warm(&mut gear.main, watts, unit.rating_w, hold);
                strain(&mut gear.main, watts, unit.rating_w, expert);
            }
        }
        let worn = self.step_stores(registry, campus, &flow);
        for gear in self.gear.values_mut() {
            gear.energy.dropped = gear.energy.dropped.saturating_sub(1);
        }
        for (&id, load) in &flow.devices {
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let energy = &mut gear.energy;
            match load.state {
                DeviceState::Running => energy.up = true,
                DeviceState::Booting => energy.boot = energy.boot.saturating_sub(1),
                DeviceState::NoPower | DeviceState::Overheated | DeviceState::SwitchedOff => {
                    if std::mem::take(&mut energy.up) || energy.boot > 0 {
                        energy.boot = BOOT_MINUTES;
                    }
                }
                DeviceState::SupplyOverload | DeviceState::Shed => {}
            }
        }
        if complexity == Complexity::Technician {
            self.recover(registry, campus, hold);
        }
        worn
    }

    /// Whether anything carries more than the expert level lets it for long.
    pub(crate) fn over_long_limit(&self, flow: &PowerFlow) -> bool {
        let over = |ma: u32, rating: u32| u64::from(ma) * 100 > u64::from(rating) * LONG_PERCENT;
        flow.circuits
            .values()
            .any(|c| c.live && (over(c.peak_ma(), c.rating_ma) || over(c.peak_ma(), c.strip_ma)))
            || flow
                .panels
                .iter()
                .any(|p| p.live && over(p.phase_ma.into_iter().max().unwrap_or(0), p.rating_ma))
            || flow
                .units
                .values()
                .any(|u| u.live && u.rating_w > 0 && over(u.watts, u.rating_w))
    }

    /// Undoes what a level of power or cabling did, on leaving it.
    pub(crate) fn leave_levels(&mut self, from: Levels, to: Levels) {
        if from.cabling == Complexity::Technician && to.cabling != Complexity::Technician {
            self.to_cable.clear();
        }
        if from.power == to.power {
            return;
        }
        match from.power {
            Complexity::Technician => {
                for gear in self.gear.values_mut() {
                    gear.shed = false;
                }
            }
            Complexity::Expert => {
                for gear in self.gear.values_mut() {
                    gear.main.strain = 0;
                }
                for link in self.links.values_mut() {
                    link.trip.strain = 0;
                }
            }
            Complexity::Engineer => {}
        }
    }

    /// The technician level's way with power: a tripped breaker comes back
    /// after a while, with enough switched off that it holds, and what was
    /// switched off comes back once there is room for it flat out.
    fn recover(&mut self, registry: &Registry, campus: &Campus, hold: u64) {
        let mut ready = Vec::new();
        for (&id, link) in &mut self.links {
            if link.trip.tripped {
                link.trip.down = link.trip.down.saturating_add(1);
                if link.trip.down >= RESET_MINUTES {
                    link.trip = Trip::default();
                    ready.push(id);
                }
            }
        }
        for gear in self.gear.values_mut() {
            if gear.main.tripped {
                gear.main.down = gear.main.down.saturating_add(1);
                if gear.main.down >= RESET_MINUTES {
                    gear.main = Trip::default();
                    ready.push(0);
                }
            }
        }
        // Whatever just came back must not go straight out again.
        if !ready.is_empty() {
            while let Some(pdu) = self.overloaded(&self.power_flow(registry, campus), hold) {
                if !self.shed_one(registry, campus, pdu) {
                    break;
                }
            }
        }
        let waiting: Vec<u32> = self
            .gear
            .iter()
            .filter(|(_, g)| g.shed)
            .map(|(&id, _)| id)
            .collect();
        for id in waiting {
            let mut trial = self.clone();
            if let Some(gear) = trial.gear.get_mut(&id) {
                (gear.shed, gear.load_test) = (false, true);
            }
            let flow = trial.power_flow(registry, campus);
            if trial.overloaded(&flow, hold).is_none()
                && let Some(gear) = self.gear.get_mut(&id)
            {
                gear.shed = false;
                break;
            }
        }
    }

    /// Where something carries more than it will hold: a power strip, or
    /// nothing in particular for the panel.
    fn overloaded(&self, flow: &PowerFlow, hold: u64) -> Option<Option<u32>> {
        let over = |ma: u32, rating: u32| u64::from(ma) * 100 > u64::from(rating) * hold;
        let strip = flow
            .circuits
            .iter()
            .find(|(_, c)| c.live && over(c.peak_ma(), c.rating_ma));
        if let Some((&pdu, _)) = strip {
            return Some(Some(pdu));
        }
        let panel = flow
            .panels
            .iter()
            .any(|p| p.live && over(p.phase_ma.into_iter().max().unwrap_or(0), p.rating_ma));
        let unit = flow
            .units
            .values()
            .any(|u| u.live && u.rating_w > 0 && over(u.watts, u.rating_w));
        (panel || unit).then_some(None)
    }

    /// Switches off the running device that draws the most from a strip, or
    /// from any. Switches go last, since they take the network with them.
    fn shed_one(&mut self, registry: &Registry, campus: &Campus, pdu: Option<u32>) -> bool {
        let flow = self.power_flow(registry, campus);
        let on_strip = |gear: u32| {
            self.links.values().any(|l| {
                matches!((l.a, l.b), (End::Outlet { pdu: from, .. }, End::Inlet { gear: to, .. })
                    if to == gear && pdu.is_none_or(|p| p == from))
            })
        };
        let victim = flow
            .devices
            .iter()
            .filter(|&(&id, load)| load.watts > 0 && on_strip(id))
            .max_by_key(|&(&id, load)| {
                let switch = self.item(id).is_some_and(|g| g.kind.is_switch());
                (!switch, load.watts, id)
            })
            .map(|(&id, _)| id);
        let Some(gear) = victim.and_then(|id| self.gear.get_mut(&id)) else {
            return false;
        };
        gear.shed = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minutes until a cold breaker trips.
    fn minutes(percent: u64, hold: u64) -> Option<u32> {
        heat_per_minute(percent, hold).map(|heat| TRIP_HEAT.div_ceil(heat))
    }

    #[test]
    fn bigger_overloads_trip_sooner() {
        assert_eq!(minutes(100, 100), None);
        assert_eq!(minutes(101, 100), Some(600));
        assert_eq!(minutes(125, 100), Some(22));
        assert_eq!(minutes(150, 100), Some(10));
        assert_eq!(minutes(200, 100), Some(4));
        assert_eq!(minutes(500, 100), Some(1));
    }

    #[test]
    fn european_breakers_hold_a_little_more() {
        assert_eq!(minutes(113, 113), None);
        // Within the hour at the conventional tripping current.
        assert!(minutes(145, 113).is_some_and(|m| m <= 60));
    }

    #[test]
    fn at_the_expert_level_a_long_load_above_80_percent_trips() {
        let mut trip = Trip::default();
        for _ in 0..STRAIN_MINUTES - 1 {
            strain(&mut trip, 16_100, 20_000, true);
        }
        assert!(!trip.tripped);
        strain(&mut trip, 16_100, 20_000, true);
        assert!(trip.tripped);
        // At 80% exactly it holds for ever, and below the expert level any
        // load does that the breaker itself holds.
        let mut trip = Trip::default();
        for _ in 0..STRAIN_MINUTES * 2 {
            strain(&mut trip, 16_000, 20_000, true);
            strain(&mut trip, 19_000, 20_000, false);
        }
        assert!(!trip.tripped && trip.strain == 0);
    }

    #[test]
    fn a_breaker_cools_when_the_load_goes() {
        let mut trip = Trip::default();
        for _ in 0..5 {
            warm(&mut trip, 25_000, 20_000, 100);
        }
        let hot = trip.heat;
        warm(&mut trip, 10_000, 20_000, 100);
        assert!(trip.heat < hot && !trip.tripped);
    }
}
