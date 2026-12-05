//! Which equipment can reach the internet, and how fast.

use std::collections::{BTreeMap, BinaryHeap};

use opendc_data::defs::{Cable, Medium, PortType, Service};
use opendc_data::{Id, Registry};

use super::{DevicePort, End, Kind, Link, Plant, PowerFlow, cage_fits};
use crate::campus::Campus;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    /// Servers whose management controllers can be reached.
    pub managed: std::collections::BTreeSet<u32>,
    /// The speed of each data cable that has a link, in Mb/s.
    pub links: BTreeMap<u32, u32>,
    /// The best speed to the internet of each server and switch that has a way
    /// there, in Mb/s.
    pub online: BTreeMap<u32, u32>,
    /// The first step of that way: the cable, and the switch at its other end
    /// unless the cable goes to an internet line.
    pub toward: BTreeMap<u32, (u32, Option<u32>)>,
    /// Cables that work as one, by the lowest number among them, where there
    /// is more than one.
    pub bundles: BTreeMap<u32, Vec<u32>>,
    /// Sets of cables that split what any of them would carry: each cable and
    /// its share. Cables that work as one, and a router's internet lines.
    pub shares: Vec<Vec<(u32, u32)>>,
    /// The pairs of switches that share an aggregation group, and so what
    /// they switch.
    pub twins: std::collections::BTreeSet<(u32, u32)>,
    /// Cables that could carry traffic and are held as spares.
    pub standby: std::collections::BTreeSet<u32>,
    /// Switches that a loop has taken down.
    pub looped: std::collections::BTreeSet<u32>,
    /// The VLAN each machine is in, where VLANs matter.
    pub vlan_of: BTreeMap<u32, u16>,
    /// Machines that VLANs keep off the network.
    pub vlan_faults: BTreeMap<u32, super::VlanFault>,
    /// Machines of clients who are kept apart that see someone else's traffic.
    pub leaks: std::collections::BTreeSet<u32>,
}

/// A way to equipment: its speed, the equipment, the last cable of the way and
/// the switch before it.
type Way = (u32, u32, u32, Option<u32>);

/// What keeps a server or switch off the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    /// The technician has not finished putting it in.
    NotInstalled,
    NoPower,
    /// It has no network cable.
    NoCable,
    /// A cable has been asked for and is not in yet.
    CableWaiting,
    /// A cable is in, but nothing gets through it.
    DeadCable,
    /// The cable or its modules no longer fit the port at one end.
    WrongCable,
    /// Its cables only lead to servers, which pass nothing on.
    NoSwitch,
    /// A switch with servers on it and no cable leading further.
    NoUplink,
    /// The internet line it is plugged into is not in service.
    NoService,
    /// Its way to the internet line passes no router, and it needs one.
    NoRouter,
    /// It has stopped answering and waits to be restarted.
    Hung,
    /// It is switched off while the technician works inside it.
    Repairs,
    /// A switch or router is restarting.
    Restarting,
    /// A loop floods the switches.
    Loop,
    /// Its port is in another VLAN than its client's.
    WrongVlan,
    /// A trunk on the way does not carry its VLAN.
    VlanBlocked,
    /// The addresses of its VLAN are used up.
    NoAddress,
    /// The addresses of its VLAN are also another's.
    AddressClash,
    /// Spanning tree is taking a spare cable into use.
    Settling,
    /// Another router is taking over from one that failed.
    TakingOver,
    /// A router that is neither the one in use nor paired with it.
    NotPaired,
    /// A rule of a router or firewall on the way stops its service.
    RuleDenied,
    /// The pool of addresses of its VLAN is used up.
    PoolFull,
    /// The address it was given by hand is taken, or not in its block.
    BadAddress,
}

/// What is wrong and where: at the equipment asked about, or at a switch on its
/// way out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offline {
    pub fault: Fault,
    pub at: u32,
}

/// Whether the plugs and modules of a cable go into the two ports it joins.
fn fits_ports(registry: &Registry, cable: &Cable, modules: &[Id], ports: [DevicePort; 2]) -> bool {
    let fit = |id: &Id, port: DevicePort| {
        registry.transceiver.get(id).is_some_and(|t| {
            cage_fits(t.spec.item.port, port.port) && t.spec.item.fiber == cable.medium
        })
    };
    match cable.medium {
        Medium::Copper => {
            let cages: Vec<DevicePort> = ports
                .into_iter()
                .filter(|p| p.port != PortType::Rj45)
                .collect();
            cages.len() == modules.len() && modules.iter().zip(cages).all(|(m, p)| fit(m, p))
        }
        Medium::Dac => cable
            .port
            .is_some_and(|plug| ports.iter().all(|p| cage_fits(plug, p.port))),
        Medium::Multimode | Medium::Singlemode => {
            modules.len() == 2 && modules.iter().zip(ports).all(|(m, p)| fit(m, p))
        }
        Medium::Cord | Medium::Feed | Medium::Feeder | Medium::Refrigerant | Medium::Pipe => true,
    }
}

