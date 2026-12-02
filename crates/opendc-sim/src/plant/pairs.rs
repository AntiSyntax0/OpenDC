//! Pairs of switches and of routers, the router that a network goes out by,
//! and the internet lines that a router shares its traffic over.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::MAKERS_TAKEOVER_MINUTES;

use super::trees::Edge;
use super::{End, Kind, Link, Network, Plant};
use crate::campus::Campus;
use crate::{CommandError as E, Complexity};

/// A line in: its speed, the router or switch on it, the cable, and nothing
/// before it.
type Line = (u32, u32, u32, Option<u32>);

impl Plant {
    /// Whether a switch or router can be one of a pair: every router, the
    /// switch models made for it, and modular switches by their system.
    pub fn can_pair(&self, registry: &Registry, id: u32) -> bool {
        let Some(item) = self.item(id) else {
            return false;
        };
        let Some(spec) = self.switch_spec(registry, id) else {
            return false;
        };
        if spec.routing.is_some() {
            return true;
        }
        match item.kind {
            Kind::Chassis(_) => item
                .net_os
                .as_ref()
                .and_then(|os| registry.net_os.get(os))
                .is_some_and(|os| os.spec.pairing),
            _ => spec.pairing,
        }
    }

    /// The other of a pair, where both can still be one.
    pub fn partner(&self, registry: &Registry, id: u32) -> Option<u32> {
        let other = self.item(id)?.paired?;
        let back = self.item(other)?.paired == Some(id);
        (back && self.can_pair(registry, id) && self.can_pair(registry, other)).then_some(other)
    }

    /// What two devices must have in common to be a pair.
    fn pair_model(&self, id: u32) -> Option<(bool, &opendc_data::Id)> {
        let item = self.item(id)?;
        Some((matches!(item.kind, Kind::Chassis(_)), item.kind.part()?))
    }

    /// Whether a cable is asked for or in between two devices.
    fn cabled(&self, a: u32, b: u32) -> bool {
        self.links().any(|(_, l)| {
            let ends = (l.a.gear(), l.b.gear());
            ends == (Some(a), Some(b)) || ends == (Some(b), Some(a))
        })
    }

