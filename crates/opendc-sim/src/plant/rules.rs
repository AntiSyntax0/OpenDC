//! The rule lists of routers and firewalls: in order, each rule lets the
//! traffic of a VLAN and a service through or stops it, and the first that
//! fits is the one that counts. Traffic that no rule fits passes.
//!
//! A list whose first rule for everything stops it is on its guard: only what
//! is let through before it passes, so break-ins and abuse are stopped there.
//! A device whose list was never changed follows one made from what the
//! clients buy, which is what the technician always has.

use std::borrow::Cow;
use std::collections::BTreeSet;

use opendc_data::Registry;
use opendc_data::defs::Role;
use serde::{Deserialize, Serialize};

use super::{Network, Plant, SHARED_VLAN, VlanFault};
use crate::{CommandError as E, Complexity};

/// The most rules a device can hold.
pub const MOST_RULES: usize = 32;

/// What a client's machine is reached for, as rules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum NetService {
    Web,
    Mail,
    Game,
    /// Logging in from afar, which whole servers and space in a rack need.
    Ssh,
    Database,
}

impl NetService {
    pub const ALL: [Self; 5] = [Self::Web, Self::Mail, Self::Game, Self::Ssh, Self::Database];

    /// What a machine that runs a system of this role is reached for.
    pub fn of_role(role: Option<Role>) -> Self {
        match role {
            Some(Role::Web | Role::Cloud) => Self::Web,
            Some(Role::Mail) => Self::Mail,
            Some(Role::Game) => Self::Game,
            Some(Role::Database) => Self::Database,
            Some(Role::BareMetal | Role::Hypervisor | Role::Storage) | None => Self::Ssh,
        }
    }

    /// A short name, for language keys.
    pub fn name(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Mail => "mail",
            Self::Game => "game",
            Self::Ssh => "ssh",
            Self::Database => "database",
        }
    }
}

/// One rule. `None` fits any VLAN, or any service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub vlan: Option<u16>,
    pub service: Option<NetService>,
    pub allow: bool,
}

impl Rule {
    pub fn fits(self, vlan: u16, service: NetService) -> bool {
        self.vlan.is_none_or(|v| v == vlan) && self.service.is_none_or(|s| s == service)
    }

    /// Whether it fits everything.
    pub fn is_catch_all(self) -> bool {
        self.vlan.is_none() && self.service.is_none()
    }
}

/// The first rule of a list that fits, by its place in the list.
pub fn first_fit(rules: &[Rule], vlan: u16, service: NetService) -> Option<usize> {
    rules.iter().position(|r| r.fits(vlan, service))
}

/// Whether a list stops everything it does not let through: its first rule
/// for everything stops it.
pub fn on_guard(rules: &[Rule]) -> bool {
    rules
        .iter()
        .find(|r| r.is_catch_all())
        .is_some_and(|r| !r.allow)
}

impl Plant {
    /// Whether a device carries a rule list: routers and firewalls.
    pub fn has_rules(&self, registry: &Registry, gear: u32) -> bool {
        self.switch_spec(registry, gear)
            .is_some_and(|s| s.filter_gbps.is_some())
    }

