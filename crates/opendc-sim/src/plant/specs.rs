//! What each piece of equipment can be plugged into.

use opendc_data::defs::{Inlet, Management, Medium, NetPorts, PortType, SlotKind};
use opendc_data::{Id, Registry};

use super::{Kind, Plant, spec_of};
use crate::campus::Campus;

/// A network port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevicePort {
    pub speed_mbps: u32,
    pub port: PortType,
    /// Whether it only leads to the management controller.
    pub management: bool,
}

/// A socket that takes a power cord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InletInfo {
    pub inlet: Inlet,
    /// The lowest voltage the supply behind it works on.
    pub min_volts: u16,
}

/// An outlet of a PDU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outlet {
    /// The socket of a cord that can be plugged in here.
    pub takes: Inlet,
    pub volts: u16,
    /// The phase of a three-phase strip that it loads, counted from zero.
    pub phase: u8,
}

/// What kind of connection two ends would make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkClass {
    Data,
    Cord,
    Feed,
    Feeder,
    /// Refrigerant lines between an indoor unit and its condenser.
    Lines,
    /// A water pipe between two units of a chilled water loop.
    Pipe,
}

impl LinkClass {
    /// The class of cable a medium is.
    pub fn of(medium: Medium) -> Self {
        match medium {
            Medium::Copper | Medium::Dac | Medium::Multimode | Medium::Singlemode => Self::Data,
            Medium::Cord => Self::Cord,
            Medium::Feed => Self::Feed,
            Medium::Feeder => Self::Feeder,
            Medium::Refrigerant => Self::Lines,
            Medium::Pipe => Self::Pipe,
        }
    }
}

fn expand(groups: &[NetPorts], into: &mut Vec<DevicePort>) {
    for group in groups {
        let port = DevicePort {
            speed_mbps: group.speed_mbps,
            port: group.port,
            management: false,
        };
        into.extend(std::iter::repeat_n(port, usize::from(group.count)));
    }
}

/// Whether a plug or module made for one kind of cage goes into another. A
/// faster cage takes the slower modules of its own shape.
pub fn cage_fits(module: PortType, cage: PortType) -> bool {
    use PortType::{Qsfp28, Qsfp56, Qsfp112, Rj45, Sfp28, SfpPlus};
    match module {
        Rj45 => cage == Rj45,
        SfpPlus => matches!(cage, SfpPlus | Sfp28),
        Sfp28 => cage == Sfp28,
        Qsfp28 => matches!(cage, Qsfp28 | Qsfp56 | Qsfp112),
        Qsfp56 => matches!(cage, Qsfp56 | Qsfp112),
        Qsfp112 => cage == Qsfp112,
    }
}

/// How many servers share a design's case.
pub(crate) fn nodes_of(registry: &Registry, design: &crate::server::Design) -> u8 {
    registry
        .chassis
        .get(&design.chassis)
        .map_or(1, |c| c.spec.item.nodes.max(1))
}

/// The network ports of a server or switch. A server's come in the order of
/// those on its board, then its cards by slot, and last a port of its own for
/// its management controller, if the board has one.
pub fn device_ports(registry: &Registry, kind: &Kind) -> Vec<DevicePort> {
    let mut ports = Vec::new();
    match kind {
        Kind::Server { design, .. } => {
            if let Some(board) = registry.motherboard.get(&design.board) {
                expand(&board.spec.item.onboard_nics, &mut ports);
            }
            for fit in design.parts() {
                if fit.slot.kind == SlotKind::Card
                    && let Some(nic) = registry.nic.get(&fit.part)
                {
                    expand(std::slice::from_ref(&nic.spec.item.ports), &mut ports);
                }
            }
            // Each node of a dense case has the same ports, one set after
            // another.
            let nodes = nodes_of(registry, design);
            ports = ports.repeat(usize::from(nodes));
            // One serves the whole case. Coming last, it moves no other port.
            if registry
                .motherboard
                .get(&design.board)
                .is_some_and(|b| b.spec.item.management == Some(Management::Dedicated))
            {
                ports.push(DevicePort {
                    speed_mbps: 1000,
                    port: PortType::Rj45,
                    management: true,
                });
            }
        }
        Kind::Switch(_) | Kind::Chassis(_) => {
            if let Some(switch) = spec_of(registry, kind) {
                expand(&switch.ports, &mut ports);
            }
        }
        // A port for copper and one for a cage, so either sort of switch does.
        Kind::Client(gear) => {
            let speed_mbps = if gear.port_mbps > 1000 { 10_000 } else { 1000 };
            let cage = if speed_mbps > 1000 {
                PortType::SfpPlus
            } else {
                PortType::Rj45
            };
            ports.extend([PortType::Rj45, cage].map(|port| DevicePort {
                speed_mbps,
                port,
                management: false,
            }));
        }
        Kind::Rack(_) | Kind::Pdu(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_) => {}
    }
    ports
}

/// The power sockets of a server or switch: one for each fitted supply of a
/// server, in the order of their bays.
pub fn device_inlets(registry: &Registry, kind: &Kind) -> Vec<InletInfo> {
    match kind {
        Kind::Server { design, .. } => design
            .parts()
            .iter()
            .filter(|fit| fit.slot.kind == SlotKind::Psu)
            .filter_map(|fit| registry.psu.get(&fit.part))
            .map(|psu| InletInfo {
                inlet: psu.spec.item.inlet,
                min_volts: psu.spec.item.min_volts,
            })
            .collect(),
        Kind::Switch(_) | Kind::Chassis(_) => spec_of(registry, kind).map_or_else(Vec::new, |s| {
            let info = InletInfo {
                inlet: s.inlet,
                min_volts: 100,
            };
            vec![info; usize::from(s.inlets)]
        }),
        Kind::Client(_) => vec![InletInfo {
            inlet: Inlet::C14,
            min_volts: 100,
        }],
        Kind::Rack(_) | Kind::Pdu(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_) => {
            Vec::new()
        }
    }
}

/// The outlets of a PDU, the smaller kind first, as they are in a region.
pub fn device_outlets(registry: &Registry, region: &Id, part: &Id) -> Vec<Outlet> {
    let (Some(pdu), Some(region)) = (registry.pdu.get(part), registry.region.get(region)) else {
        return Vec::new();
    };
    let (pdu, mains) = (&pdu.spec.item, &region.spec);
    // A three-phase strip puts its outlets between phases where the voltage to
    // neutral is low, and from a phase to neutral where it is not.
    let volts = match pdu.poles {
        1 => mains.phase_volts,
        3 if mains.phase_volts >= 200 => mains.phase_volts,
        _ => mains.line_volts,
    };
    let small = std::iter::repeat_n(Inlet::C14, usize::from(pdu.c13_outlets));
    let large = std::iter::repeat_n(Inlet::C20, usize::from(pdu.c19_outlets));
    small
        .chain(large)
        .enumerate()
        .map(|(i, takes)| Outlet {
            takes,
            volts,
            phase: if pdu.poles == 3 { (i % 3) as u8 } else { 0 },
        })
        .collect()
}

impl Plant {
    /// A network port at an end, whether on equipment or an internet line.
    pub fn port_at(
        &self,
        registry: &Registry,
        campus: &Campus,
        end: super::End,
    ) -> Option<DevicePort> {
        match end {
            super::End::Net { gear, port } => device_ports(registry, &self.item(gear)?.kind)
                .get(usize::from(port))
                .copied(),
            super::End::Uplink { hookup, port } => {
                let (count, port_of) = campus.handoff(registry, hookup)?;
                (port < count).then_some(port_of)
            }
            _ => None,
        }
    }
}
