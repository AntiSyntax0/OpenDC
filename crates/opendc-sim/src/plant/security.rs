//! Security of the network: what each device filters out of an attack, the
//! holes found in the software of switches and routers, and the address
//! ranges of VLANs.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Network, Plant, VlanFault};
use crate::{CommandError as E, Complexity};

/// The smallest and largest address blocks a VLAN can be given, as prefix
/// lengths.
pub const LEAST_PREFIX: u8 = 16;
pub const MOST_PREFIX: u8 = 29;

/// A block of addresses, as in `10.0.1.0/24`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Subnet {
    pub net: u32,
    pub prefix: u8,
}

impl Subnet {
    /// The block `10.high.low.0` of a prefix, which the interface picks for a
    /// VLAN where it is not asked for another.
    pub fn of_vlan(vlan: u16, prefix: u8) -> Self {
        let net = 10 << 24 | u32::from(vlan) << 8;
        Self {
            net: net & Self::mask(prefix),
            prefix,
        }
    }

    fn mask(prefix: u8) -> u32 {
        if prefix == 0 {
            0
        } else {
            u32::MAX << (32 - u32::from(prefix))
        }
    }

    /// Whether the block begins where its prefix says.
    pub fn is_aligned(self) -> bool {
        (LEAST_PREFIX..=MOST_PREFIX).contains(&self.prefix)
            && self.net & !Self::mask(self.prefix) == 0
    }

    /// The addresses machines can have: not the network's, the broadcast and
    /// the router's.
    pub fn room(self) -> u32 {
        (1u32 << (32 - u32::from(self.prefix))).saturating_sub(3)
    }

    /// Whether an address is one that a machine in the block can have.
    pub fn holds(self, address: u32) -> bool {
        let first = self.net + 2;
        let last = self.net + (1u32 << (32 - u32::from(self.prefix))) - 2;
        (first..=last).contains(&address)
    }

    /// The first and last addresses machines can have: after the network's
    /// and the router's, before the broadcast.
    pub fn hosts(self) -> (u32, u32) {
        (
            self.net + 2,
            self.net + (1u32 << (32 - u32::from(self.prefix))) - 2,
        )
    }

    pub fn overlaps(self, other: Self) -> bool {
        let shared = Self::mask(self.prefix.min(other.prefix));
        self.net & shared == other.net & shared
    }

    /// The four numbers of the network address.
    pub fn octets(self) -> [u8; 4] {
        self.net.to_be_bytes()
    }
}

/// A hole found in the software of switches and routers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hole {
    pub number: u32,
    /// The operating system with it. None is the maker's own.
    pub software: Option<Id>,
    /// The day it was found, and the day it will be used.
    pub found: u32,
    pub deadline: u32,
}

impl Plant {
    /// What a device filters out of an attack on a client behind it, in Mb/s.
    pub fn filter_mbps(&self, registry: &Registry, gear: u32) -> u64 {
        let Some(item) = self.item(gear).filter(|g| g.installed) else {
            return 0;
        };
        if item.restart > 0 || item.health.hung {
            return 0;
        }
        self.switch_spec(registry, gear)
            .and_then(|s| s.filter_gbps)
            .map_or(0, |g| u64::from(g) * 1000)
    }

    /// Whether a device is a firewall made for it, with no router's work.
    pub fn is_firewall(&self, registry: &Registry, gear: u32) -> bool {
        self.switch_spec(registry, gear)
            .is_some_and(|s| s.filter_gbps.is_some() && s.routing.is_none())
    }

    /// The software that a switch or router runs: the maker's own is None.
    pub fn software_of(&self, gear: u32) -> Option<Option<&Id>> {
        let item = self.item(gear)?;
        item.kind.is_switch().then_some(item.net_os.as_ref())
    }

    /// The address block of a VLAN, if it was given one.
    pub fn range(&self, vlan: u16) -> Option<Subnet> {
        self.ranges.get(&vlan).copied()
    }