impl Plant {
    /// The speed a data cable would run at between its two ports.
    pub fn link_speed(&self, registry: &Registry, campus: &Campus, link: &Link) -> Option<u32> {
        let a = self.port_at(registry, campus, link.a)?;
        let b = self.port_at(registry, campus, link.b)?;
        let mut ports = a.speed_mbps.min(b.speed_mbps);
        let cable = &registry.cable.get(&link.cable)?.spec.item;
        // A port can change under a cable, as when an internet plan is changed
        // for one with another handoff. What no longer fits has no link.
        if !fits_ports(registry, cable, &link.modules, [a, b]) {
            return None;
        }
        match cable.medium {
            Medium::Copper => {
                for module in &link.modules {
                    ports = ports.min(registry.transceiver.get(module)?.spec.item.speed_mbps);
                }
                cable
                    .reach
                    .iter()
                    .filter(|r| r.speed_mbps <= ports && link.length_m <= r.metres)
                    .map(|r| r.speed_mbps)
                    .max()
            }
            Medium::Dac => cable.speed_mbps.filter(|&s| s <= ports),
            Medium::Multimode | Medium::Singlemode => link
                .modules
                .first()
                .and_then(|m| registry.transceiver.get(m))
                .map(|t| t.spec.item.speed_mbps)
                .filter(|&s| s <= ports),
            Medium::Cord | Medium::Feed | Medium::Feeder | Medium::Refrigerant | Medium::Pipe => {
                None
            }
        }
    }

