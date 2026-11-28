//! Which equipment can reach the internet, and how fast.

use std::collections::{BTreeMap, BinaryHeap};

use opendc_data::Registry;
use opendc_data::defs::{Medium, Service};

use super::{End, Kind, Link, Plant, PowerFlow};
use crate::campus::Campus;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    /// The speed of each data cable that has a link, in Mb/s.
    pub links: BTreeMap<u32, u32>,
    /// The best speed to the internet of each server and switch that has a way
    /// there, in Mb/s.
    pub online: BTreeMap<u32, u32>,
    /// The first step of that way: the cable, and the switch at its other end
    /// unless the cable goes to an internet line.
    pub toward: BTreeMap<u32, (u32, Option<u32>)>,
}

impl Plant {
    /// The speed a data cable would run at between its two ports.
    pub fn link_speed(&self, registry: &Registry, campus: &Campus, link: &Link) -> Option<u32> {
        let a = self.port_at(registry, campus, link.a)?;
        let b = self.port_at(registry, campus, link.b)?;
        let ports = a.speed_mbps.min(b.speed_mbps);
        let cable = &registry.cable.get(&link.cable)?.spec.item;
        match cable.medium {
            Medium::Copper => cable
                .reach
                .iter()
                .filter(|r| r.speed_mbps <= ports && link.length_m <= r.metres)
                .map(|r| r.speed_mbps)
                .max(),
            Medium::Dac => cable.speed_mbps.filter(|&s| s <= ports),
            Medium::Multimode | Medium::Singlemode => link
                .modules
                .first()
                .and_then(|m| registry.transceiver.get(m))
                .map(|t| t.spec.item.speed_mbps)
                .filter(|&s| s <= ports),
            Medium::Cord | Medium::Feed => None,
        }
    }

    /// Traffic goes from an internet line through switches that have power.
    /// A server does not pass it on.
    pub fn network(&self, registry: &Registry, campus: &Campus, power: &PowerFlow) -> Network {
        let mut network = Network::default();
        let mut beside: BTreeMap<u32, Vec<(u32, u32, u32)>> = BTreeMap::new();
        let mut reached: BinaryHeap<(u32, u32, u32, Option<u32>)> = BinaryHeap::new();
        let internet_in = campus.capacity(Service::Internet) > 0;
        for (&id, link) in self.links.iter().filter(|(_, l)| l.installed) {
            let up = |end: End| match end {
                End::Uplink { hookup, .. } => {
                    internet_in && campus.hookup(hookup).is_some_and(|h| h.active.is_some())
                }
                End::Net { gear, .. } => power.running(gear),
                _ => false,
            };
            if !(up(link.a) && up(link.b)) {
                continue;
            }
            let Some(speed) = self.link_speed(registry, campus, link) else {
                continue;
            };
            network.links.insert(id, speed);
            match (link.a, link.b) {
                (End::Net { gear, .. }, End::Uplink { hookup, .. }) => {
                    let plan = campus
                        .hookup(hookup)
                        .and_then(|h| h.active.as_ref())
                        .map_or(0, |s| s.capacity);
                    reached.push((speed.min(plan), gear, id, None));
                }
                (End::Net { gear: a, .. }, End::Net { gear: b, .. }) => {
                    beside.entry(a).or_default().push((b, speed, id));
                    beside.entry(b).or_default().push((a, speed, id));
                }
                _ => {}
            }
        }
        // The widest way first, so each is settled the first time it is met.
        while let Some((speed, gear, cable, parent)) = reached.pop() {
            if network.online.contains_key(&gear) {
                continue;
            }
            network.online.insert(gear, speed);
            network.toward.insert(gear, (cable, parent));
            if !matches!(self.item(gear).map(|g| &g.kind), Some(Kind::Switch(_))) {
                continue;
            }
            for &(next, along, cable) in beside.get(&gear).map_or(&[][..], Vec::as_slice) {
                if !network.online.contains_key(&next) {
                    reached.push((speed.min(along), next, cable, Some(gear)));
                }
            }
        }
        network
    }
}
