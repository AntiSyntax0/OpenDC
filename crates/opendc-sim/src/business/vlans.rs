//! Keeping clients apart on VLANs: which client sits in which, who sees
//! another's traffic, and the move of clients that came before.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::ProductKind;

use super::{Business, Client, ClientState};
use crate::CommandError as E;
use crate::plant::{End, MANAGEMENT_VLAN, MOST_VLAN, Plant, SHARED_VLAN, Tenant, VlanPurpose};

/// How much a client who sees another's traffic is upset in a day.
pub const LEAK_UPSET: i64 = 40;

/// The first number given to a VLAN made for a client.
const FIRST_CLIENT_VLAN: u16 = 10;

impl Client {
    /// Whether a client has machines that must be kept from the rest.
    pub fn kept_apart(&self) -> bool {
        matches!(
            self.terms.product,
            ProductKind::Colo | ProductKind::Dedicated
        )
    }
}

impl Business {
    /// The machines of a client who is kept apart.
    fn machines_of(&self, plant: &Plant, client: &Client) -> Vec<u32> {
        match client.terms.product {
            ProductKind::Colo => plant.client_gear(client.number).map(|(id, _)| id).collect(),
            ProductKind::Dedicated => client.host.into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Tells the plant where each client who is kept apart belongs.
    pub(crate) fn sync_tenants(&self, plant: &mut Plant) {
        let mut tenants = BTreeMap::new();
        for client in self.clients.values() {
            let wanted = matches!(client.state, ClientState::Setup | ClientState::Active);
            if !(wanted && client.kept_apart()) {
                continue;
            }
            let vlan = client.vlan.unwrap_or(SHARED_VLAN);
            for gear in self.machines_of(plant, client) {
                tenants.insert(
                    gear,
                    Tenant {
                        client: client.number,
                        vlan,
                    },
                );
            }
        }
        if plant.tenants != tenants {
            plant.set_tenants(tenants);
        }
    }

    /// Tells the plant what each client's machine is reached for, so that
    /// the rules of routers and firewalls can be weighed.
    pub(crate) fn sync_services(&self, registry: &opendc_data::Registry, plant: &mut Plant) {
        let mut services = BTreeMap::new();
        for client in self.clients.values() {
            if !matches!(client.state, ClientState::Setup | ClientState::Active) {
                continue;
            }
            let service = crate::plant::NetService::of_role(self.role_for(registry, &client.terms));
            let machines: Vec<u32> = match client.terms.product {
                ProductKind::Colo => plant.client_gear(client.number).map(|(id, _)| id).collect(),
                _ => client.host.into_iter().collect(),
            };
            for gear in machines {
                services.entry(gear).or_insert(service);
            }
        }
        plant.set_services(services);
    }

    pub(crate) fn set_client_vlan(
        &mut self,
        plant: &mut Plant,
        client: u32,
        vlan: Option<u16>,
    ) -> Result<(), E> {
        if !plant.vlans_matter() {
            return Err(E::NetworkNotEngineer);
        }
        let vlan = vlan.filter(|&v| v != SHARED_VLAN);
        if let Some(v) = vlan {
            let purpose = plant.vlan_purpose(v).ok_or(E::UnknownVlan)?;
            if purpose == VlanPurpose::Management {
                return Err(E::UnknownVlan);
            }
        }
        let found = self.clients.get_mut(&client).ok_or(E::UnknownClient)?;
        if !found.kept_apart() {
            return Err(E::NotKeptApart);
        }
        if found.vlan == vlan {
            return Err(E::NothingToDo);
        }
        found.vlan = vlan;
        self.sync_tenants(plant);
        Ok(())
    }

    /// The clients that the next move would give a VLAN of their own.
    pub fn clients_to_separate(&self, plant: &Plant) -> usize {
        self.clients
            .values()
            .filter(|c| self.needs_own_vlan(plant, c))
            .count()
    }

    fn needs_own_vlan(&self, plant: &Plant, client: &Client) -> bool {
        let live = matches!(client.state, ClientState::Setup | ClientState::Active);
        live && client.kept_apart()
            && client.vlan.is_none()
            && !self.machines_of(plant, client).is_empty()
    }

    /// Gives each client who is kept apart a VLAN of their own, puts their
    /// ports in it, and server controllers in the management VLAN.
    pub(crate) fn separate_clients(&mut self, registry: &opendc_data::Registry, plant: &mut Plant) {
        let numbers: Vec<u32> = self
            .clients
            .values()
            .filter(|c| self.needs_own_vlan(plant, c))
            .map(|c| c.number)
            .collect();
        let mut next = FIRST_CLIENT_VLAN;
        for number in numbers {
            while plant.vlan(next).is_some() {
                next += 1;
            }
            if next > MOST_VLAN {
                break;
            }
            let Some(client) = self.clients.get(&number) else {
                continue;
            };
            let name: String = client
                .name
                .chars()
                .take(crate::plant::VLAN_NAME_LEN)
                .collect();
            let machines = self.machines_of(plant, client);
            if plant.make_vlan(next, &name, VlanPurpose::Client).is_err() {
                continue;
            }
            for gear in machines {
                plant.tag_ports_toward(registry, gear, next);
            }
            if let Some(client) = self.clients.get_mut(&number) {
                client.vlan = Some(next);
            }
        }
        plant.tag_controllers(registry, MANAGEMENT_VLAN);
        self.sync_tenants(plant);
    }

    /// Notes at a sample who sees another's traffic.
    pub(super) fn note_leaks(&mut self, plant: &Plant, leaks: &BTreeSet<u32>) {
        for gear in leaks {
            if let Some(tenant) = plant.tenant(*gear) {
                self.leaking.insert(tenant.client);
            }
        }
    }

    pub fn leaking(&self, client: u32) -> bool {
        self.leaking.contains(&client)
    }
}

impl Plant {
    /// Makes a VLAN without asking about the level.
    pub(crate) fn make_vlan(
        &mut self,
        number: u16,
        name: &str,
        purpose: VlanPurpose,
    ) -> Result<(), E> {
        self.create_vlan(number, name, purpose)
    }

    /// Puts the ports that a machine's data cables go to in a VLAN.
    pub(crate) fn tag_ports_toward(
        &mut self,
        registry: &opendc_data::Registry,
        machine: u32,
        vlan: u16,
    ) {
        let ports: Vec<(u32, u16)> = self
            .links()
            .filter(|(_, l)| l.works() || l.installed)
            .filter_map(|(_, l)| match (l.a, l.b) {
                (
                    End::Net { gear, port },
                    End::Net {
                        gear: far,
                        port: there,
                    },
                ) if gear == machine => Some((far, there, End::Net { gear, port })),
                (
                    End::Net {
                        gear: far,
                        port: there,
                    },
                    End::Net { gear, port },
                ) if gear == machine => Some((far, there, End::Net { gear, port })),
                _ => None,
            })
            .filter(|&(_, _, near)| !self.management_only(registry, near))
            .map(|(far, there, _)| (far, there))
            .collect();
        for (gear, port) in ports {
            let _ = self.set_port_vlan(registry, gear, port, Some(vlan));
        }
    }

    /// Puts the switch ports that server controllers are cabled to in the
    /// management VLAN.
    pub(crate) fn tag_controllers(&mut self, registry: &opendc_data::Registry, vlan: u16) {
        let mut ports: Vec<(u32, u16)> = Vec::new();
        for (_, l) in self.links() {
            for (near, far) in [(l.a, l.b), (l.b, l.a)] {
                if let (End::Net { .. }, End::Net { gear, port }) = (near, far)
                    && self.management_only(registry, near)
                {
                    ports.push((gear, port));
                }
            }
        }
        for (gear, port) in ports {
            let _ = self.set_port_vlan(registry, gear, port, Some(vlan));
        }
    }
}