    /// Why something that should have a way to the internet has none. Where
    /// several things are wrong, the one furthest along the way is told, as
    /// that is the one that is not plain to see.
    pub fn why_offline(
        &self,
        registry: &Registry,
        campus: &Campus,
        power: &PowerFlow,
        gear: u32,
    ) -> Offline {
        if self.vlans_matter() || !self.services.is_empty() {
            let network = self.network(registry, campus, power);
            let fault = network.vlan_faults.get(&gear).map(|f| match f {
                super::VlanFault::Wrong { .. } => Fault::WrongVlan,
                super::VlanFault::Blocked { .. } => Fault::VlanBlocked,
                super::VlanFault::NoAddress { .. } => Fault::NoAddress,
                super::VlanFault::Conflict { .. } => Fault::AddressClash,
                super::VlanFault::Denied { .. } => Fault::RuleDenied,
                super::VlanFault::PoolFull { .. } => Fault::PoolFull,
                super::VlanFault::SameAddress { .. } | super::VlanFault::OutsideBlock { .. } => {
                    Fault::BadAddress
                }
            });
            if let Some(fault) = fault {
                return Offline { fault, at: gear };
            }
        }
        let mesh = self.mesh(registry, campus, power);
        let looped = mesh.looped;
        // Every piece of equipment met on the way out, nearest first.
        let mut queue = vec![gear];
        let mut found: Vec<Offline> = Vec::new();
        // Places the way simply stops. They only explain it if nothing on the
        // way is broken.
        let mut ends: Vec<Offline> = Vec::new();
        let mut next = 0;
        while let Some(&at) = queue.get(next) {
            next += 1;
            let mut wrong = |fault| found.push(Offline { fault, at });
            let Some(item) = self.item(at) else {
                continue;
            };
            if !item.installed {
                wrong(Fault::NotInstalled);
                continue;
            }
            if !power.running(at) {
                wrong(Fault::NoPower);
                continue;
            }
            // A server further along passes nothing on.
            let switch = item.kind.is_switch();
            if at != gear && !switch {
                ends.push(Offline {
                    fault: Fault::NoSwitch,
                    at,
                });
                continue;
            }
            if item.health.hung {
                wrong(Fault::Hung);
                continue;
            }
            if item.restart > 0 {
                wrong(Fault::Restarting);
                continue;
            }
            if looped.contains(&at) {
                wrong(Fault::Loop);
                continue;
            }
            if item.settling > 0 {
                wrong(Fault::Settling);
                continue;
            }
            if item.takeover > 0 {
                wrong(Fault::TakingOver);
                continue;
            }
            if self.down_for_work(registry, campus) == Some(at) {
                wrong(Fault::Repairs);
                continue;
            }
            let mut ways = 0;
            // Cables that could carry traffic further.
            let mut onward = 0;
            // A router this switch is cabled to and may not use.
            let mut unpaired = None;
            for (&cable, link) in &self.links {
                // A cable to a management controller is no way out.
                if [link.a, link.b]
                    .iter()
                    .any(|&end| self.management_only(registry, end))
                {
                    continue;
                }
                let other = match (link.a, link.b) {
                    (End::Net { gear, .. }, other) if gear == at => other,
                    (other, End::Net { gear, .. }) if gear == at => other,
                    _ => continue,
                };
                if let End::Net { gear, .. } = other
                    && queue[..next - 1].contains(&gear)
                {
                    continue;
                }
                ways += 1;
                let server = |g| self.item(g).is_some_and(|i| !i.kind.is_switch());
                if !matches!(other, End::Net { gear, .. } if server(gear)) {
                    onward += 1;
                }
                if let Some(&(_, router)) = mesh.unpaired.iter().find(|u| u.0 == cable) {
                    unpaired = Some(router);
                } else if !link.installed {
                    wrong(Fault::CableWaiting);
                } else if !link.works() {
                    wrong(Fault::DeadCable);
                } else if self.link_speed(registry, campus, link).is_none() {
                    wrong(Fault::WrongCable);
                } else {
                    match other {
                        End::Net { gear, .. } => {
                            if !queue.contains(&gear) {
                                queue.push(gear);
                            }
                        }
                        End::Uplink { hookup, .. } => {
                            let served = campus.capacity(Service::Internet) > 0
                                && !campus.line_down(hookup)
                                && campus.hookup(hookup).is_some_and(|h| h.active.is_some());
                            // The line works, so what is wrong is that no
                            // router stands on it.
                            if served && !self.is_router(registry, at) && self.router_rule() {
                                wrong(Fault::NoRouter);
                            } else {
                                wrong(Fault::NoService);
                            }
                        }
                        _ => wrong(Fault::NoService),
                    }
                }
            }
            if ways == 0 && (at == gear || !switch) {
                wrong(Fault::NoCable);
            } else if switch && onward == 0 {
                ends.push(Offline {
                    fault: Fault::NoUplink,
                    at,
                });
            }
            if let Some(router) = unpaired {
                found.push(Offline {
                    fault: Fault::NotPaired,
                    at: router,
                });
            }
        }
        // The last found is the furthest along.
        let uplink = ends.iter().rfind(|e| e.fault == Fault::NoUplink);
        let end = uplink.or(ends.last()).copied();
        // A second router that is not paired is the thing to put right.
        let spare = found.iter().find(|f| f.fault == Fault::NotPaired);
        let told = spare.or(found.last()).copied();
        told.or(end).unwrap_or(Offline {
            fault: Fault::NoCable,
            at: gear,
        })
    }

