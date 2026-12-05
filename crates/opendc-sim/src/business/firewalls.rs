//! Firewalls for clients: managed firewalls sold as an add-on, which take
//! filtering on a firewall in front of the client, and clients who require
//! their traffic to pass a firewall at all.

use std::collections::BTreeMap;

use opendc_data::Registry;

use super::{Business, Client, ClientState, Ground};
use crate::plant::{Network, Plant};

/// What a day without a firewall that a client requires upsets them by.
pub const NO_FIREWALL_UPSET: i64 = 30;
/// What a day of a managed firewall that does not protect upsets a client by.
pub const UNPROTECTED_UPSET: i64 = 20;
/// The dice of who requires a firewall, besides the client's number.
const REQUIRE_SALT: u64 = 0x5EC0_0100;

/// What is wrong with a client's firewall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirewallTrouble {
    /// They require a firewall and none is on their way out.
    Missing,
    /// Their managed firewall has no firewall in front of them to run on.
    NoDevice,
    /// The firewall in front of them has not enough filtering left: its
    /// number, and the Mb/s asked of it in all.
    Short { device: u32, asked: u64 },
}

impl Business {
    /// Gives a client an add-on, for tests.
    #[doc(hidden)]
    pub fn pretend_addon(&mut self, client: u32, addon: opendc_data::Id) {
        if let Some(c) = self.clients.get_mut(&client) {
            c.addons.push(addon);
        }
    }

    /// Has a client require a firewall, for tests.
    #[doc(hidden)]
    pub fn pretend_needs_firewall(&mut self, client: u32) {
        if let Some(c) = self.clients.get_mut(&client) {
            c.terms.needs_firewall = true;
        }
    }

    /// The filtering a client's managed firewall add-ons take, in Mb/s.
    pub fn managed_firewall_mbps(&self, registry: &Registry, client: &Client) -> u32 {
        client
            .addons
            .iter()
            .filter_map(|a| registry.addon.get(a))
            .map(|a| a.spec.firewall_mbps)
            .sum()
    }

    /// Whether a new client of this kind requires a firewall. Rolled on the
    /// security dice, so that nothing else in the game moves.
    pub(super) fn requires_firewall(&self, percent: u8) -> bool {
        percent > 0 && self.roll(REQUIRE_SALT + u64::from(self.numbered), 100) < u32::from(percent)
    }

    /// The first working firewall made for it on a machine's way out.
    fn firewall_for(
        registry: &Registry,
        plant: &Plant,
        network: &Network,
        gear: u32,
    ) -> Option<u32> {
        plant
            .filters_on_way(registry, network, gear)
            .into_iter()
            .find(|&d| plant.is_firewall(registry, d) && plant.filter_mbps(registry, d) > 0)
    }

    /// Clients whose firewall is wrong, and why.
    pub fn firewall_troubles(
        &self,
        registry: &Registry,
        plant: &Plant,
        network: &Network,
    ) -> BTreeMap<u32, FirewallTrouble> {
        let mut found = BTreeMap::new();
        // What each firewall has been asked for so far, by its clients in
        // the order they came.
        let mut asked: BTreeMap<u32, u64> = BTreeMap::new();
        for client in self.clients.values() {
            if client.state != ClientState::Active {
                continue;
            }
            let Some(gear) = super::security::machine_of(plant, client) else {
                continue;
            };
            if !network.online.contains_key(&gear) {
                continue;
            }
            let firewall = Self::firewall_for(registry, plant, network, gear);
            let want = u64::from(self.managed_firewall_mbps(registry, client));
            if want > 0 {
                match firewall {
                    None => {
                        found.insert(client.number, FirewallTrouble::NoDevice);
                        continue;
                    }
                    Some(device) => {
                        let sum = asked.entry(device).or_default();
                        *sum += want;
                        if *sum > plant.filter_mbps(registry, device) {
                            found.insert(
                                client.number,
                                FirewallTrouble::Short {
                                    device,
                                    asked: *sum,
                                },
                            );
                            continue;
                        }
                    }
                }
            }
            if client.terms.needs_firewall && firewall.is_none() {
                found.insert(client.number, FirewallTrouble::Missing);
            }
        }
        found
    }

    /// Whether a client's managed firewall protects them now.
    pub fn managed_protects(
        &self,
        registry: &Registry,
        plant: &Plant,
        network: &Network,
        client: u32,
    ) -> bool {
        self.client(client).is_some_and(|c| {
            self.managed_firewall_mbps(registry, c) > 0
                && !self
                    .firewall_troubles(registry, plant, network)
                    .contains_key(&client)
        })
    }

    /// A day of what wrong firewalls cost: clients without the firewall they
    /// require, or whose managed firewall does not protect them, are upset.
    pub(super) fn firewall_day(&mut self, ground: &mut Ground<'_>, network: &Network) {
        let troubles = self.firewall_troubles(ground.registry, ground.plant, network);
        for (client, trouble) in troubles {
            let by = match trouble {
                FirewallTrouble::Missing => NO_FIREWALL_UPSET,
                FirewallTrouble::NoDevice | FirewallTrouble::Short { .. } => UNPROTECTED_UPSET,
            };
            self.upset_client(client, by);
        }
    }
}
