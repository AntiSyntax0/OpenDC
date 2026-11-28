//! Where the electricity goes, and the breakers that stop it. The values are
//! simplified: see docs/ELECTRICAL.md.

use std::collections::BTreeMap;

use opendc_data::Registry;
use opendc_data::defs::{Service, SlotKind};

use super::{End, Kind, Plant, Trip, device_inlets, device_outlets};
use crate::Complexity;
use crate::campus::Campus;
use crate::server::from_the_wall;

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
/// At the technician level, how long a tripped breaker takes to recover.
pub const RESET_MINUTES: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Running,
    /// No cord to a live outlet.
    NoPower,
    /// The supplies that have power cannot deliver what it needs.
    SupplyOverload,
    /// Switched off to keep a circuit within its rating.
    Shed,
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
}

impl CircuitLoad {
    /// The current of the busiest phase.
    pub fn peak_ma(&self) -> u32 {
        self.phase_ma.into_iter().max().unwrap_or(0)
    }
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerFlow {
    /// Installed servers and switches.
    pub devices: BTreeMap<u32, DeviceLoad>,
    /// Installed PDUs.
    pub circuits: BTreeMap<u32, CircuitLoad>,
    pub panel: Option<PanelLoad>,
}

impl PowerFlow {
    pub fn running(&self, gear: u32) -> bool {
        self.devices
            .get(&gear)
            .is_some_and(|d| d.state == DeviceState::Running)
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
        let utility_w = campus.capacity(Service::Power) * 1000;

        // The panel and what its circuits could carry.
        let panel = self.gear.iter().find_map(|(&id, g)| match &g.kind {
            Kind::Panel(part) if g.installed => Some((id, g, registry.panel.get(part)?)),
            _ => None,
        });
        let panel_live = panel
            .as_ref()
            .is_some_and(|(_, g, _)| !g.main.tripped && utility_w > 0);
        for (&id, gear) in &self.gear {
            if !gear.installed || !matches!(gear.kind, Kind::Pdu(_)) {
                continue;
            }
            let mut circuit = CircuitLoad::default();
            if let Kind::Pdu(part) = &gear.kind {
                circuit.strip_ma = registry
                    .pdu
                    .get(part)
                    .map_or(0, |p| u32::from(p.spec.item.amps) * 1000);
            }
            if let Some((link_id, link)) = self.link_at(End::Input { pdu: id }) {
                circuit.feed = Some(link_id);
                circuit.rating_ma = link
                    .breaker
                    .as_ref()
                    .and_then(|b| registry.breaker.get(b))
                    .map_or(0, |b| u32::from(b.spec.item.amps) * 1000);
                circuit.live = panel_live
                    && link.installed
                    && link.on
                    && !link.trip.tripped
                    && !gear.main.tripped;
            }
            flow.circuits.insert(id, circuit);
        }

        // What each device draws, and from which outlets.
        let mut phase_watts: BTreeMap<u32, [u32; 3]> = BTreeMap::new();
        let mut cords: BTreeMap<u32, Vec<(u8, u32, u16)>> = BTreeMap::new();
        for link in self.links.values().filter(|l| l.installed) {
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
            let mut load = DeviceLoad {
                state: DeviceState::NoPower,
                watts: 0,
                live_inlets: live.len() as u8,
            };
            if !live.is_empty() && gear.shed {
                load.state = DeviceState::Shed;
            } else if !live.is_empty() {
                load.state = DeviceState::Running;
                load.watts = match &gear.kind {
                    Kind::Client(theirs) => theirs.watts,
                    Kind::Switch(part) => registry.switch.get(part).map_or(0, |s| {
                        u32::from(if gear.load_test {
                            s.spec.item.max_w
                        } else {
                            s.spec.item.idle_w
                        })
                    }),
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
                        let wanted = if gear.load_test {
                            *max_w
                        } else {
                            let more = max_w.saturating_sub(*idle_w);
                            idle_w + more * u32::from(gear.work.min(100)) / 100
                        };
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

        // Add it up by circuit and by the panel's phases.
        let mut panel_watts = [0u32; 3];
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
            let slot = circuit.feed.and_then(|f| match self.links.get(&f)?.a {
                End::Breaker { slot, .. } => Some(usize::from(slot)),
                _ => None,
            });
            let Some(slot) = slot else {
                continue;
            };
            // Pole spaces take the three phases in turn.
            match poles {
                3 => {
                    for (i, w) in watts.into_iter().enumerate() {
                        panel_watts[(slot + i) % 3] += w;
                    }
                }
                2 => {
                    panel_watts[slot % 3] += circuit.watts / 2;
                    panel_watts[(slot + 1) % 3] += circuit.watts - circuit.watts / 2;
                }
                _ => panel_watts[slot % 3] += circuit.watts,
            }
        }
        flow.panel = panel.map(|(id, _, part)| {
            let main = u64::from(part.spec.item.main_amps) * 1000;
            let from_utility = utility_w * 1000 / (3 * u64::from(phase_volts.max(1)));
            let rating = if utility_w > 0 {
                main.min(from_utility)
            } else {
                main
            };
            PanelLoad {
                panel: id,
                live: panel_live,
                watts: panel_watts.iter().sum(),
                phase_ma: panel_watts.map(|w| milliamps(w, phase_volts)),
                rating_ma: rating as u32,
            }
        });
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
    ) {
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
        if let Some(panel) = flow.panel
            && let Some(gear) = self.gear.get_mut(&panel.panel)
        {
            let current = panel.phase_ma.into_iter().max().unwrap_or(0);
            let current = if panel.live { current } else { 0 };
            warm(&mut gear.main, current, panel.rating_ma, hold);
            strain(&mut gear.main, current, panel.rating_ma, expert);
        }
        if complexity == Complexity::Technician {
            self.recover(registry, campus, hold);
        }
    }

    /// Whether anything carries more than the expert level lets it for long.
    pub(crate) fn over_long_limit(&self, flow: &PowerFlow) -> bool {
        let over = |ma: u32, rating: u32| u64::from(ma) * 100 > u64::from(rating) * LONG_PERCENT;
        flow.circuits
            .values()
            .any(|c| c.live && (over(c.peak_ma(), c.rating_ma) || over(c.peak_ma(), c.strip_ma)))
            || flow.panel.is_some_and(|p| {
                p.live && over(p.phase_ma.into_iter().max().unwrap_or(0), p.rating_ma)
            })
    }

    /// Undoes what a complexity level did, on leaving it.
    pub(crate) fn leave_complexity(&mut self, from: Complexity) {
        match from {
            Complexity::Technician => {
                self.to_cable.clear();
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
        flow.panel
            .filter(|p| p.live && over(p.phase_ma.into_iter().max().unwrap_or(0), p.rating_ma))
            .map(|_| None)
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
                let switch = matches!(self.item(id).map(|g| &g.kind), Some(Kind::Switch(_)));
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
