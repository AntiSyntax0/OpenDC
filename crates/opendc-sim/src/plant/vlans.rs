//! Virtual networks: a company-wide list of VLANs, the VLAN of each switch
//! port, the VLANs that a trunk carries, and what goes wrong when they do not
//! fit the clients.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use serde::{Deserialize, Serialize};

use super::{End, Network, Plant};
use crate::{CommandError as E, Complexity};

/// What no port is tagged with: the VLAN that clients on shared servers and
/// everything else is in.
pub const SHARED_VLAN: u16 = 1;
/// The VLAN of server controllers.
pub const MANAGEMENT_VLAN: u16 = 2;
/// The highest VLAN number.
pub const MOST_VLAN: u16 = 4094;
/// The most VLANs a company can make, besides the first two.
pub const MOST_VLANS: usize = 64;
/// The longest name of a VLAN, in characters.
pub const VLAN_NAME_LEN: usize = 24;

/// What a VLAN is kept for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum VlanPurpose {
    /// One client's machines, kept from all others.
    Client,
    /// Server controllers and the administration of switches and routers.
    Management,
    /// Anything that may share.
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vlan {
    pub name: String,
    pub purpose: VlanPurpose,
}

/// What a cable between switches, or to a router, carries when it is set up
/// as a trunk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trunk {
    /// The VLANs it carries, besides the native one.
    pub allowed: BTreeSet<u16>,
    /// The VLAN of what goes untagged, which always passes.
    pub native: u16,
}

/// The machine of a client who is kept apart, and the VLAN that it should be
/// in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tenant {
    pub client: u32,
    pub vlan: u16,
}

/// What keeps a machine off its network over VLANs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VlanFault {
    /// Its port is in another VLAN than its client's.
    Wrong { has: u16, wants: u16 },
    /// A trunk on the way does not carry its VLAN.
    Blocked { cable: u32, vlan: u16 },
    /// Its VLAN's block of addresses is used up.
    NoAddress { vlan: u16, room: u32 },
    /// Its VLAN's block of addresses overlaps another's.
    Conflict { vlan: u16, with: u16 },
    /// A rule of a router or firewall on its way stops its service: the
    /// device, and the rule's place in its list.
    Denied { device: u32, rule: u16 },
    /// At the expert level, its VLAN's pool of addresses handed out by itself
    /// is used up.
    PoolFull { vlan: u16, size: u32 },
    /// At the expert level, the address it was given by hand is also another
    /// machine's, or in the pool when there is none.
    SameAddress { vlan: u16, with: Option<u32> },
    /// At the expert level, the address it was given by hand is not in its
    /// VLAN's block.
    OutsideBlock { vlan: u16 },
}

impl Plant {
    /// The VLAN with this number, if there is one.
    pub fn vlan(&self, number: u16) -> Option<Vlan> {
        match number {
            SHARED_VLAN => Some(Vlan {
                name: String::new(),
                purpose: VlanPurpose::Shared,
            }),
            MANAGEMENT_VLAN => Some(Vlan {
                name: String::new(),
                purpose: VlanPurpose::Management,
            }),
            n => self.vlans.get(&n).cloned(),
        }
    }

    /// Every VLAN: the two that are always there, then those that were made.
    pub fn vlan_numbers(&self) -> Vec<u16> {
        [SHARED_VLAN, MANAGEMENT_VLAN]
            .into_iter()
            .chain(self.vlans.keys().copied())
            .collect()
    }

    /// Whether a VLAN has to be carried by trunks that are limited.
    pub fn vlan_purpose(&self, number: u16) -> Option<VlanPurpose> {
        self.vlan(number).map(|v| v.purpose)
    }

    /// The VLAN of a port on a switch, router or any other device.
    pub fn port_vlan(&self, gear: u32, port: u16) -> u16 {
        self.item(gear)
            .and_then(|g| g.port_vlan.get(&port))
            .copied()
            .unwrap_or(SHARED_VLAN)
    }

    /// Where the machine of a client who is kept apart should be.
    pub fn tenant(&self, gear: u32) -> Option<Tenant> {
        self.tenants.get(&gear).copied()
    }

    /// Sets the machines of clients who are kept apart, for tests.
    #[doc(hidden)]
    pub fn pretend_tenant(&mut self, gear: u32, client: u32, vlan: u16) {
        self.tenants.insert(gear, Tenant { client, vlan });
    }

