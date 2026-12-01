//! The cables that the technician level runs by itself: power cords, a circuit
//! for each power strip and one network cable for each device. These only
//! work out what to ask for.

use std::collections::BTreeSet;

use opendc_data::defs::{CoolingRole, Medium, PortType, UnitRole};
use opendc_data::{Date, Id, Registry};

use super::{End, Kind, LinkClass, LinkSpec, Place, Plant, device_inlets, device_ports};
use crate::campus::Campus;

/// The pipe that chilled water goes through.
fn water_pipe(registry: &Registry) -> Option<Id> {
    registry
        .cable
        .iter()
        .find(|(_, c)| c.spec.item.medium == Medium::Pipe)
        .map(|(id, _)| id.clone())
}

impl Plant {
    /// Marks equipment to be cabled as soon as there is somewhere to cable it
    /// to.
    pub(crate) fn want_cables(&mut self, gear: impl IntoIterator<Item = u32>) {
        self.to_cable.extend(gear);
    }

    pub(crate) fn want_cables_for_all(&mut self) {
        self.to_cable.extend(self.gear.keys().copied());
    }

    /// What is waiting for cables. Clients' own equipment, which arrives by
    /// itself, always is until it has them.
    pub(crate) fn wanting_cables(&self, registry: &Registry) -> Vec<u32> {
        let theirs = self
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Client(_)) && g.place != Place::Store)
            .map(|(id, _)| id);
        let mut all: BTreeSet<u32> = self.to_cable.clone();
        all.extend(theirs);
        // Power strips come first, so that cords have something to go to.
        let mut all: Vec<u32> = all.into_iter().collect();
        all.sort_by_key(|&id| {
            let kind = self.item(id).map(|g| &g.kind);
            (
                !matches!(kind, Some(Kind::Pdu(_))),
                !matches!(kind, Some(Kind::Switch(_))),
                // Routers go on the lines before anything hangs off them.
                !matches!(kind, Some(Kind::Switch(_))) || !self.is_router(registry, id),
                id,
            )
        });
        all
    }

    /// Takes equipment off the waiting list once it has all it needs, or is
    /// no longer in place.
    pub(crate) fn drop_satisfied(&mut self, registry: &Registry, id: u32) {
        let Some(gear) = self.item(id) else {
            self.to_cable.remove(&id);
            return;
        };
        let done = gear.place == Place::Store
            || match &gear.kind {
                Kind::Rack(_) | Kind::Panel(_) | Kind::Unit(_) => true,
                Kind::Cooler(_) => {
                    Self::cooler_of(registry, gear).is_none_or(|u| !u.role.takes_power())
                        || self.link_at(End::Input { pdu: id }).is_some()
                }
                Kind::Pdu(_) => self.link_at(End::Input { pdu: id }).is_some(),
                kind => {
                    let powered = (0..device_inlets(registry, kind).len()).all(|inlet| {
                        let end = End::Inlet {
                            gear: id,
                            inlet: inlet as u8,
                        };
                        !self.port_free(end)
                    });
                    powered
                        && !self.needs_network(registry, id)
                        && !self.needs_management(registry, id)
                }
            };
        if done {
            self.to_cable.remove(&id);
        }
    }

    pub(super) fn needs_network(&self, registry: &Registry, id: u32) -> bool {
        let Some(gear) = self.item(id) else {
            return false;
        };
        if device_ports(registry, &gear.kind).is_empty() {
            return false;
        }
        // One is on the way.
        let coming = self.staged().any(|(_, s)| {
            [s.link.a, s.link.b]
                .iter()
                .any(|e| matches!(e, End::Net { gear, .. } if *gear == id))
        });
        if coming && !matches!(gear.kind, Kind::Switch(_)) {
            return false;
        }
        match gear.kind {
            // A router wants a line, and a switch that needs a router a way
            // to one. An older switch makes do with any way out.
            Kind::Switch(_) if self.is_router(registry, id) => !self.links.values().any(|l| {
                let (a, b) = (l.a, l.b);
                [(a, b), (b, a)].into_iter().any(|(near, far)| {
                    matches!(near, End::Net { gear, .. } if gear == id)
                        && matches!(far, End::Uplink { .. })
                })
            }),
            Kind::Switch(_) if self.needs_router(id) => !self.reaches_provider(registry, id, true),
            Kind::Switch(_) => !self.links.values().any(|l| {
                let (a, b) = (l.a, l.b);
                [(a, b), (b, a)].into_iter().any(|(near, far)| {
                    matches!(near, End::Net { gear, .. } if gear == id) && self.is_upstream(far)
                })
            }),
            // A cable to the management controller alone carries nothing else.
            _ => !self.links.values().any(|l| {
                [l.a, l.b].iter().any(|&e| {
                    matches!(e, End::Net { gear, .. } if gear == id)
                        && !self.management_only(registry, e)
                })
            }),
        }
    }

    /// Whether a server's management controller has no cable and could have
    /// one.
    pub(super) fn needs_management(&self, registry: &Registry, id: u32) -> bool {
        let Some(port) = self
            .item(id)
            .and_then(|g| super::management_port(registry, &g.kind))
        else {
            return false;
        };
        let end = End::Net { gear: id, port };
        self.port_free(end)
            && !self
                .staged()
                .any(|(_, s)| s.link.a == end || s.link.b == end)
    }

    /// The cable from a server's management controller to a switch. It is
    /// only run once the server has its other cable.
    pub(crate) fn plan_management(
        &self,
        registry: &Registry,
        campus: &Campus,
        id: u32,
    ) -> Option<LinkSpec> {
        let placed = self.item(id).is_some_and(|g| g.place != Place::Store);
        if !placed || self.needs_network(registry, id) || !self.needs_management(registry, id) {
            return None;
        }
        let kind = &self.item(id)?.kind;
        let port = super::management_port(registry, kind)?;
        let spec = device_ports(registry, kind)
            .get(usize::from(port))
            .copied()?;
        let own = vec![(port, spec.speed_mbps, spec.port)];
        self.plan_network_from(registry, campus, id, own, &BTreeSet::new())
    }

    fn is_upstream(&self, end: End) -> bool {
        match end {
            End::Uplink { .. } => true,
            End::Net { gear, .. } => {
                matches!(self.item(gear).map(|g| &g.kind), Some(Kind::Switch(_)))
            }
            _ => false,
        }
    }

    /// Whether a switch's cables lead, through other switches, to a provider.
    /// With `by_router`, only a way through a router on the line counts.
    pub(super) fn reaches_provider(
        &self,
        registry: &Registry,
        switch: u32,
        by_router: bool,
    ) -> bool {
        let mut seen = BTreeSet::from([switch]);
        let mut next = vec![switch];
        while let Some(at) = next.pop() {
            for link in self.links.values() {
                for (near, far) in [(link.a, link.b), (link.b, link.a)] {
                    if !matches!(near, End::Net { gear, .. } if gear == at) {
                        continue;
                    }
                    match far {
                        End::Uplink { .. } if !by_router || self.is_router(registry, at) => {
                            return true;
                        }
                        End::Net { gear, .. }
                            if matches!(
                                self.item(gear).map(|g| &g.kind),
                                Some(Kind::Switch(_))
                            ) && seen.insert(gear) =>
                        {
                            next.push(gear);
                        }
                        _ => {}
                    }
                }
            }
        }
        false
    }

    /// The feeders that the technician level would have: each side of the
    /// chain as transformer, transfer switch, UPS and panel, as far as each
    /// is there, with several of a kind shared out between the sides. Gives
    /// the feeders to take out and those to run.
    pub(crate) fn plan_chain(&self, registry: &Registry) -> (Vec<u32>, Vec<LinkSpec>) {
        let none = (Vec::new(), Vec::new());
        let Some((feeder, _)) = registry
            .cable
            .iter()
            .find(|(_, c)| c.spec.item.medium == Medium::Feeder)
        else {
            return none;
        };
        let transformers = self.units_of(registry, UnitRole::Transformer);
        let switches = self.units_of(registry, UnitRole::TransferSwitch);
        let units = self.units_of(registry, UnitRole::Ups);
        let generators = self.units_of(registry, UnitRole::Generator);
        let cabinets = self.units_of(registry, UnitRole::BatteryCabinet);
        let panels: Vec<u32> = self
            .gear()
            .filter(|(_, g)| g.installed && matches!(g.kind, Kind::Panel(_)))
            .map(|(id, _)| id)
            .collect();
        // The one of a list that serves the side numbered `i`.
        let pick = |list: &[u32], i: usize| {
            (!list.is_empty()).then(|| End::PowerOut {
                gear: list[i % list.len()],
            })
        };
        let mut wanted: Vec<(u32, u8, Option<End>)> = Vec::new();
        for (i, &id) in switches.iter().enumerate() {
            wanted.push((id, 0, pick(&transformers, i)));
            wanted.push((id, 1, pick(&generators, i)));
        }
        for (i, &id) in units.iter().enumerate() {
            let from = pick(&switches, i).or_else(|| pick(&transformers, i));
            wanted.push((id, 0, from));
            // Each cabinet backs one UPS.
            let cabinet = cabinets.get(i).map(|&gear| End::PowerOut { gear });
            wanted.push((id, 1, cabinet));
        }
        for (i, &id) in panels.iter().enumerate() {
            let from = pick(&units, i)
                .or_else(|| pick(&switches, i))
                .or_else(|| pick(&transformers, i));
            wanted.push((id, 0, from));
        }
        let (mut out, mut run) = none;
        for (gear, input, source) in wanted {
            let end = End::PowerIn { gear, input };
            let now = self.link_at(end);
            if now.map(|(_, l)| l.a) == source {
                continue;
            }
            out.extend(now.map(|(id, _)| id));
            run.extend(source.map(|from| LinkSpec::new(from, end, feeder.clone())));
        }
        (out, run)
    }

    /// The cables a piece of equipment is short of that can be run now.
    pub(crate) fn plan_gear(
        &self,
        registry: &Registry,
        campus: &Campus,
        id: u32,
        date: Date,
    ) -> Vec<LinkSpec> {
        let Some(gear) = self.item(id).filter(|g| g.place != Place::Store) else {
            return Vec::new();
        };
        match &gear.kind {
            Kind::Rack(_) | Kind::Panel(_) | Kind::Unit(_) => Vec::new(),
            Kind::Pdu(_) | Kind::Cooler(_) => self
                .plan_circuit(registry, campus, id, date)
                .into_iter()
                .collect(),
            _ => {
                let Some(rack) = self.rack_of(id) else {
                    return Vec::new();
                };
                let mut specs: Vec<LinkSpec> = self
                    .plan_rack_power(registry, campus, rack)
                    .into_iter()
                    .filter(|s| matches!(s.b, End::Inlet { gear, .. } if gear == id))
                    .collect();
                if self.needs_network(registry, id) {
                    specs.extend(self.plan_network(registry, campus, id));
                }
                specs
            }
        }
    }

    /// The breakers a power strip may have, the largest and then the cheapest
    /// first.
    pub(super) fn breakers_for(&self, registry: &Registry, pdu: u32, date: Date) -> Vec<Id> {
        if let Some(gear) = self.item(pdu).filter(|g| matches!(g.kind, Kind::Cooler(_))) {
            // The smallest that carries it, and then the cheapest.
            let mut breakers: Vec<(u16, i64, &Id)> = registry
                .breaker
                .iter()
                .filter(|(id, b)| {
                    b.spec.item.regions.contains(self.region())
                        && self.breaker_carries(registry, gear, &b.spec.item)
                        && crate::server::unavailable(registry, id, date).is_none()
                })
                .map(|(id, b)| {
                    let size = b.spec.item.amps * u16::from(b.spec.item.poles);
                    (size, b.spec.listing.price, id)
                })
                .collect();
            breakers.sort();
            return breakers.into_iter().map(|b| b.2.clone()).collect();
        }
        let Some(Kind::Pdu(part)) = self.item(pdu).map(|g| &g.kind) else {
            return Vec::new();
        };
        let Some(strip) = registry.pdu.get(part).map(|p| &p.spec.item) else {
            return Vec::new();
        };
        let mut breakers: Vec<(u16, i64, &Id)> = registry
            .breaker
            .iter()
            .filter(|(id, b)| {
                let b = &b.spec.item;
                b.regions.contains(self.region())
                    && b.poles == strip.poles
                    && b.amps <= strip.amps
                    && crate::server::unavailable(registry, id, date).is_none()
            })
            .map(|(id, b)| (b.spec.item.amps, b.spec.listing.price, id))
            .collect();
        breakers.sort_by_key(|&(amps, price, id)| (std::cmp::Reverse(amps), price, id));
        breakers.into_iter().map(|b| b.2.clone()).collect()
    }

    /// A breaker and a whip for a power strip: the largest breaker it may
    /// have, in the first places that are free.
    fn plan_circuit(
        &self,
        registry: &Registry,
        campus: &Campus,
        pdu: u32,
        date: Date,
    ) -> Option<LinkSpec> {
        let mut panels: Vec<(usize, u32)> = self
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Panel(_)) && g.place != Place::Store)
            .map(|(id, _)| (self.pole_spaces(registry, id).len(), id))
            .collect();
        // The emptiest first, which shares strips between two sides.
        panels.sort_unstable();
        let panels: Vec<u32> = panels.into_iter().map(|p| p.1).collect();
        self.circuit_on(registry, campus, pdu, date, &panels)
    }

    /// The same, on the first of some panels that has room.
    /// The circuit from one panel that would suit a power strip, a fan or a
    /// unit that has none yet.
    pub fn circuit_for(
        &self,
        registry: &Registry,
        campus: &Campus,
        id: u32,
        panel: u32,
        date: Date,
    ) -> Option<LinkSpec> {
        self.circuit_on(registry, campus, id, date, &[panel])
    }

    pub(super) fn circuit_on(
        &self,
        registry: &Registry,
        campus: &Campus,
        pdu: u32,
        date: Date,
        panels: &[u32],
    ) -> Option<LinkSpec> {
        if self.link_at(End::Input { pdu }).is_some() {
            return None;
        }
        let breaker = self.breakers_for(registry, pdu, date).into_iter().next()?;
        let poles = registry.breaker.get(&breaker)?.spec.item.poles;
        let (feed, _) = registry
            .cable
            .iter()
            .find(|(_, c)| c.spec.item.medium == Medium::Feed)?;
        for &panel in panels {
            let Some(slot) = self.balanced_slot(registry, panel, poles) else {
                continue;
            };
            let mut spec = LinkSpec::new(
                End::Breaker { panel, slot },
                End::Input { pdu },
                feed.clone(),
            );
            spec.breaker = Some(breaker.clone());
            if self.draft(registry, campus, &spec).is_ok() {
                return Some(spec);
            }
        }
        None
    }

    /// The indoor units that are in place and have no lines yet.
    pub(crate) fn wanting_lines(&self, registry: &Registry) -> Vec<u32> {
        self.gear()
            .filter(|(_, g)| g.place != Place::Store)
            .filter(|(_, g)| Self::cooler_of(registry, g).is_some_and(|u| u.role.needs_condenser()))
            .map(|(id, _)| id)
            .filter(|&id| self.port_free(End::Coil { gear: id }))
            .collect()
    }

    /// The places on condensers that lines from a unit could go to: first on
    /// those with the most to spare, then on the nearest.
    pub fn plan_lines(&self, registry: &Registry, unit: u32) -> Vec<LinkSpec> {
        let Some((lines, _)) = registry
            .cable
            .iter()
            .find(|(_, c)| c.spec.item.medium == Medium::Refrigerant)
        else {
            return Vec::new();
        };
        let Some(from) = self.tile_of(unit) else {
            return Vec::new();
        };
        let watts = |id: u32| {
            self.item(id)
                .and_then(|g| Self::cooler_of(registry, g))
                .map_or(0, |u| i64::from(u.cooling_w))
        };
        let mut places = Vec::new();
        for (id, gear) in self.gear().filter(|(_, g)| g.place != Place::Store) {
            let Some(condenser) =
                Self::cooler_of(registry, gear).filter(|u| u.role == CoolingRole::Condenser)
            else {
                continue;
            };
            let taken: i64 = self
                .links
                .values()
                .filter_map(|l| match (l.a, l.b) {
                    (End::Coil { gear }, End::Condenser { gear: to, .. }) if to == id => {
                        Some(watts(gear))
                    }
                    _ => None,
                })
                .sum();
            let spare = i64::from(condenser.cooling_w) - taken;
            let walk = self
                .tile_of(id)
                .map_or(u32::MAX, |to| from.0.abs_diff(to.0) + from.1.abs_diff(to.1));
            for port in 0..condenser.circuits {
                let end = End::Condenser { gear: id, port };
                if self.port_free(end) {
                    places.push(((spare < watts(unit), walk, id, port), end));
                    break;
                }
            }
        }
        places.sort_unstable_by_key(|p| p.0);
        places
            .into_iter()
            .map(|(_, end)| LinkSpec::new(End::Coil { gear: unit }, end, lines.clone()))
            .collect()
    }

    /// The two pipes that would join two units of a chilled water loop, if
    /// both have a joint to spare for each.
    pub fn pipe_pair(&self, registry: &Registry, a: u32, b: u32) -> Option<[LinkSpec; 2]> {
        let pipe = water_pipe(registry)?;
        let free = |gear: u32, back: bool| {
            let unit = self
                .item(gear)
                .and_then(|g| Self::water_unit(registry, g))?;
            (0..unit.connections)
                .map(|port| End::Pipe { gear, port, back })
                .find(|&end| self.port_free(end))
        };
        let spec = |back: bool| Some(LinkSpec::new(free(a, back)?, free(b, back)?, pipe.clone()));
        Some([spec(false)?, spec(true)?])
    }

    /// One pipe from a unit to another, out or back.
    pub fn pipe_to(&self, registry: &Registry, a: u32, b: u32, back: bool) -> Option<LinkSpec> {
        let pipe = water_pipe(registry)?;
        let free = |gear: u32| {
            let unit = self
                .item(gear)
                .and_then(|g| Self::water_unit(registry, g))?;
            (0..unit.connections)
                .map(|port| End::Pipe { gear, port, back })
                .find(|&end| self.port_free(end))
        };
        Some(LinkSpec::new(free(a)?, free(b)?, pipe))
    }

    /// The units of chilled water loops that are in place, with what each is.
    fn water_units(&self, registry: &Registry) -> Vec<(u32, CoolingRole, u32)> {
        self.gear()
            .filter(|(_, g)| g.place != Place::Store)
            .filter_map(|(id, g)| {
                let unit = Self::water_unit(registry, g)?;
                Some((id, unit.role, unit.pump_w))
            })
            .collect()
    }

    /// What a unit could be piped to, the best first: a pump, then a chiller,
    /// and of those the nearest. Units it is joined to already are left out.
    pub fn pipe_partners(&self, registry: &Registry, unit: u32) -> Vec<u32> {
        let Some(from) = self.tile_of(unit) else {
            return Vec::new();
        };
        let joints = self.pipe_joints(false);
        let Some(own) = self
            .item(unit)
            .and_then(|g| Self::water_unit(registry, g))
            .map(|u| u.role)
        else {
            return Vec::new();
        };
        let mut found: Vec<(u8, u32, u32)> = self
            .water_units(registry)
            .into_iter()
            .filter(|&(id, role, _)| id != unit && super::liquid::may_be_piped(own, role))
            .filter(|&(id, ..)| joints.get(&(id.min(unit), id.max(unit))) != Some(&(true, true)))
            .map(|(id, role, _)| {
                let rank = match role {
                    CoolingRole::Pump => 0,
                    CoolingRole::Chiller | CoolingRole::WaterChiller => 1,
                    CoolingRole::Tower | CoolingRole::DryCooler => 2,
                    // A manifold's hoses go nowhere else.
                    CoolingRole::Cdu if own == CoolingRole::Manifold => 0,
                    _ => 3,
                };
                let walk = self
                    .tile_of(id)
                    .map_or(u32::MAX, |to| from.0.abs_diff(to.0) + from.1.abs_diff(to.1));
                (rank, walk, id)
            })
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// The pairs of pipes worth trying next to make one loop of everything,
    /// the best first. Pumps are joined first, then what makes water cold,
    /// and CRAH units last, to a loop that has a pump.
    pub(crate) fn plan_loop(&self, registry: &Registry, campus: &Campus) -> Vec<[LinkSpec; 2]> {
        let units = self.water_units(registry);
        let pumps = |id: u32| units.iter().any(|u| u.0 == id && u.2 > 0);
        let groups = self.pipe_groups(false);
        // The loop to build on: the one with the most pumps, then the biggest.
        let main: BTreeSet<u32> = groups
            .iter()
            .max_by_key(|g| (g.iter().filter(|&&id| pumps(id)).count(), g.len()))
            .map(|g| g.iter().copied().collect())
            .unwrap_or_default();
        let main_pumps = main.iter().any(|&id| pumps(id));
        let order = |role: CoolingRole| match role {
            CoolingRole::Pump => 0,
            CoolingRole::Chiller | CoolingRole::WaterChiller => 1,
            CoolingRole::Tower => 2,
            CoolingRole::DryCooler => 3,
            // Manifolds wait for their coolant units to be on the loop.
            CoolingRole::Manifold => 5,
            _ => 4,
        };
        let mut waiting: Vec<(u8, u32, CoolingRole)> = units
            .iter()
            .filter(|u| !main.contains(&u.0))
            .map(|&(id, role, _)| (order(role), id, role))
            .collect();
        waiting.sort_unstable_by_key(|w| (w.0, w.1));
        let mut plans = Vec::new();
        for (_, id, role) in waiting {
            for partner in self.pipe_partners(registry, id) {
                // With no loop yet, any two make a start. A CRAH unit waits
                // for one that has a pump.
                let waits = role.uses_chilled_water() || role == CoolingRole::Manifold;
                let joins = if main.is_empty() {
                    !waits || pumps(partner)
                } else {
                    main.contains(&partner) && (!waits || main_pumps)
                };
                if joins
                    && let Some(pair) = self.pipe_pair(registry, id, partner)
                    && pair
                        .iter()
                        .all(|spec| self.draft(registry, campus, spec).is_ok())
                {
                    plans.push(pair);
                    break;
                }
            }
        }
        plans
    }

    /// One network cable: to a switch, in the same rack if one has room, as
    /// fast and then as cheap as can be. A switch goes to a provider's line
    /// first.
    fn plan_network(&self, registry: &Registry, campus: &Campus, id: u32) -> Option<LinkSpec> {
        self.plan_network_to(registry, campus, id, &BTreeSet::new())
    }

    /// The same, linking only to the switches named, if any are.
    pub(super) fn plan_network_to(
        &self,
        registry: &Registry,
        campus: &Campus,
        id: u32,
        allowed: &BTreeSet<u32>,
    ) -> Option<LinkSpec> {
        let own = self.free_ports(registry, id);
        self.plan_network_from(registry, campus, id, own, allowed)
    }

    /// The same, out of one of the ports given.
    fn plan_network_from(
        &self,
        registry: &Registry,
        campus: &Campus,
        id: u32,
        own: Vec<(u16, u32, PortType)>,
        allowed: &BTreeSet<u32>,
    ) -> Option<LinkSpec> {
        let kind = &self.item(id)?.kind;
        let mut far: Vec<(bool, End, u32, PortType)> = Vec::new();
        let switch = matches!(kind, Kind::Switch(_));
        let router = self.is_router(registry, id);
        let by_router = self.needs_router(id);
        // Only a router goes straight onto a line, once one is needed.
        if switch && (router || !by_router) {
            for (hookup, _) in campus.hookups() {
                let Some((count, port)) = campus.handoff(registry, hookup) else {
                    continue;
                };
                let free = (0..count)
                    .map(|port| End::Uplink { hookup, port })
                    .find(|&end| self.port_free(end));
                far.extend(free.map(|end| (false, end, port.speed_mbps, port.port)));
            }
        }
        let rack = self.rack_of(id);
        let switches = self.gear().filter(|&(other, g)| {
            other != id
                && (allowed.is_empty() || allowed.contains(&other))
                && matches!(g.kind, Kind::Switch(_))
                && g.place != Place::Store
                // Between switches, only towards a way out, so no loop forms.
                // What needs a router goes only towards one.
                && !router
                && (!(switch || by_router) || self.reaches_provider(registry, other, by_router))
        });
        for (other, _) in switches {
            let away = self.rack_of(other) != rack;
            for (port, speed, shape) in self.free_ports(registry, other) {
                far.push((away, End::Net { gear: other, port }, speed, shape));
            }
        }

        let mut cables: Vec<(i64, &Id, Medium)> = registry
            .cable
            .iter()
            .filter(|(_, c)| LinkClass::of(c.spec.item.medium) == LinkClass::Data)
            .filter(|(_, c)| matches!(c.spec.item.medium, Medium::Copper | Medium::Dac))
            .map(|(id, c)| (c.spec.listing.price, id, c.spec.item.medium))
            .collect();
        cables.sort_by_key(|&(price, id, _)| (price, id));

        // The best pairing first. A router's few ports are kept for switches;
        // then nearest, then fastest.
        let spared = |end: End| {
            !switch && matches!(end, End::Net { gear, .. } if self.is_router(registry, gear))
        };
        let mut pairs: Vec<(bool, bool, std::cmp::Reverse<u32>, usize, usize)> = Vec::new();
        for (i, &(_, speed, _)) in own.iter().enumerate() {
            for (j, &(away, end, other, _)) in far.iter().enumerate() {
                let speed = std::cmp::Reverse(speed.min(other));
                pairs.push((spared(end), away, speed, i, j));
            }
        }
        pairs.sort_unstable();
        for (_, _, _, i, j) in pairs {
            let (port, _, near_shape) = own[i];
            let (_, end, _, far_shape) = far[j];
            for &(_, cable, medium) in &cables {
                let mut spec = LinkSpec::new(End::Net { gear: id, port }, end, cable.clone());
                if medium == Medium::Copper {
                    // A copper module for each end that is a cage.
                    for shape in [near_shape, far_shape] {
                        if shape != PortType::Rj45 {
                            spec.modules.extend(self.copper_module(registry, shape));
                        }
                    }
                }
                if self.draft(registry, campus, &spec).is_ok() {
                    return Some(spec);
                }
            }
        }
        None
    }

    /// The first free port of each speed and shape, which stand for the rest.
    pub(crate) fn free_ports(&self, registry: &Registry, gear: u32) -> Vec<(u16, u32, PortType)> {
        let Some(item) = self.item(gear) else {
            return Vec::new();
        };
        let mut found: Vec<(u16, u32, PortType)> = Vec::new();
        for (port, spec) in device_ports(registry, &item.kind).iter().enumerate() {
            let end = End::Net {
                gear,
                port: port as u16,
            };
            let seen = found
                .iter()
                .any(|&(_, speed, shape)| speed == spec.speed_mbps && shape == spec.port);
            // A port for the management controller carries nothing else.
            if !seen && !spec.management && self.port_free(end) {
                found.push((port as u16, spec.speed_mbps, spec.port));
            }
        }
        found
    }

    fn copper_module(&self, registry: &Registry, cage: PortType) -> Option<Id> {
        registry
            .transceiver
            .iter()
            .filter(|(_, t)| {
                t.spec.item.fiber == Medium::Copper && super::cage_fits(t.spec.item.port, cage)
            })
            .min_by_key(|(id, t)| (t.spec.listing.price, (*id).clone()))
            .map(|(id, _)| id.clone())
    }
}