    /// The machines of clients and what they are reached for.
    pub fn services(&self) -> impl Iterator<Item = (u32, NetService)> + '_ {
        self.services.iter().map(|(&g, &s)| (g, s))
    }

    pub(crate) fn set_services(&mut self, services: std::collections::BTreeMap<u32, NetService>) {
        if self.services != services {
            self.services = services;
        }
    }

    /// Sets what a machine is reached for, for tests.
    #[doc(hidden)]
    pub fn pretend_service(&mut self, gear: u32, service: NetService) {
        self.services.insert(gear, service);
    }

    /// The list that follows what clients buy: each VLAN and service in use
    /// let through, then everything else stopped. At the technician level
    /// VLANs are not told apart.
    pub fn automatic_rules(&self) -> Vec<Rule> {
        let vlans = self.vlans_matter();
        let mut wanted: BTreeSet<(Option<u16>, NetService)> = BTreeSet::new();
        for (&gear, &service) in &self.services {
            let vlan = vlans.then(|| self.tenant(gear).map_or(SHARED_VLAN, |t| t.vlan));
            wanted.insert((vlan, service));
        }
        // Too many to list each VLAN: each service from any VLAN.
        if wanted.len() >= MOST_RULES {
            wanted = wanted.into_iter().map(|(_, s)| (None, s)).collect();
        }
        let mut rules: Vec<Rule> = wanted
            .into_iter()
            .map(|(vlan, service)| Rule {
                vlan,
                service: Some(service),
                allow: true,
            })
            .collect();
        rules.push(Rule {
            vlan: None,
            service: None,
            allow: false,
        });
        rules
    }

    /// Whether a device follows the automatic list.
    pub fn rules_automatic(&self, gear: u32) -> bool {
        self.net_level == Complexity::Technician
            || self.item(gear).is_none_or(|g| g.rules.is_none())
    }

    /// The rules a device works by.
    pub fn rules_of(&self, gear: u32) -> Cow<'_, [Rule]> {
        match self.item(gear).and_then(|g| g.rules.as_ref()) {
            Some(rules) if self.net_level != Complexity::Technician => Cow::Borrowed(rules),
            _ => Cow::Owned(self.automatic_rules()),
        }
    }

    /// Gives a router or firewall its own list, or with none has it follow
    /// the automatic one.
    pub(crate) fn set_rules(
        &mut self,
        registry: &Registry,
        gear: u32,
        rules: Option<Vec<super::rules::Rule>>,
    ) -> Result<(), E> {
        if self.net_level == Complexity::Technician {
            return Err(E::NetworkNotEngineer);
        }
        if self.item(gear).is_none() {
            return Err(E::NoSuchGear);
        }
        if !self.has_rules(registry, gear) {
            return Err(E::NoRuleList);
        }
        if let Some(list) = &rules {
            if list.len() > MOST_RULES {
                return Err(E::TooManyRules);
            }
            if list
                .iter()
                .filter_map(|r| r.vlan)
                .any(|v| self.vlan(v).is_none())
            {
                return Err(E::UnknownVlan);
            }
        }
        let item = self.gear.get_mut(&gear).ok_or(E::NoSuchGear)?;
        if item.rules == rules {
            return Err(E::NothingToDo);
        }
        item.rules = rules;
        Ok(())
    }

    /// The routers and firewalls on a device's way out, nearest first.
    pub fn filters_on_way(&self, registry: &Registry, network: &Network, gear: u32) -> Vec<u32> {
        let mut found = Vec::new();
        let mut at = network.toward.get(&gear).and_then(|w| w.1);
        while let Some(device) = at {
            if self.has_rules(registry, device) {
                found.push(device);
            }
            at = network.toward.get(&device).and_then(|w| w.1);
        }
        found
    }

    /// Whether a router or firewall that is working and on its guard stands
    /// between a device and the internet.
    pub fn is_guarded(&self, registry: &Registry, network: &Network, gear: u32) -> bool {
        self.filters_on_way(registry, network, gear)
            .into_iter()
            .any(|d| self.filter_mbps(registry, d) > 0 && on_guard(&self.rules_of(d)))
    }

    /// Takes off the network the machines whose service a rule on their way
    /// stops.
    pub(super) fn apply_rules(&self, registry: &Registry, network: &mut Network) {
        if self.services.is_empty() {
            return;
        }
        let mut cut = Vec::new();
        for (&gear, &service) in &self.services {
            if !network.online.contains_key(&gear) {
                continue;
            }
            let vlan = network.vlan_of.get(&gear).copied().unwrap_or(SHARED_VLAN);
            for device in self.filters_on_way(registry, network, gear) {
                let rules = self.rules_of(device);
                if let Some(at) = first_fit(&rules, vlan, service)
                    && !rules[at].allow
                {
                    cut.push((
                        gear,
                        VlanFault::Denied {
                            device,
                            rule: at as u16,
                        },
                    ));
                    break;
                }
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