    pub(crate) fn set_tenants(&mut self, tenants: BTreeMap<u32, Tenant>) {
        self.tenants = tenants;
    }

    /// Whether the network level has VLANs to set, and what they ask for.
    pub fn vlans_matter(&self) -> bool {
        self.net_level != Complexity::Technician
    }

    fn check_number(&self, number: u16) -> Result<(), E> {
        require(
            (SHARED_VLAN..=MOST_VLAN).contains(&number),
            E::BadVlanNumber,
        )
    }

    pub(crate) fn create_vlan(
        &mut self,
        number: u16,
        name: &str,
        purpose: VlanPurpose,
    ) -> Result<(), E> {
        require(self.vlans_matter(), E::NetworkNotEngineer)?;
        self.check_number(number)?;
        require(
            number != SHARED_VLAN && number != MANAGEMENT_VLAN,
            E::VlanReserved,
        )?;
        require(!self.vlans.contains_key(&number), E::VlanTaken)?;
        require(self.vlans.len() < MOST_VLANS, E::TooManyVlans)?;
        require(good_name(name), E::InvalidName)?;
        self.vlans.insert(
            number,
            Vlan {
                name: name.trim().to_owned(),
                purpose,
            },
        );
        Ok(())
    }

    pub(crate) fn rename_vlan(&mut self, number: u16, name: &str) -> Result<(), E> {
        require(self.vlans_matter(), E::NetworkNotEngineer)?;
        require(good_name(name), E::InvalidName)?;
        let vlan = self.vlans.get_mut(&number).ok_or(E::UnknownVlan)?;
        require(vlan.name != name.trim(), E::NothingToDo)?;
        name.trim().clone_into(&mut vlan.name);
        Ok(())
    }

    /// Whether anything is in a VLAN: a port, a trunk, or a client.
    pub fn vlan_in_use(&self, number: u16) -> bool {
        self.gear
            .values()
            .any(|g| g.port_vlan.values().any(|&v| v == number))
            || self.links.values().any(|l| {
                l.trunk
                    .as_ref()
                    .is_some_and(|t| t.allowed.contains(&number) || t.native == number)
            })
            || self.tenants.values().any(|t| t.vlan == number)
    }

    pub(crate) fn delete_vlan(&mut self, number: u16) -> Result<(), E> {
        require(self.vlans_matter(), E::NetworkNotEngineer)?;
        require(self.vlans.contains_key(&number), E::UnknownVlan)?;
        require(!self.vlan_in_use(number), E::VlanInUse)?;
        self.vlans.remove(&number);
        Ok(())
    }

    /// Puts a port in a VLAN. A port with none is in the shared one.
    pub(crate) fn set_port_vlan(
        &mut self,
        registry: &Registry,
        gear: u32,
        port: u16,
        vlan: Option<u16>,
    ) -> Result<(), E> {
        require(self.vlans_matter(), E::NetworkNotEngineer)?;
        let item = self.item(gear).ok_or(E::NoSuchGear)?;
        require(item.kind.is_switch(), E::NoSuchPort)?;
        let end = End::Net { gear, port };
        let ports = super::device_ports(registry, &item.kind);
        require(usize::from(port) < ports.len(), E::NoSuchPort)?;
        require(!self.management_only(registry, end), E::NoSuchPort)?;
        let vlan = vlan.filter(|&v| v != SHARED_VLAN);
        if let Some(v) = vlan {
            require(self.vlan(v).is_some(), E::UnknownVlan)?;
        }
        let tags = &mut self.gear.get_mut(&gear).ok_or(E::NoSuchGear)?.port_vlan;
        let was = tags.get(&port).copied();
        require(was != vlan, E::NothingToDo)?;
        match vlan {
            Some(v) => tags.insert(port, v),
            None => tags.remove(&port),
        };
        Ok(())
    }