    pub fn ranges(&self) -> impl Iterator<Item = (u16, Subnet)> + '_ {
        self.ranges.iter().map(|(&v, &s)| (v, s))
    }

    /// At the expert level, the part of a VLAN's block handed out by itself.
    pub fn pool(&self, vlan: u16) -> Option<(u32, u32)> {
        let (a, b) = self.pools.get(&vlan).copied()?;
        let range = self.range(vlan)?;
        (range.holds(a) && range.holds(b) && a <= b).then_some((a, b))
    }

    /// Sets the pool of a VLAN that has a block, or with none has the whole
    /// block handed out.
    pub(crate) fn set_pool(&mut self, vlan: u16, pool: Option<(u32, u32)>) -> Result<(), E> {
        if self.net_level != Complexity::Expert {
            return Err(E::NetworkNotExpert);
        }
        let range = self.range(vlan).ok_or(E::NoRange)?;
        if let Some((a, b)) = pool
            && !(a <= b && range.holds(a) && range.holds(b))
        {
            return Err(E::BadAddress);
        }
        if self.pools.get(&vlan).copied() == pool {
            return Err(E::NothingToDo);
        }
        match pool {
            Some(p) => self.pools.insert(vlan, p),
            None => self.pools.remove(&vlan),
        };
        Ok(())
    }

    /// Gives a machine an address by hand, or with none has it take one from
    /// the pool.
    pub(crate) fn set_static_address(&mut self, gear: u32, address: Option<u32>) -> Result<(), E> {
        if self.net_level != Complexity::Expert {
            return Err(E::NetworkNotExpert);
        }
        let item = self.item(gear).ok_or(E::NoSuchGear)?;
        if item.kind.is_switch() || !item.kind.is_device() {
            return Err(E::NoSuchGear);
        }
        if let Some(a) = address {
            // It has to be a machine's address in some block.
            if !self.ranges.values().any(|r| r.holds(a)) {
                return Err(E::BadAddress);
            }
        }
        let item = self.gear.get_mut(&gear).ok_or(E::NoSuchGear)?;
        if item.static_address == address {
            return Err(E::NothingToDo);
        }
        item.static_address = address;
        Ok(())
    }

    /// Gives a VLAN an address block, or takes it away. Where there is none,
    /// addresses are given out of sight.
    pub(crate) fn set_range(&mut self, vlan: u16, range: Option<Subnet>) -> Result<(), E> {
        if !self.vlans_matter() {
            return Err(E::NetworkNotEngineer);
        }
        if self.vlan(vlan).is_none() {
            return Err(E::UnknownVlan);
        }
        if let Some(range) = range {
            if !range.is_aligned() {
                return Err(E::BadRange);
            }
            // The engineer has no say over where the block is.
            if self.net_level == Complexity::Engineer
                && range != Subnet::of_vlan(vlan, range.prefix)
            {
                return Err(E::NetworkNotExpert);
            }
        }
        if self.ranges.get(&vlan).copied() == range {
            return Err(E::NothingToDo);
        }
        match range {
            Some(range) => self.ranges.insert(vlan, range),
            None => self.ranges.remove(&vlan),
        };
        Ok(())
    }

    /// Whether the holes found in a device's software are all closed in it.
    pub fn open_holes(&self, gear: u32, holes: &[Hole]) -> Vec<u32> {
        let Some(item) = self.item(gear) else {
            return Vec::new();
        };
        let Some(software) = self.software_of(gear) else {
            return Vec::new();
        };
        holes
            .iter()
            .filter(|h| h.software.as_ref() == software && !item.patched.contains(&h.number))
            .map(|h| h.number)
            .collect()
    }

    /// Closes the holes in a device, and restarts it if it is in place.
    pub(crate) fn patch(&mut self, registry: &Registry, gear: u32, holes: &[u32]) {
        let Some(item) = self.gear.get_mut(&gear) else {
            return;
        };
        item.patched.extend(holes.iter().copied());
        if item.installed {
            item.restart = super::restart_minutes(registry, item.net_os.as_ref());
        }
    }

    /// Has a device restart, for at least this many minutes.
    pub(crate) fn set_restart(&mut self, gear: u32, minutes: u8) {
        if let Some(item) = self.gear.get_mut(&gear)
            && item.installed
        {
            item.restart = item.restart.max(minutes);
        }
    }

    /// Forgets the holes that are closed for good.
    pub(crate) fn forget_holes(&mut self, still: &BTreeSet<u32>) {
        for item in self.gear.values_mut() {
            item.patched.retain(|n| still.contains(n));
        }
    }

    /// How much an attack on a machine meets on its way out, in Mb/s.
    pub fn filtering_for(&self, registry: &Registry, network: &Network, gear: u32) -> u64 {
        let mut at = network.toward.get(&gear).and_then(|w| w.1);
        let mut total = 0u64;
        while let Some(device) = at {
            total = total.saturating_add(self.filter_mbps(registry, device));
            at = network.toward.get(&device).and_then(|w| w.1);
        }
        total
    }

    /// Whether a firewall made for it, or a router, stands between a device
    /// and the internet, and keeps out what it does not let through.
    /// Since rule lists, that is a device whose list is on its guard.
    pub fn is_shielded(&self, registry: &Registry, network: &Network, gear: u32) -> bool {
        self.is_guarded(registry, network, gear)
    }

    /// What address blocks keep machines off the network: too many machines
    /// for a block, and blocks that overlap.
    pub(super) fn apply_ranges(&self, network: &mut Network) {
        if self.ranges.is_empty() {
            return;
        }
        let expert = self.net_level == Complexity::Expert;
        let mut cut: BTreeMap<u32, VlanFault> = BTreeMap::new();
        if expert {
            for (&vlan, &range) in &self.ranges {
                let clash = self
                    .ranges
                    .iter()
                    .find(|&(&other, &r)| other < vlan && r.overlaps(range));
                if let Some((&with, _)) = clash {
                    for (&gear, &v) in &network.vlan_of {
                        if v == vlan && network.online.contains_key(&gear) {
                            cut.insert(gear, VlanFault::Conflict { vlan, with });
                        }
                    }
                }
            }
        }
        let mut used: BTreeMap<u16, u32> = BTreeMap::new();
        // Addresses given by hand, at the expert level: who has each.
        let mut taken: BTreeMap<u32, u32> = BTreeMap::new();
        for (&gear, &vlan) in &network.vlan_of {
            if cut.contains_key(&gear) || !network.online.contains_key(&gear) {
                continue;
            }
            let Some(range) = self.range(vlan) else {
                continue;
            };
            let pool = if expert { self.pool(vlan) } else { None };
            let fixed = if expert {
                self.item(gear).and_then(|g| g.static_address)
            } else {
                None
            };
            if let Some(address) = fixed {
                let fault = if !range.holds(address) {
                    Some(VlanFault::OutsideBlock { vlan })
                } else if let Some(&other) = taken.get(&address) {
                    Some(VlanFault::SameAddress {
                        vlan,
                        with: Some(other),
                    })
                } else if pool.is_some_and(|(a, b)| (a..=b).contains(&address)) {
                    Some(VlanFault::SameAddress { vlan, with: None })
                } else {
                    taken.insert(address, gear);
                    None
                };
                if let Some(fault) = fault {
                    cut.insert(gear, fault);
                }
                continue;
            }
            let count = used.entry(vlan).or_default();
            let (room, fault) = match pool {
                Some((a, b)) => {
                    let size = b - a + 1;
                    (size, VlanFault::PoolFull { vlan, size })
                }
                None => (
                    range.room(),
                    VlanFault::NoAddress {
                        vlan,
                        room: range.room(),
                    },
                ),
            };
            if *count >= room {
                cut.insert(gear, fault);
            } else {
                *count += 1;
            }
        }
        for (gear, fault) in cut {
            network.vlan_faults.insert(gear, fault);
            network.online.remove(&gear);
            network.toward.remove(&gear);
            network.managed.remove(&gear);
        }
    }
}