    /// Traffic goes from an internet line through switches that have power.
    /// A server does not pass it on.
    pub fn network(&self, registry: &Registry, campus: &Campus, power: &PowerFlow) -> Network {
        let mut network = Network::default();
        let mut beside: BTreeMap<u32, Vec<(u32, u32, u32)>> = BTreeMap::new();
        let mut lines: Vec<Way> = Vec::new();
        let internet_in = campus.capacity(Service::Internet) > 0;
        for (&id, link) in self.links.iter().filter(|(_, l)| l.works()) {
            let up = |end: End| match end {
                End::Uplink { hookup, .. } => {
                    internet_in
                        && !campus.line_down(hookup)
                        && campus.hookup(hookup).is_some_and(|h| h.active.is_some())
                }
                End::Net { gear, .. } => power.running(gear),
                _ => false,
            };
            if !(up(link.a) && up(link.b)) {
                continue;
            }
            if [link.a, link.b]
                .iter()
                .any(|&end| self.management_only(registry, end))
            {
                continue;
            }
            let Some(speed) = self.link_speed(registry, campus, link) else {
                continue;
            };
            network.links.insert(id, speed);
            if let (End::Net { gear, .. }, End::Uplink { hookup, .. }) = (link.a, link.b) {
                let plan = campus
                    .hookup(hookup)
                    .and_then(|h| h.active.as_ref())
                    .map_or(0, |s| s.capacity);
                lines.push((speed.min(plan), gear, id, None));
            }
        }
        let mesh = self.mesh(registry, campus, power);
        for bundle in &mesh.bundles {
            let share = bundle.iter().map(|&c| (c, 1)).collect();
            network.shares.push(share);
            for &cable in bundle {
                network.bundles.insert(cable, bundle.clone());
            }
        }
        network.twins = mesh.twins.clone();
        let lines = self.share_lines(registry, campus, &mut network, lines);
        for (i, edge) in mesh.edges.iter().enumerate() {
            if !mesh.blocked.contains(&i) {
                let (a, b, speed, cable) = (edge.a, edge.b, edge.speed, edge.primary());
                beside.entry(a).or_default().push((b, speed, cable));
                beside.entry(b).or_default().push((a, speed, cable));
            }
        }
        network.looped.clone_from(&mesh.looped);
        // First the ways through a router on a line, which serve everything.
        // Whatever can go that way does.
        if self.router_rule() {
            let routed = lines
                .iter()
                .copied()
                .filter(|&(_, gear, ..)| self.is_router(registry, gear))
                .collect();
            self.spread(registry, campus, &mut network, &beside, routed, false);
        }
        // Then the ways without one, for what needs none. Nothing that does
        // need one passes traffic on along them.
        let open = lines
            .into_iter()
            .filter(|&(_, gear, ..)| !self.needs_router(gear))
            .collect();
        self.spread(registry, campus, &mut network, &beside, open, true);
        // A cable between two that are online and that carries nothing is a
        // spare.
        let used: std::collections::BTreeSet<u32> = network.toward.values().map(|w| w.0).collect();
        for edge in &mesh.edges {
            let online = |g| network.online.contains_key(&g);
            // A cable that works as one with a cable in use is in use.
            let busy = |c: &u32| used.contains(c);
            let with = network.bundles.get(&edge.primary());
            if online(edge.a)
                && online(edge.b)
                && !busy(&edge.primary())
                && !with.is_some_and(|b| b.iter().any(busy))
            {
                network.standby.extend(&edge.cables);
            }
        }
        self.apply_vlans(registry, &mut network);
        self.apply_rules(registry, &mut network);
        network.managed = self.reached_controllers(registry, campus, power, &network);
        network
    }

    /// Follows the ways in from some lines, the widest first, so that each
    /// piece of equipment is settled the first time it is met. With `open`,
    /// the ways have no router, and only what needs none is reached.
    fn spread(
        &self,
        registry: &Registry,
        campus: &Campus,
        network: &mut Network,
        beside: &BTreeMap<u32, Vec<(u32, u32, u32)>>,
        lines: Vec<Way>,
        open: bool,
    ) {
        let busy = self.down_for_work(registry, campus);
        let mut reached: BinaryHeap<Way> = lines.into();
        while let Some((speed, gear, cable, parent)) = reached.pop() {
            if network.online.contains_key(&gear)
                || busy == Some(gear)
                || network.looped.contains(&gear)
                || self.item(gear).is_some_and(|g| {
                    g.health.hung || g.restart > 0 || g.settling > 0 || g.takeover > 0
                })
            {
                continue;
            }
            network.online.insert(gear, speed);
            network.toward.insert(gear, (cable, parent));
            if !self.item(gear).is_some_and(|g| g.kind.is_switch()) {
                continue;
            }
            for &(next, along, cable) in beside.get(&gear).map_or(&[][..], Vec::as_slice) {
                if !network.online.contains_key(&next) && !(open && self.needs_router(next)) {
                    reached.push((speed.min(along), next, cable, Some(gear)));
                }
            }
        }
    }

    /// The servers whose management controllers can be reached: through a
    /// switch that is online. A controller runs on standby power, so it
    /// answers even while its server is hung or switched off.
    fn reached_controllers(
        &self,
        registry: &Registry,
        campus: &Campus,
        power: &PowerFlow,
        network: &Network,
    ) -> std::collections::BTreeSet<u32> {
        let mut found = std::collections::BTreeSet::new();
        for link in self.links.values().filter(|l| l.works()) {
            for (near, far) in [(link.a, link.b), (link.b, link.a)] {
                let (
                    End::Net { gear, port },
                    End::Net {
                        gear: switch,
                        port: far_port,
                    },
                ) = (near, far)
                else {
                    continue;
                };
                let Some(item) = self.item(gear) else {
                    continue;
                };
                if matches!(item.kind, Kind::Server { .. })
                    && super::management_port(registry, &item.kind) == Some(port)
                    && power.devices.get(&gear).is_some_and(|d| d.live_inlets > 0)
                    && network.online.contains_key(&switch)
                    && self.item(switch).is_some_and(|s| s.kind.is_switch())
                    && self.link_speed(registry, campus, link).is_some()
                    && self.controller_vlan_fits(network, switch, far_port)
                {
                    found.insert(gear);
                }
            }
        }
        found
    }
}
