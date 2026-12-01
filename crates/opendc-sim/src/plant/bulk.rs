//! Cabling many things at once: what the picked equipment is short of, what
//! could meet each need and what the game would suggest. These only work out
//! what to ask for. Nothing changes until the player's command does it.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::{Medium, PortType};
use opendc_data::{Date, Id, Registry};

use super::{
    CableChange, End, Kind, Link, LinkClass, LinkSpec, Place, Plant, cage_fits, device_inlets,
    device_outlets, device_ports,
};
use crate::campus::Campus;
use crate::{Command, CommandError as E};

/// One cable that something picked is short of. Their order is the order in
/// which they are planned: circuits first, so that the strips have their
/// sides, then switches, so that servers have a way out to be linked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Need {
    /// A circuit from a panel to a power strip.
    Feed { pdu: u32 },
    /// A cord for one power socket.
    Cord { gear: u32, inlet: u8 },
    /// A switch's way out: to a provider or to another switch.
    Uplink { switch: u32 },
    /// A network cable for a server or a client's machine.
    Network { gear: u32 },
}

impl Need {
    /// The equipment that is short of the cable.
    pub fn gear(self) -> u32 {
        match self {
            Self::Feed { pdu } => pdu,
            Self::Cord { gear, .. } | Self::Network { gear } => gear,
            Self::Uplink { switch } => switch,
        }
    }

    pub fn is_power(self) -> bool {
        matches!(self, Self::Feed { .. } | Self::Cord { .. })
    }
}

/// What the player has asked to have cabled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BulkRequest {
    pub gear: BTreeSet<u32>,
    pub power: bool,
    pub network: bool,
    /// The switches to link to. None picked means any.
    pub switches: BTreeSet<u32>,
    /// The strips to plug into. Where none picked is in a rack, any there.
    pub strips: BTreeSet<u32>,
    /// Whether cords and network cables that are there already are planned
    /// afresh. Circuits, switches' ways out and devices with several network
    /// cables are left alone.
    pub redo: bool,
}

/// What the player has decided about one need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    LeaveOut,
    Run(LinkSpec),
}

/// A need and how it would be met.
#[derive(Clone, Debug)]
pub struct BulkRow {
    pub need: Need,
    /// The cable that would be run, with its length and way.
    pub cable: Option<(LinkSpec, Link)>,
    pub left_out: bool,
    /// Why a cable the player chose cannot be run.
    pub problem: Option<E>,
}

/// How loaded a strip would be with everything planned on it flat out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripLoad {
    pub pdu: u32,
    /// The side it is on, counted from zero: panels in the order they came.
    pub side: Option<u8>,
    /// With every supply sharing its device's load.
    pub watts: u32,
}

/// A plan for many cables.
#[derive(Clone, Debug, Default)]
pub struct BulkPlan {
    pub rows: Vec<BulkRow>,
    /// The cables that come out, by the need whose planned cable takes over
    /// from each. Each stays in until the technician changes over.
    pub replaces: BTreeMap<Need, u32>,
    /// The strips in the racks concerned.
    pub strips: Vec<StripLoad>,
}

impl BulkPlan {
    /// The command that carries the plan out, if there is anything to do.
    pub fn command(&self) -> Option<Command> {
        let links = self.specs();
        if links.is_empty() {
            return None;
        }
        if self.replaces.is_empty() {
            return Some(Command::Connect { links });
        }
        let changes = self
            .rows
            .iter()
            .filter(|r| !r.left_out)
            .filter_map(|r| {
                r.cable.as_ref().map(|(spec, _)| CableChange {
                    link: spec.clone(),
                    replaces: self.replaces.get(&r.need).copied(),
                })
            })
            .collect();
        Some(Command::Recable { changes })
    }

    /// The cables to ask for, in an order they can be run in.
    pub fn specs(&self) -> Vec<LinkSpec> {
        self.rows
            .iter()
            .filter(|r| !r.left_out)
            .filter_map(|r| r.cable.as_ref().map(|c| c.0.clone()))
            .collect()
    }
}