    /// Whether two devices could be paired.
    pub fn check_pair(&self, registry: &Registry, a: u32, b: u32) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        require(a != b, E::PairUnfit)?;
        for id in [a, b] {
            let item = self.item(id).ok_or(E::NoSuchGear)?;
            require(item.paired.is_none(), E::AlreadyPaired)?;
            require(item.kind.is_switch(), E::PairUnfit)?;
        }
        let routers = (self.is_router(registry, a), self.is_router(registry, b));
        match routers {
            (true, true) => Ok(()),
            (false, false) => {
                let model = self.pair_model(a);
                require(model.is_some() && model == self.pair_model(b), E::PairUnfit)?;
                require(self.cabled(a, b), E::PairUnfit)?;
                require(
                    self.can_pair(registry, a) && self.can_pair(registry, b),
                    E::CannotPair,
                )
            }
            _ => Err(E::PairUnfit),
        }
    }

    pub(crate) fn pair_devices(&mut self, registry: &Registry, a: u32, b: u32) -> Result<(), E> {
        self.check_pair(registry, a, b)?;
        for (id, other) in [(a, b), (b, a)] {
            if let Some(item) = self.gear.get_mut(&id) {
                item.paired = Some(other);
            }
        }
        Ok(())
    }

    pub(crate) fn unpair_device(&mut self, gear: u32) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        let item = self.item(gear).ok_or(E::NoSuchGear)?;
        require(item.paired.is_some(), E::NothingToDo)?;
        self.part_pair(gear);
        Ok(())
    }

    /// Ends whatever pair a device is in, as when it is taken away.
    pub(super) fn part_pair(&mut self, gear: u32) {
        for (id, item) in &mut self.gear {
            if *id == gear || item.paired == Some(gear) {
                item.paired = None;
            }
        }
    }

    /// The pairs of switches that are working as one, which takes both
    /// passing traffic and a working cable between them: each switch of one
    /// and the lower number of its pair.
    pub(super) fn pair_nodes(
        &self,
        registry: &Registry,
        campus: &Campus,
        edges: &[Edge],
    ) -> BTreeMap<u32, u32> {
        let mut nodes = BTreeMap::new();
        if self.net_level != Complexity::Expert {
            return nodes;
        }
        for edge in edges {
            if self.partner(registry, edge.a) == Some(edge.b)
                && !self.is_router(registry, edge.a)
                && [edge.a, edge.b]
                    .iter()
                    .all(|&g| self.passes(registry, campus, g))
            {
                let lower = edge.a.min(edge.b);
                nodes.insert(edge.a, lower);
                nodes.insert(edge.b, lower);
            }
        }
        nodes
    }

    /// The two ends of a cable as aggregation groups count them: the two
    /// switches of a pair are one end, except for the cables between them.
    pub fn group_ends(&self, registry: &Registry, link: &Link) -> Option<(u32, u32)> {
        let (End::Net { gear: a, .. }, End::Net { gear: b, .. }) = (link.a, link.b) else {
            return None;
        };
        let end = |g: u32| match self.partner(registry, g) {
            Some(other) if !self.is_router(registry, g) => g.min(other),
            _ => g,
        };
        let (x, y) = match (end(a), end(b)) {
            (x, y) if x == y => (a, b),
            ends => ends,
        };
        Some((x.min(y), x.max(y)))
    }

    /// At the expert level, the switches of a network go out by one router
    /// and the one paired with it. Gives the ways to any other router, by
    /// their place among `edges`, and that router.
    pub(super) fn unpaired_ways(&self, registry: &Registry, edges: &[Edge]) -> Vec<(usize, u32)> {
        // Which switches are joined, by cables that are asked for or in.
        let bridge = |g: u32| self.spanning_tree(registry, g).is_some();
        let routers: BTreeSet<u32> = self
            .gear()
            .filter(|&(id, g)| g.installed && self.is_router(registry, id))
            .map(|(id, _)| id)
            .collect();
        if routers.len() < 2 {
            return Vec::new();
        }
        let mut beside: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut with_line = BTreeSet::new();
        for (_, link) in self.links().filter(|(_, l)| l.installed) {
            match (link.a, link.b) {
                (End::Net { gear: a, .. }, End::Net { gear: b, .. }) => {
                    beside.entry(a).or_default().push(b);
                    beside.entry(b).or_default().push(a);
                }
                (End::Net { gear, .. }, End::Uplink { .. }) => {
                    with_line.insert(gear);
                }
                _ => {}
            }
        }
        // For each switch, the routers its network may go out by.
        let mut allowed: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for &start in beside.keys() {
            if !bridge(start) || allowed.contains_key(&start) {
                continue;
            }
            let mut joined = BTreeSet::from([start]);
            let mut next = vec![start];
            let mut near = BTreeSet::new();
            while let Some(at) = next.pop() {
                for &far in beside.get(&at).map_or(&[][..], Vec::as_slice) {
                    if routers.contains(&far) {
                        near.insert(far);
                    } else if bridge(far) && joined.insert(far) {
                        next.push(far);
                    }
                }
            }
            // The first of them with a line is the one in use.
            let first = near.iter().copied().find(|r| with_line.contains(r));
            let used: BTreeSet<u32> = first
                .into_iter()
                .chain(first.and_then(|r| self.partner(registry, r)))
                .collect();
            for switch in joined {
                allowed.insert(switch, used.clone());
            }
        }
        edges
            .iter()
            .enumerate()
            .filter_map(|(i, edge)| {
                [(edge.a, edge.b), (edge.b, edge.a)]
                    .into_iter()
                    .find_map(|(switch, router)| {
                        let used = allowed.get(&switch)?;
                        let shut = routers.contains(&router)
                            && !used.is_empty()
                            && !used.contains(&router)
                            && !self.loops_excused(router);
                        shut.then_some((i, router))
                    })
            })
            .collect()
    }

    /// How long a router takes to take over, by its system.
    pub fn takeover_minutes(&self, registry: &Registry, router: u32) -> u8 {
        self.item(router)
            .and_then(|g| g.net_os.as_ref())
            .and_then(|os| registry.net_os.get(os))
            .map_or(MAKERS_TAKEOVER_MINUTES, |os| os.spec.takeover_minutes)
    }

    /// The first router on the way out from a switch.
    fn gateway_of(&self, registry: &Registry, network: &Network, switch: u32) -> Option<u32> {
        let mut at = switch;
        for _ in 0..64 {
            let next = network.toward.get(&at)?.1?;
            if self.is_router(registry, next) {
                return Some(next);
            }
            at = next;
        }
        None
    }

    /// One minute, with how the network now stands: switches whose router has
    /// failed take a while to find their way by another.
    pub(super) fn step_gateways(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        network: &Network,
        running: &dyn Fn(u32) -> bool,
        switches: &[u32],
    ) {
        for &id in switches {
            let Some(router) = self.gateway_of(registry, network, id) else {
                continue;
            };
            let Some(old) = self.gateways.insert(id, router) else {
                continue;
            };
            // It has failed if it is still where it was and does not work.
            let failed = old != router
                && self.item(old).is_some_and(|g| g.installed)
                && !(running(old) && self.passes(registry, campus, old));
            if failed {
                let minutes = self.takeover_minutes(registry, router);
                if let Some(gear) = self.gear.get_mut(&id) {
                    // The rest of this minute does not count.
                    gear.takeover = minutes.saturating_add(1);
                }
            }
        }
    }

    /// Whether a device takes another internet line.
    pub(super) fn takes_a_line(&self, registry: &Registry, gear: u32) -> bool {
        let Some(spec) = self.switch_spec(registry, gear) else {
            return true;
        };
        if spec.routing.is_none() || self.loops_excused(gear) {
            return true;
        }
        let has = self
            .links()
            .filter(|(_, l)| {
                matches!(
                    (l.a, l.b),
                    (End::Net { gear: g, .. }, End::Uplink { .. }) if g == gear
                )
            })
            .count();
        has < usize::from(spec.line_limit())
    }

    /// A router with several lines uses them together: its way out is as fast
    /// as all of them, by way of the widest, and each carries its part.
    pub(super) fn share_lines(
        &self,
        registry: &Registry,
        campus: &Campus,
        network: &mut Network,
        lines: Vec<Line>,
    ) -> Vec<Line> {
        let mut by_router: BTreeMap<u32, Vec<Line>> = BTreeMap::new();
        let mut rest = Vec::new();
        for line in lines {
            if self.is_router(registry, line.1) {
                by_router.entry(line.1).or_default().push(line);
            } else {
                rest.push(line);
            }
        }
        for (router, own) in by_router {
            if own.len() < 2 {
                rest.extend(own);
                continue;
            }
            // Cables to one connection share its plan.
            let hookup = |cable: u32| match self.link(cable).map(|l| l.b) {
                Some(End::Uplink { hookup, .. }) => hookup,
                _ => 0,
            };
            let mut ports: BTreeMap<u32, u64> = BTreeMap::new();
            for &(_, _, cable, _) in &own {
                let speed = network.links.get(&cable).copied().unwrap_or(0);
                *ports.entry(hookup(cable)).or_default() += u64::from(speed);
            }
            let mut share = Vec::new();
            let mut total = 0u32;
            for &(_, _, cable, _) in &own {
                let speed = u64::from(network.links.get(&cable).copied().unwrap_or(0));
                let together = ports[&hookup(cable)].max(1);
                let plan = campus
                    .hookup(hookup(cable))
                    .and_then(|h| h.active.as_ref())
                    .map_or(0, |s| u64::from(s.capacity));
                let part = speed * together.min(plan) / together;
                let part = u32::try_from(part).unwrap_or(u32::MAX).max(1);
                total = total.saturating_add(part);
                share.push((cable, part));
            }
            let widest = own.iter().max().map_or(0, |l| l.2);
            network.shares.push(share);
            rest.push((total, router, widest, None));
        }
        rest
    }
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}