    /// Sets what a cable between switches or to a router carries, or lets it
    /// carry all.
    pub(crate) fn set_trunk(&mut self, link: u32, trunk: Option<Trunk>) -> Result<(), E> {
        require(self.net_level == Complexity::Expert, E::NetworkNotExpert)?;
        let between = {
            let l = self.link(link).ok_or(E::UnknownLink)?;
            let switch = |end: End| match end {
                End::Net { gear, .. } => self.item(gear).is_some_and(|g| g.kind.is_switch()),
                _ => false,
            };
            switch(l.a) && switch(l.b)
        };
        require(between, E::NotATrunk)?;
        if let Some(t) = &trunk {
            require(
                t.allowed.iter().all(|&v| self.vlan(v).is_some()) && self.vlan(t.native).is_some(),
                E::UnknownVlan,
            )?;
        }
        let l = self.links.get_mut(&link).ok_or(E::UnknownLink)?;
        require(l.trunk != trunk, E::NothingToDo)?;
        l.trunk = trunk;
        Ok(())
    }

    /// Whether the cables from a device to the internet carry a VLAN: the
    /// cable that does not, if there is one.
    pub fn blocked_by(&self, network: &Network, from: Option<u32>, vlan: u16) -> Option<u32> {
        let mut at = from;
        while let Some(gear) = at {
            let &(cable, next) = network.toward.get(&gear)?;
            let carried = self.link(cable).is_none_or(|l| {
                l.trunk
                    .as_ref()
                    .is_none_or(|t| t.native == vlan || t.allowed.contains(&vlan))
            });
            if !carried {
                return Some(cable);
            }
            at = next;
        }
        None
    }

    /// At the expert level, whether a controller's port is in a management
    /// VLAN that the way out carries.
    pub(super) fn controller_vlan_fits(&self, network: &Network, switch: u32, port: u16) -> bool {
        if self.net_level != Complexity::Expert {
            return true;
        }
        let vlan = self.port_vlan(switch, port);
        self.vlan_purpose(vlan) == Some(VlanPurpose::Management)
            && self.blocked_by(network, Some(switch), vlan).is_none()
    }

    /// Takes machines off the network that are in the wrong VLAN or behind a
    /// trunk that does not carry theirs, and finds those that see another's
    /// traffic.
    pub(super) fn apply_vlans(&self, registry: &Registry, network: &mut Network) {
        if !self.vlans_matter() {
            return;
        }
        let expert = self.net_level == Complexity::Expert;
        let machines: Vec<u32> = network
            .toward
            .keys()
            .copied()
            .filter(|&g| self.item(g).is_some_and(|i| !i.kind.is_switch()))
            .collect();
        let mut cut = Vec::new();
        for gear in machines {
            let Some(&(cable, parent)) = network.toward.get(&gear) else {
                continue;
            };
            // Its VLAN is that of the port it is cabled to.
            let vlan = self
                .link(cable)
                .and_then(|l| {
                    [l.a, l.b].into_iter().find_map(|end| match end {
                        End::Net { gear: g, port } if Some(g) == parent => {
                            Some(self.port_vlan(g, port))
                        }
                        _ => None,
                    })
                })
                .unwrap_or(SHARED_VLAN);
            network.vlan_of.insert(gear, vlan);
            let fault = if let Some(t) = self.tenant(gear).filter(|t| t.vlan != vlan) {
                Some(VlanFault::Wrong {
                    has: vlan,
                    wants: t.vlan,
                })
            } else if expert {
                self.blocked_by(network, parent, vlan)
                    .map(|cable| VlanFault::Blocked { cable, vlan })
            } else {
                None
            };
            if let Some(fault) = fault {
                network.vlan_faults.insert(gear, fault);
                cut.push(gear);
            }
        }
        for gear in cut {
            network.online.remove(&gear);
            network.toward.remove(&gear);
            network.managed.remove(&gear);
        }
        self.apply_ranges(network);
        // Who shares a VLAN with someone else's machines.
        let mut by_vlan: BTreeMap<u16, Vec<u32>> = BTreeMap::new();
        for (&gear, &vlan) in &network.vlan_of {
            if network.online.contains_key(&gear) {
                by_vlan.entry(vlan).or_default().push(gear);
            }
        }
        for (vlan, gears) in by_vlan {
            let purpose = self.vlan_purpose(vlan);
            let management = expert && purpose == Some(VlanPurpose::Management);
            for &gear in &gears {
                let Some(me) = self.tenant(gear) else {
                    continue;
                };
                let others = gears.iter().any(|&other| {
                    other != gear && self.tenant(other).is_none_or(|t| t.client != me.client)
                });
                if others || management {
                    network.leaks.insert(gear);
                }
            }
        }
        let _ = registry;
    }
}

/// A VLAN's name is short and not blank.
fn good_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= VLAN_NAME_LEN
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}