impl Plant {
    /// The most a device may draw, in watts.
    pub fn most_watts(&self, registry: &Registry, id: u32) -> u32 {
        match self.item(id).map(|g| &g.kind) {
            Some(Kind::Server { max_w, .. }) => *max_w,
            Some(Kind::Client(theirs)) => theirs.watts,
            Some(Kind::Switch(part)) => registry
                .switch
                .get(part)
                .map_or(0, |s| u32::from(s.spec.item.max_w)),
            _ => 0,
        }
    }

    /// The panel that feeds a strip.
    fn panel_of(&self, pdu: u32) -> Option<u32> {
        match self.link_at(End::Input { pdu })?.1.a {
            End::Breaker { panel, .. } => Some(panel),
            _ => None,
        }
    }

    /// The panels that are up, in the order they came: sides A, B and so on.
    fn sides(&self) -> Vec<u32> {
        self.gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Panel(_)) && g.place != Place::Store)
            .map(|(id, _)| id)
            .collect()
    }

    /// Which side a strip is on, counted from zero.
    pub fn side_of(&self, pdu: u32) -> Option<u8> {
        let panel = self.panel_of(pdu)?;
        self.sides()
            .iter()
            .position(|&p| p == panel)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// What the picked equipment is short of, in the order it is planned.
    pub fn bulk_needs(&self, registry: &Registry, request: &BulkRequest) -> Vec<Need> {
        let mut needs = Vec::new();
        for &id in &request.gear {
            let Some(gear) = self.item(id).filter(|g| g.place != Place::Store) else {
                continue;
            };
            if matches!(gear.kind, Kind::Pdu(_)) {
                if request.power && self.link_at(End::Input { pdu: id }).is_none() {
                    needs.push(Need::Feed { pdu: id });
                }
                continue;
            }
            if !gear.kind.is_device() {
                continue;
            }
            if request.power {
                for inlet in 0..device_inlets(registry, &gear.kind).len() {
                    let inlet = inlet as u8;
                    if self.port_free(End::Inlet { gear: id, inlet }) {
                        needs.push(Need::Cord { gear: id, inlet });
                    }
                }
            }
            if request.network && self.needs_network(registry, id) {
                needs.push(if matches!(gear.kind, Kind::Switch(_)) {
                    Need::Uplink { switch: id }
                } else {
                    Need::Network { gear: id }
                });
            }
        }
        needs.sort_unstable();
        needs
    }

    /// Whether a server, switch or client's machine has no network cable that
    /// leads anywhere it needs to.
    pub fn needs_network_cable(&self, registry: &Registry, id: u32) -> bool {
        self.needs_network(registry, id)
    }

    /// The cables that redoing would pull, by the need each one meets now.
    fn redoable(&self, request: &BulkRequest) -> BTreeMap<Need, u32> {
        let mut found = BTreeMap::new();
        if !request.redo {
            return found;
        }
        for &gear in &request.gear {
            let Some(item) = self.item(gear).filter(|g| g.kind.is_device()) else {
                continue;
            };
            if request.power {
                for (id, link) in self.links() {
                    if let End::Inlet { gear: at, inlet } = link.b
                        && at == gear
                        && self.being_replaced_by(id).is_none()
                        && self.staged_at(link.b).is_none()
                    {
                        found.insert(Need::Cord { gear, inlet }, id);
                    }
                }
            }
            if request.network && !matches!(item.kind, Kind::Switch(_)) {
                let mut cables = self.links().filter(|(_, l)| {
                    [l.a, l.b]
                        .iter()
                        .any(|e| matches!(e, End::Net { gear: at, .. } if *at == gear))
                });
                if let (Some((id, _)), None) = (cables.next(), cables.next())
                    && self.being_replaced_by(id).is_none()
                {
                    found.insert(Need::Network { gear }, id);
                }
            }
        }
        found
    }

    /// Whether a cable is already as asked for.
    fn is_run_as(&self, cable: u32, spec: &LinkSpec) -> bool {
        self.link(cable).is_some_and(|l| {
            let same_way = l.a == spec.a && l.b == spec.b && l.modules == spec.modules;
            let turned =
                l.a == spec.b && l.b == spec.a && l.modules.iter().rev().eq(spec.modules.iter());
            (same_way || turned) && l.cable == spec.cable && l.breaker == spec.breaker
        })
    }

    /// A copy of the plant with some cables gone.
    fn without(&self, cables: impl IntoIterator<Item = u32>) -> Self {
        let mut trial = self.clone();
        for id in cables {
            trial.links.remove(&id);
        }
        trial
    }

    /// The cables for everything picked: those the player has chosen, and for
    /// the rest what the game suggests, if `suggest`. Where it does not, they
    /// are left for the player to choose.
    pub fn plan_bulk(
        &self,
        registry: &Registry,
        campus: &Campus,
        date: Date,
        request: &BulkRequest,
        choices: &BTreeMap<Need, Choice>,
        suggest: bool,
    ) -> BulkPlan {
        let mut pull = self.redoable(request);
        // A cable only comes out when there is another to take its place.
        pull.retain(|need, _| match choices.get(need) {
            Some(Choice::LeaveOut) => false,
            Some(Choice::Run(_)) => true,
            None => suggest,
        });
        let redoable = self.redoable(request);
        // Choosing the cable that is there already changes nothing.
        let mut asked = choices.clone();
        for (need, &cable) in &redoable {
            if let Some(Choice::Run(spec)) = choices.get(need)
                && self.is_run_as(cable, spec)
            {
                asked.remove(need);
                pull.remove(need);
            }
        }
        loop {
            let base = self.without(pull.values().copied());
            let mut plan = base.plan_rows(registry, campus, date, request, &asked, suggest);
            let before = pull.len();
            // Nor does a suggestion to run it again as it is.
            pull.retain(|need, &mut cable| {
                plan.rows.iter().any(|r| {
                    r.need == *need
                        && !r.left_out
                        && r.cable
                            .as_ref()
                            .is_some_and(|(spec, _)| !self.is_run_as(cable, spec))
                })
            });
            if pull.len() != before {
                continue;
            }
            // Those that stay can still be chosen again.
            for need in redoable.keys() {
                if plan.rows.iter().all(|r| r.need != *need) {
                    let choice = choices.get(need);
                    plan.rows.push(BulkRow {
                        need: *need,
                        cable: None,
                        left_out: choice == Some(&Choice::LeaveOut),
                        problem: None,
                    });
                }
            }
            plan.rows.sort_by_key(|r| r.need);
            plan.replaces = pull;
            return plan;
        }
    }

    fn plan_rows(
        &self,
        registry: &Registry,
        campus: &Campus,
        date: Date,
        request: &BulkRequest,
        choices: &BTreeMap<Need, Choice>,
        suggest: bool,
    ) -> BulkPlan {
        let needs = self.bulk_needs(registry, request);
        let mut trial = self.clone();
        let mut rows: Vec<BulkRow> = needs
            .iter()
            .map(|&need| BulkRow {
                need,
                cable: None,
                left_out: choices.get(&need) == Some(&Choice::LeaveOut),
                problem: None,
            })
            .collect();
        // What the player chose is placed first, so that suggestions go
        // around it.
        for row in &mut rows {
            if let Some(Choice::Run(spec)) = choices.get(&row.need) {
                match trial.try_run(registry, campus, spec) {
                    Ok(link) => row.cable = Some((spec.clone(), link)),
                    Err(error) => row.problem = Some(error),
                }
            }
        }
        if suggest {
            for row in &mut rows {
                if choices.contains_key(&row.need) {
                    continue;
                }
                let spec = match row.need {
                    Need::Feed { pdu } => trial.suggest_feed(registry, campus, pdu, date),
                    Need::Cord { gear, inlet } => {
                        trial.suggest_cord(registry, campus, request, gear, inlet)
                    }
                    Need::Uplink { switch: gear } | Need::Network { gear } => {
                        // A switch's own way out is not held to the choice of
                        // switches for the servers.
                        let allowed = match row.need {
                            Need::Network { .. } => request.switches.clone(),
                            _ => BTreeSet::new(),
                        };
                        // Linking another switch may have given this one its
                        // way out already.
                        if !trial.needs_network(registry, gear) {
                            None
                        } else {
                            trial.plan_network_to(registry, campus, gear, &allowed)
                        }
                    }
                };
                if let Some(spec) = spec
                    && let Ok(link) = trial.try_run(registry, campus, &spec)
                {
                    row.cable = Some((spec, link));
                }
            }
        }
        let strips = trial.strip_loads(registry, request);
        BulkPlan {
            rows,
            replaces: BTreeMap::new(),
            strips,
        }
    }

    /// Adds a cable to a trial copy of the plant.
    fn try_run(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        spec: &LinkSpec,
    ) -> Result<Link, E> {
        let link = self.draft(registry, campus, spec)?;
        let id = self.next_number();
        self.links.insert(id, link.clone());
        Ok(link)
    }

    /// A circuit for a strip, on the side that feeds the fewest strips of its
    /// rack, and then on the emptiest panel.
    fn suggest_feed(
        &self,
        registry: &Registry,
        campus: &Campus,
        pdu: u32,
        date: Date,
    ) -> Option<LinkSpec> {
        let rack = self.rack_of(pdu);
        let mut panels: Vec<(usize, usize, u32)> = self
            .sides()
            .into_iter()
            .map(|panel| {
                let neighbours = self
                    .gear()
                    .filter(|&(other, _)| {
                        self.rack_of(other) == rack && self.panel_of(other) == Some(panel)
                    })
                    .count();
                (neighbours, self.pole_spaces(registry, panel).len(), panel)
            })
            .collect();
        panels.sort_unstable();
        let panels: Vec<u32> = panels.into_iter().map(|p| p.2).collect();
        self.circuit_on(registry, campus, pdu, date, &panels)
    }

    /// The power each outlet in use would carry with everything flat out, by
    /// strip and phase.
    fn planned_watts(&self, registry: &Registry) -> BTreeMap<u32, [u32; 3]> {
        let mut loads: BTreeMap<u32, [u32; 3]> = BTreeMap::new();
        let mut outlets: BTreeMap<u32, Vec<super::Outlet>> = BTreeMap::new();
        for link in self.cables_to_be() {
            let (End::Outlet { pdu, outlet }, End::Inlet { gear, .. }) = (link.a, link.b) else {
                continue;
            };
            let Some(Kind::Pdu(part)) = self.item(pdu).map(|g| &g.kind) else {
                continue;
            };
            let phase = outlets
                .entry(pdu)
                .or_insert_with(|| device_outlets(registry, self.region(), part))
                .get(usize::from(outlet))
                .map_or(0, |o| usize::from(o.phase));
            let supplies = self
                .item(gear)
                .map_or(1, |g| device_inlets(registry, &g.kind).len().max(1));
            loads.entry(pdu).or_default()[phase] +=
                self.most_watts(registry, gear) / supplies as u32;
        }
        loads
    }

    /// A cord to the best free outlet: away from the device's other supplies,
    /// first by side and then by strip, and then where there is the least
    /// load.
    fn suggest_cord(
        &self,
        registry: &Registry,
        campus: &Campus,
        request: &BulkRequest,
        gear: u32,
        inlet: u8,
    ) -> Option<LinkSpec> {
        let rack = self.rack_of(gear)?;
        let item = self.item(gear)?;
        let sockets = device_inlets(registry, &item.kind);
        let socket = *sockets.get(usize::from(inlet))?;
        let cord = cord_for(registry, socket.inlet)?;
        let mut strips: Vec<(u32, &Id)> = self
            .mounted(rack)
            .filter_map(|(id, g)| match &g.kind {
                Kind::Pdu(part) => Some((id, part)),
                _ => None,
            })
            .collect();
        if strips.iter().any(|(id, _)| request.strips.contains(id)) {
            strips.retain(|(id, _)| request.strips.contains(id));
        }
        // Where the other supplies already draw from.
        let siblings: Vec<u32> = (0..sockets.len())
            .filter_map(|other| {
                let end = End::Inlet {
                    gear,
                    inlet: other as u8,
                };
                self.link_at(end)?.1.a.gear()
            })
            .collect();
        let sibling_sides: Vec<Option<u8>> = siblings.iter().map(|&s| self.side_of(s)).collect();
        let sides = self.sides().len().max(1);
        let loads = self.planned_watts(registry);
        let mut candidates = Vec::new();
        for (pdu, part) in strips {
            let side = self.side_of(pdu);
            let same_side = side.is_some() && sibling_sides.contains(&side);
            let same_strip = siblings.contains(&pdu);
            // The first supply goes to side A and the second to side B, where
            // there is nothing else to tell them apart.
            let out_of_turn =
                sockets.len() > 1 && side.map(usize::from) != Some(usize::from(inlet) % sides);
            let load = loads.get(&pdu).copied().unwrap_or_default();
            let amps = registry
                .pdu
                .get(part)
                .map_or(1, |p| u64::from(p.spec.item.amps).max(1));
            let poles = registry.pdu.get(part).map_or(1, |p| p.spec.item.poles);
            // Watts for each amp of rating, so a bigger strip takes more.
            let filled = u64::from(load.iter().sum::<u32>()) * 1000
                / (amps * u64::from(if poles == 3 { 3u8 } else { 1 }));
            for (number, outlet) in device_outlets(registry, self.region(), part)
                .into_iter()
                .enumerate()
            {
                let key = (
                    same_side,
                    same_strip,
                    side.is_none(),
                    out_of_turn,
                    filled,
                    pdu,
                    load[usize::from(outlet.phase)],
                    number as u16,
                );
                candidates.push(key);
            }
        }
        candidates.sort_unstable();
        candidates.into_iter().find_map(|key| {
            let (pdu, outlet) = (key.5, key.7);
            let spec = LinkSpec::new(
                End::Outlet { pdu, outlet },
                End::Inlet { gear, inlet },
                cord.clone(),
            );
            self.draft(registry, campus, &spec).ok().map(|_| spec)
        })
    }

    fn strip_loads(&self, registry: &Registry, request: &BulkRequest) -> Vec<StripLoad> {
        let racks: BTreeSet<u32> = request
            .gear
            .iter()
            .filter_map(|&id| self.rack_of(id))
            .collect();
        let loads = self.planned_watts(registry);
        racks
            .into_iter()
            .flat_map(|rack| {
                let mut strips: Vec<u32> = self
                    .mounted(rack)
                    .filter(|(_, g)| matches!(g.kind, Kind::Pdu(_)))
                    .map(|(id, _)| id)
                    .collect();
                strips.sort_unstable();
                strips
            })
            .map(|pdu| StripLoad {
                pdu,
                side: self.side_of(pdu),
                watts: loads.get(&pdu).map_or(0, |p| p.iter().sum()),
            })
            .collect()
    }

    /// The plant as a plan would leave it, but for one need.
    fn as_planned(
        &self,
        registry: &Registry,
        campus: &Campus,
        request: &BulkRequest,
        plan: &BulkPlan,
        need: Need,
    ) -> Self {
        let own = self.redoable(request).get(&need).copied();
        let mut trial = self.without(plan.replaces.values().copied().chain(own));
        for row in plan.rows.iter().filter(|r| r.need != need && !r.left_out) {
            if let Some((spec, _)) = &row.cable {
                let _ = trial.try_run(registry, campus, spec);
            }
        }
        trial
    }

    /// Every other far end that a need could go to, given the rest of a
    /// plan: for each, the first cable that can be run there.
    pub fn bulk_targets(
        &self,
        registry: &Registry,
        campus: &Campus,
        date: Date,
        request: &BulkRequest,
        plan: &BulkPlan,
        need: Need,
    ) -> Vec<LinkSpec> {
        let trial = self.as_planned(registry, campus, request, plan, need);
        match need {
            Need::Feed { pdu } => trial.feed_targets(registry, campus, date, pdu),
            Need::Cord { gear, inlet } => trial.cord_targets(registry, campus, gear, inlet),
            Need::Uplink { switch: gear } | Need::Network { gear } => {
                trial.network_targets(registry, campus, gear)
            }
        }
    }

    fn cord_targets(
        &self,
        registry: &Registry,
        campus: &Campus,
        gear: u32,
        inlet: u8,
    ) -> Vec<LinkSpec> {
        let Some(rack) = self.rack_of(gear) else {
            return Vec::new();
        };
        let cord = self.item(gear).and_then(|g| {
            let socket = device_inlets(registry, &g.kind)
                .get(usize::from(inlet))
                .copied()?;
            cord_for(registry, socket.inlet)
        });
        let Some(cord) = cord else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (pdu, item) in self.mounted(rack) {
            let Kind::Pdu(part) = &item.kind else {
                continue;
            };
            for outlet in 0..device_outlets(registry, self.region(), part).len() {
                let outlet = outlet as u16;
                let spec = LinkSpec::new(
                    End::Outlet { pdu, outlet },
                    End::Inlet { gear, inlet },
                    cord.clone(),
                );
                if self.draft(registry, campus, &spec).is_ok() {
                    found.push(spec);
                }
            }
        }
        found
    }

    /// Every free place on every panel, each with the largest breaker that
    /// fits there. [`Plant::bulk_ways`] gives the other breakers.
    fn feed_targets(
        &self,
        registry: &Registry,
        campus: &Campus,
        date: Date,
        pdu: u32,
    ) -> Vec<LinkSpec> {
        let mut found = Vec::new();
        for panel in self.sides() {
            let Some(Kind::Panel(part)) = self.item(panel).map(|g| &g.kind) else {
                continue;
            };
            let slots = registry.panel.get(part).map_or(0, |p| p.spec.item.slots);
            for slot in 0..slots {
                let first =
                    self.breakers_for(registry, pdu, date)
                        .into_iter()
                        .find_map(|breaker| {
                            let spec = feed_spec(registry, panel, slot, pdu, breaker)?;
                            self.draft(registry, campus, &spec).is_ok().then_some(spec)
                        });
                found.extend(first);
            }
        }
        found
    }

    /// Every free port that a cable could go to. Ports of one shape and
    /// speed on a device all take the same cable.
    fn network_targets(&self, registry: &Registry, campus: &Campus, gear: u32) -> Vec<LinkSpec> {
        let Some(item) = self.item(gear) else {
            return Vec::new();
        };
        let own = self.free_ports(registry, gear);
        let mut far: Vec<(u32, PortType, u32, Vec<End>)> = Vec::new();
        let mut add = |owner: u32, shape: PortType, speed: u32, end: End| {
            let same = far
                .iter_mut()
                .find(|f| f.0 == owner && f.1 == shape && f.2 == speed);
            match same {
                Some(group) => group.3.push(end),
                None => far.push((owner, shape, speed, vec![end])),
            }
        };
        let router = self.is_router(registry, gear);
        let behind = self.behind_a_router(registry, gear);
        if matches!(item.kind, Kind::Switch(_)) && !behind {
            for (hookup, _) in campus.hookups() {
                let Some((count, port)) = campus.handoff(registry, hookup) else {
                    continue;
                };
                for number in 0..count {
                    let end = End::Uplink {
                        hookup,
                        port: number,
                    };
                    if self.port_free(end) {
                        // Internet lines are told apart from equipment.
                        add(u32::MAX - hookup, port.port, port.speed_mbps, end);
                    }
                }
            }
        }
        // What needs a router goes to switches that have a way through one,
        // once any has.
        let routed: BTreeSet<u32> = if self.needs_router(gear) {
            self.gear()
                .filter(|(id, g)| {
                    matches!(g.kind, Kind::Switch(_)) && self.reaches_provider(registry, *id, true)
                })
                .map(|(id, _)| id)
                .collect()
        } else {
            BTreeSet::new()
        };
        for (other, g) in self.gear() {
            if other == gear
                || router
                || !matches!(g.kind, Kind::Switch(_))
                || g.place == Place::Store
                || (!routed.is_empty() && !routed.contains(&other))
            {
                continue;
            }
            for (port, spec) in device_ports(registry, &g.kind).iter().enumerate() {
                let end = End::Net {
                    gear: other,
                    port: port as u16,
                };
                if self.port_free(end) {
                    add(other, spec.port, spec.speed_mbps, end);
                }
            }
        }
        let mut found = Vec::new();
        for (.., ends) in far {
            let first = ends[0];
            // The first of this device's ports that can be joined to them.
            let way = own.iter().find_map(|&(port, ..)| {
                self.bulk_ways(registry, campus, End::Net { gear, port }, first)
                    .into_iter()
                    .next()
            });
            let Some(way) = way else { continue };
            found.extend(ends.into_iter().map(|end| {
                let mut spec = way.clone();
                if spec.a == first {
                    spec.a = end;
                } else {
                    spec.b = end;
                }
                spec
            }));
        }
        found
    }

    /// For changing many cables to another sort between the same two ends:
    /// for each, what would be run, if that sort can be. They are tried in
    /// turn, so tray room runs out where it would.
    pub fn bulk_swap(
        &self,
        registry: &Registry,
        campus: &Campus,
        links: &[u32],
        cable: &Id,
    ) -> Vec<(u32, Option<LinkSpec>)> {
        let mut trial = self.clone();
        links
            .iter()
            .map(|&id| {
                if trial.being_replaced_by(id).is_some() {
                    return (id, None);
                }
                let Some(old) = trial.links.remove(&id) else {
                    return (id, None);
                };
                let found = trial
                    .bulk_ways(registry, campus, old.a, old.b)
                    .into_iter()
                    .find(|s| s.cable == *cable);
                match &found {
                    Some(spec) if *cable != old.cable => {
                        let _ = trial.try_run(registry, campus, spec);
                        (id, found)
                    }
                    // It stays as it is.
                    _ => {
                        trial.links.insert(id, old);
                        (id, None)
                    }
                }
            })
            .collect()
    }

    /// Every kind of cable that can be run between two ends, with the
    /// modules it needs: for each cable, the cheapest set for each speed.
    /// Those that need no modules come first, the cheapest first.
    pub fn bulk_ways(&self, registry: &Registry, campus: &Campus, a: End, b: End) -> Vec<LinkSpec> {
        // Whichever way round the ends are given, the modules follow them.
        let caged = |end: End| {
            self.port_at(registry, campus, end)
                .is_some_and(|p| p.port != PortType::Rj45)
        };
        let suited = |end: End, medium: Medium| -> Vec<(&Id, i64, u32)> {
            let port = self.port_at(registry, campus, end);
            registry
                .transceiver
                .iter()
                .filter(|(_, t)| {
                    t.spec.item.fiber == medium
                        && port.is_some_and(|p| cage_fits(t.spec.item.port, p.port))
                })
                .map(|(id, t)| (id, t.spec.listing.price, t.spec.item.speed_mbps))
                .collect()
        };
        let mut found: Vec<(usize, i64, Id, LinkSpec)> = Vec::new();
        for (id, entry) in &registry.cable {
            let cable = &entry.spec.item;
            if LinkClass::of(cable.medium) != LinkClass::Data {
                continue;
            }
            let ends: Vec<End> = match cable.medium {
                Medium::Multimode | Medium::Singlemode => vec![a, b],
                Medium::Copper => [a, b].into_iter().filter(|&e| caged(e)).collect(),
                _ => Vec::new(),
            };
            type Set<'a> = (Vec<&'a Id>, i64, Option<u32>);
            let mut sets: Vec<Set<'_>> = vec![(Vec::new(), 0, None)];
            for end in ends {
                let choices = suited(end, cable.medium);
                sets = sets
                    .iter()
                    .flat_map(|(set, price, speed)| {
                        choices.iter().map(move |&(module, cost, rate)| {
                            let mut set = set.clone();
                            set.push(module);
                            (set, price + cost, Some(speed.map_or(rate, |s| s.min(rate))))
                        })
                    })
                    .collect();
            }
            sets.sort_by_key(|(set, price, _)| (*price, set.clone()));
            let mut speeds = BTreeSet::new();
            for (modules, price, speed) in sets {
                let mut spec = LinkSpec::new(a, b, id.clone());
                spec.modules = modules.into_iter().cloned().collect();
                if !speeds.contains(&speed) && self.draft(registry, campus, &spec).is_ok() {
                    speeds.insert(speed);
                    let price = price + entry.spec.listing.price;
                    found.push((spec.modules.len(), price, id.clone(), spec));
                }
            }
        }
        found.sort_by(|x, y| (x.0, x.1, &x.2).cmp(&(y.0, y.1, &y.2)));
        found.into_iter().map(|f| f.3).collect()
    }

    /// The other ways to meet a need that go where `spec` goes: for a
    /// circuit, each breaker that fits, and for the network, each cable.
    #[expect(clippy::too_many_arguments, reason = "all of them differ")]
    pub fn bulk_alternatives(
        &self,
        registry: &Registry,
        campus: &Campus,
        date: Date,
        request: &BulkRequest,
        plan: &BulkPlan,
        need: Need,
        spec: &LinkSpec,
    ) -> Vec<LinkSpec> {
        let trial = self.as_planned(registry, campus, request, plan, need);
        match need {
            Need::Feed { pdu } => {
                let End::Breaker { panel, slot } = spec.a else {
                    return Vec::new();
                };
                trial
                    .breakers_for(registry, pdu, date)
                    .into_iter()
                    .filter_map(|b| feed_spec(registry, panel, slot, pdu, b))
                    .filter(|s| trial.draft(registry, campus, s).is_ok())
                    .collect()
            }
            Need::Cord { .. } => vec![spec.clone()],
            Need::Uplink { .. } | Need::Network { .. } => {
                trial.bulk_ways(registry, campus, spec.a, spec.b)
            }
        }
    }
}

/// The cord whose plug goes into a socket of this sort.
fn cord_for(registry: &Registry, inlet: opendc_data::defs::Inlet) -> Option<Id> {
    registry
        .cable
        .iter()
        .find(|(_, c)| c.spec.item.medium == Medium::Cord && c.spec.item.inlet == Some(inlet))
        .map(|(id, _)| id.clone())
}

fn feed_spec(registry: &Registry, panel: u32, slot: u8, pdu: u32, breaker: Id) -> Option<LinkSpec> {
    let (feed, _) = registry
        .cable
        .iter()
        .find(|(_, c)| c.spec.item.medium == Medium::Feed)?;
    let mut spec = LinkSpec::new(
        End::Breaker { panel, slot },
        End::Input { pdu },
        feed.clone(),
    );
    spec.breaker = Some(breaker);
    Some(spec)
}
