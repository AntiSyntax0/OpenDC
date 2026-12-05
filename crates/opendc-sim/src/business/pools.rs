//! Pools of servers: what system they run, how far they are oversold and how
//! much room they have left.

use opendc_data::defs::{LicenceUnit, ProductKind, RaidLevel, Role, Sizing};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Client, PlanTerms};
use crate::command::valid_name;
use crate::plant::{End, Kind, Network, Place, Plant};
use crate::{CommandError as E, Money, server};

pub const MAX_POOLS: usize = 30;
/// The furthest anything can be oversold, in percent of what there is.
pub const MAX_OVERSELL: u16 = 1600;

/// How much of what a pool has may be sold, in percent. At 100, everything
/// sold really exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Oversell {
    pub cpu: u16,
    pub memory: u16,
    pub disk: u16,
}

impl Default for Oversell {
    fn default() -> Self {
        Self {
            cpu: 100,
            memory: 100,
            disk: 100,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    pub number: u32,
    pub name: String,
    /// The operating system its servers run.
    pub system: Id,
    pub oversell: Oversell,
    /// How the drives of each server are joined, as far as it and the system
    /// can.
    pub raid: Option<RaidLevel>,
    /// Whether each array keeps a drive standing by.
    pub hot_spare: bool,
}

/// A server that belongs to a pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub pool: u32,
    /// Minutes of installing its system still to do. It only goes on while the
    /// server is online.
    pub install_left: u16,
    pub cores: u32,
    pub threads: u32,
    pub memory_gb: u32,
    /// All the solid state space, NVMe included.
    pub ssd_gb: u32,
    pub hdd_gb: u32,
    /// How much of the solid state space is on NVMe drives.
    #[serde(default)]
    pub nvme_gb: u32,
    pub port_mbps: u32,
    /// The compute score of all its processors, as cooled and fed.
    pub compute: u32,
    /// The AI score of the accelerator cards in each of its servers, as
    /// cooled and linked.
    #[serde(default)]
    pub ai: u32,
    /// What the system's own RAID keeps for itself.
    /// Space in arrays that hold only backups, which is not sold.
    #[serde(default)]
    pub backup_ssd_gb: u32,
    #[serde(default)]
    pub backup_hdd_gb: u32,
    pub raid_memory_gb: u8,
    pub raid_threads: u8,
    /// Servers in its case, and how many of them have a network cable. The
    /// amounts above are for all of them together.
    pub nodes: u8,
    pub wired: u8,
}

impl Member {
    /// Of an amount for the whole case, what the nodes that can be reached
    /// have between them.
    fn reachable(&self, amount: u64) -> u64 {
        if self.nodes <= 1 {
            amount
        } else {
            amount * u64::from(self.wired) / u64::from(self.nodes)
        }
    }

    /// Whether something of this size fits inside one of its nodes.
    pub(super) fn fits_a_node(&self, wanted: Resources) -> bool {
        let nodes = u32::from(self.nodes.max(1));
        nodes == 1
            || (wanted.memory_mb <= u64::from(self.memory_gb / nodes) * 1024
                && wanted.nvme_gb <= u64::from(self.nvme_gb / nodes)
                && wanted.ssd_gb <= u64::from(self.ssd_gb / nodes)
                && wanted.hdd_gb <= u64::from(self.hdd_gb / nodes))
    }

    /// Whole-server clients it can take.
    pub fn places(&self) -> u8 {
        if self.nodes <= 1 { 1 } else { self.wired }
    }
}

/// How many nodes of a server have a cable in one of their ports.
fn wired_nodes(registry: &Registry, plant: &Plant, gear: u32) -> u8 {
    let Some(item) = plant.item(gear) else {
        return 0;
    };
    let Kind::Server { design, .. } = &item.kind else {
        return 0;
    };
    let nodes = crate::plant::nodes_of(registry, design);
    if nodes <= 1 {
        return 1;
    }
    let ports = crate::plant::device_ports(registry, &item.kind);
    let shared = ports.iter().filter(|p| !p.management).count();
    let each = (shared / usize::from(nodes)).max(1);
    let mut cabled = vec![false; usize::from(nodes)];
    for (_, link) in plant.links() {
        for end in [link.a, link.b] {
            if let End::Net { gear: at, port } = end
                && at == gear
                && link.installed
                && usize::from(port) < shared
                && let Some(node) = cabled.get_mut(usize::from(port) / each)
            {
                *node = true;
            }
        }
    }
    cabled.iter().map(|&c| u8::from(c)).sum()
}

/// Amounts of what clients take up. Processor time is in thousandths of a
/// thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resources {
    pub cpu_milli: u64,
    pub memory_mb: u64,
    /// All the solid state space, NVMe included.
    pub ssd_gb: u64,
    pub hdd_gb: u64,
    /// How much of the solid state space has to be, or is, on NVMe.
    pub nvme_gb: u64,
}

impl Resources {
    /// So much disk, of one kind or the other.
    pub(super) fn disk(gb: u64, solid: bool) -> Self {
        Self {
            ssd_gb: if solid { gb } else { 0 },
            hdd_gb: if solid { 0 } else { gb },
            ..Self::default()
        }
    }

    pub fn add(&mut self, other: Self) {
        self.cpu_milli += other.cpu_milli;
        self.memory_mb += other.memory_mb;
        self.ssd_gb += other.ssd_gb;
        self.hdd_gb += other.hdd_gb;
        self.nvme_gb += other.nvme_gb;
    }

    pub(super) fn fits(self, taken: Self, room: Self) -> bool {
        taken.cpu_milli + self.cpu_milli <= room.cpu_milli
            && taken.memory_mb + self.memory_mb <= room.memory_mb
            && taken.nvme_gb + self.nvme_gb <= room.nvme_gb
            && taken.ssd_gb + self.ssd_gb <= room.ssd_gb
            && taken.hdd_gb + self.hdd_gb <= room.hdd_gb
    }
}

/// What a client of a plan takes up on a shared server.
pub(super) fn demand_of(registry: &Registry, terms: &PlanTerms) -> Resources {
    demand_for(registry, terms.service.as_ref(), &terms.size)
}

/// What something of a size takes up on a shared server: an account of a
/// service, or what the size itself says.
pub(super) fn demand_for(registry: &Registry, service: Option<&Id>, size: &Sizing) -> Resources {
    let (cpu_milli, memory_mb) = match service {
        Some(service) => registry.service_type.get(service).map_or((0, 0), |s| {
            (u64::from(s.spec.thread_milli), u64::from(s.spec.memory_mb))
        }),
        None => (
            u64::from(size.cores) * 1000,
            u64::from(size.memory_gb) * 1024,
        ),
    };
    Resources {
        cpu_milli,
        memory_mb,
        ssd_gb: size.solid_gb().into(),
        hdd_gb: size.hdd_gb.into(),
        nvme_gb: size.nvme_gb.into(),
    }
}

/// Where a client would go.
pub(super) struct Lodging {
    pub host: u32,
    /// The server that holds their backups, the space and whether it is on
    /// solid state drives.
    pub backup: Option<(u32, u32, bool)>,
}

impl Business {
    pub fn pools(&self) -> &[Pool] {
        &self.pools
    }

    pub fn pool(&self, number: u32) -> Option<&Pool> {
        self.pools.iter().find(|p| p.number == number)
    }

    pub fn members(&self) -> impl Iterator<Item = (u32, &Member)> {
        self.members.iter().map(|(&g, m)| (g, m))
    }

    pub fn member(&self, gear: u32) -> Option<&Member> {
        self.members.get(&gear)
    }

    /// The role of pool a plan is sold from.
    pub fn role_for(&self, registry: &Registry, terms: &PlanTerms) -> Option<Role> {
        match terms.product {
            ProductKind::Dedicated => Some(Role::BareMetal),
            ProductKind::Vps => Some(Role::Hypervisor),
            ProductKind::Service => {
                let service = registry.service_type.get(terms.service.as_ref()?)?;
                Some(service.spec.role)
            }
            ProductKind::Colo => None,
        }
    }

    /// The clients on a server.
    pub fn hosted(&self, gear: u32) -> impl Iterator<Item = &Client> {
        self.clients.values().filter(move |c| c.host == Some(gear))
    }

    /// What the licences of a server's system come to a month.
    pub fn licence_fee(&self, registry: &Registry, gear: u32) -> Money {
        let Some(member) = self.members.get(&gear) else {
            return Money::ZERO;
        };
        let Some(os) = self
            .pool(member.pool)
            .and_then(|p| registry.os.get(&p.system))
        else {
            return Money::ZERO;
        };
        let units = match os.spec.licence {
            LicenceUnit::Server => u64::from(member.nodes.max(1)),
            LicenceUnit::Core => u64::from(member.cores),
            LicenceUnit::Client => {
                (self.hosted(gear).count() + self.contract_units_on(gear)) as u64
            }
            // Whole terabytes, any part counting as one.
            LicenceUnit::Terabyte => [
                member.ssd_gb,
                member.hdd_gb,
                member.backup_ssd_gb,
                member.backup_hdd_gb,
            ]
            .into_iter()
            .map(u64::from)
            .sum::<u64>()
            .div_ceil(1000),
        };
        let units = units.max(u64::from(os.spec.licence_min));
        Money::from_cents(os.spec.fee_cents.saturating_mul(units as i64))
    }

    /// What may be sold on a server, with its pool's overselling.
    pub fn room_on(&self, registry: &Registry, gear: u32) -> Resources {
        let Some(member) = self.members.get(&gear) else {
            return Resources::default();
        };
        let Some(pool) = self.pool(member.pool) else {
            return Resources::default();
        };
        let os = registry.os.get(&pool.system);
        let kept = os.map_or(0, |o| o.spec.memory_gb);
        let shared = os.map_or(100, |o| o.spec.memory_percent);
        let over = |amount: u64, percent: u16| member.reachable(amount) * u64::from(percent) / 100;
        let oversell = pool.oversell;
        // Each node runs a system of its own.
        let nodes = u32::from(member.nodes.max(1));
        Resources {
            cpu_milli: over(
                u64::from(
                    member
                        .threads
                        .saturating_sub(u32::from(member.raid_threads) * nodes),
                ) * 1000,
                oversell.cpu,
            ),
            memory_mb: over(
                u64::from(
                    member
                        .memory_gb
                        .saturating_sub((kept + u32::from(member.raid_memory_gb)) * nodes),
                ) * 1024
                    * u64::from(shared)
                    / 100,
                oversell.memory,
            ),
            ssd_gb: over(member.ssd_gb.into(), oversell.disk),
            hdd_gb: over(member.hdd_gb.into(), oversell.disk),
            nvme_gb: over(member.nvme_gb.into(), oversell.disk),
        }
    }

    /// What has been sold on a server, backups included.
    pub fn taken_on(&self, registry: &Registry, gear: u32) -> Resources {
        let mut taken = Resources::default();
        for client in self.clients.values() {
            if client.host == Some(gear) && client.terms.product != ProductKind::Dedicated {
                taken.add(demand_of(registry, &client.terms));
            }
            if let Some((at, gb, solid)) = client.backup
                && at == gear
                && !self.keeps_backups_apart(gear)
            {
                taken.add(Resources::disk(gb.into(), solid));
            }
        }
        taken.add(self.reserved_on(registry, gear));
        taken
    }

    /// What a pool has and has sold, over the servers that are mounted.
    pub fn pool_figures(
        &self,
        registry: &Registry,
        plant: &Plant,
        pool: u32,
    ) -> (Resources, Resources) {
        let mut room = Resources::default();
        let mut taken = Resources::default();
        for (&gear, member) in &self.members {
            if member.pool == pool && mounted(plant, gear) {
                room.add(self.room_on(registry, gear));
                taken.add(self.taken_on(registry, gear));
            }
        }
        (room, taken)
    }

    /// Whether a server has nobody on it and could take a whole-server client.
    pub fn suits_dedicated(&self, gear: u32, size: &Sizing) -> bool {
        let Some(m) = self.members.get(&gear) else {
            return false;
        };
        let nodes = u32::from(m.nodes.max(1));
        let shared = self
            .hosted(gear)
            .any(|c| c.terms.product != ProductKind::Dedicated);
        // Whole servers go to contracts as well.
        let tenants = self.hosted(gear).count() + self.contract_units_on(gear);
        m.cores / nodes >= size.cores
            && m.memory_gb / nodes >= size.memory_gb
            && m.nvme_gb / nodes >= size.nvme_gb
            && m.ssd_gb / nodes >= size.solid_gb()
            && m.hdd_gb / nodes >= size.hdd_gb
            && m.port_mbps >= size.port_mbps
            && m.ai >= size.ai_score
            && !shared
            && tenants < usize::from(m.places())
    }

    /// Whether a server has arrays for backups. It then keeps them nowhere
    /// else.
    pub fn keeps_backups_apart(&self, gear: u32) -> bool {
        self.members
            .get(&gear)
            .is_some_and(|m| m.backup_ssd_gb > 0 || m.backup_hdd_gb > 0)
    }

    /// The gigabytes of backups kept on a server, on solid state or hard
    /// disks.
    pub fn backups_on(&self, gear: u32, solid: bool) -> u64 {
        let clients = self.clients.values().filter_map(|c| c.backup);
        clients
            .chain(self.contract_backups())
            .filter(|&(at, _, s)| at == gear && s == solid)
            .map(|(_, gb, _)| u64::from(gb))
            .sum()
    }

    /// Whether a server's backup arrays have room for this much more.
    fn array_room(&self, gear: u32, gb: u32, solid: bool) -> bool {
        let Some(member) = self.members.get(&gear) else {
            return false;
        };
        let room = if solid {
            member.backup_ssd_gb
        } else {
            member.backup_hdd_gb
        };
        // An array that has lost its data takes nothing until it is mended.
        let broken = self
            .faults_on(gear)
            .any(|(_, f)| f.backup && f.lost && !f.swapped);
        room > 0 && !broken && self.backups_on(gear, solid) + u64::from(gb) <= u64::from(room)
    }

    /// A place for the backups of someone served from `host`: a backup array,
    /// or a server of a storage pool, with the room. Another machine comes
    /// before their own, and hard disks before solid state.
    pub(super) fn backup_place(
        &self,
        registry: &Registry,
        plant: &Plant,
        gb: u32,
        host: Option<u32>,
    ) -> Option<(u32, bool)> {
        self.backup_place_apart(registry, plant, gb, 0, host)
    }

    /// As [`Business::backup_place`], but not in the pool numbered `apart`.
    pub(super) fn backup_place_apart(
        &self,
        registry: &Registry,
        plant: &Plant,
        gb: u32,
        apart: u32,
        host: Option<u32>,
    ) -> Option<(u32, bool)> {
        let elsewhere = [false, true].into_iter().find_map(|solid| {
            let wanted = Resources {
                ssd_gb: if solid { gb.into() } else { 0 },
                hdd_gb: if solid { 0 } else { gb.into() },
                ..Resources::default()
            };
            self.members.iter().find_map(|(&gear, member)| {
                if member.pool == apart || Some(gear) == host || !mounted(plant, gear) {
                    return None;
                }
                let fits = if self.keeps_backups_apart(gear) {
                    self.array_room(gear, gb, solid)
                } else {
                    let storage = self
                        .pool(member.pool)
                        .and_then(|p| registry.os.get(&p.system))
                        .is_some_and(|o| o.spec.role == Role::Storage);
                    storage
                        && wanted.fits(self.taken_on(registry, gear), self.room_on(registry, gear))
                };
                fits.then_some((gear, solid))
            })
        });
        // Their own machine will do if nowhere else will.
        elsewhere.or_else(|| {
            let host = host?;
            let own = self.members.get(&host)?;
            [false, true]
                .into_iter()
                .find(|&solid| own.pool != apart && self.array_room(host, gb, solid))
                .map(|solid| (host, solid))
        })
    }

    /// Whether anywhere could keep these backups for a new client of a pool.
    pub(super) fn room_for_backup(
        &self,
        registry: &Registry,
        plant: &Plant,
        gb: u32,
        pool: Option<u32>,
    ) -> bool {
        self.backup_place(registry, plant, gb, None).is_some()
            || self.members.iter().any(|(&gear, m)| {
                Some(m.pool) == pool
                    && mounted(plant, gear)
                    && [false, true]
                        .into_iter()
                        .any(|solid| self.array_room(gear, gb, solid))
            })
    }

    /// The best place in a plan's pool for one more client with these add-ons.
    pub(super) fn lodging(
        &self,
        registry: &Registry,
        plant: &Plant,
        terms: &PlanTerms,
        addons: &[Id],
    ) -> Option<Lodging> {
        let pool = terms.pool?;
        let percent: u32 = addons
            .iter()
            .filter_map(|id| registry.addon.get(id))
            .map(|a| u32::from(a.spec.backup_percent))
            .sum();
        let gb = terms.size.disk_gb().saturating_mul(percent) / 100;
        let best = |suits: &dyn Fn(u32) -> bool| {
            let candidates = self
                .members
                .iter()
                .filter(|&(&g, m)| m.pool == pool && mounted(plant, g) && suits(g));
            if terms.product == ProductKind::Dedicated {
                // The smallest that will do, ready ones first.
                return candidates
                    .filter(|&(&g, _)| self.suits_dedicated(g, &terms.size))
                    .filter(|&(&g, _)| {
                        !terms.needs_management || plant.item(g).is_some_and(|i| i.health.managed)
                    })
                    .min_by_key(|&(&g, m)| (m.install_left > 0, m.cores, m.memory_gb, g))
                    .map(|(&g, _)| g);
            }
            let wanted = demand_of(registry, terms);
            // Spread them out: the emptiest first, ready ones before others.
            candidates
                .filter_map(|(&g, m)| {
                    let room = self.room_on(registry, g);
                    let taken = self.taken_on(registry, g);
                    let free = room.memory_mb.saturating_sub(taken.memory_mb);
                    // Whatever is sold has to fit inside one node.
                    (wanted.fits(taken, room) && m.fits_a_node(wanted)).then_some((
                        m.install_left == 0,
                        free,
                        std::cmp::Reverse(g),
                    ))
                })
                .max()
                .map(|(_, _, g)| g.0)
        };
        let mut host = best(&|_| true)?;
        let backup = if gb == 0 {
            None
        } else {
            let found = self.backup_place(registry, plant, gb, Some(host));
            let (gear, solid) = match found {
                Some(found) => found,
                // Nowhere but a host's own backup array: take one that has
                // the room.
                None => {
                    host = best(&|g| [false, true].iter().any(|&s| self.array_room(g, gb, s)))?;
                    self.backup_place(registry, plant, gb, Some(host))?
                }
            };
            Some((gear, gb, solid))
        };
        // A live copy has to be on another machine than the client's own.
        let replica = addons
            .iter()
            .any(|a| registry.addon.get(a).is_some_and(|a| a.spec.replica));
        if replica && let Some((copy, gb, _)) = backup {
            if copy == host {
                host = best(&|g| g != copy)?;
                let (gear, solid) = self.backup_place(registry, plant, gb, Some(host))?;
                if gear == host {
                    return None;
                }
                return Some(Lodging {
                    host,
                    backup: Some((gear, gb, solid)),
                });
            }
        } else if replica {
            return None;
        }
        Some(Lodging { host, backup })
    }

    pub(crate) fn create_pool(
        &mut self,
        registry: &Registry,
        name: &str,
        system: &Id,
    ) -> Result<(), E> {
        if !valid_name(name) {
            return Err(E::InvalidName);
        }
        let os = registry.os.get(system).ok_or(E::UnknownItem)?;
        // Some systems come out of the lab.
        if os
            .spec
            .research
            .as_ref()
            .is_some_and(|r| !self.researched(r))
        {
            return Err(E::NeedsResearch);
        }
        if self.pools.len() >= MAX_POOLS {
            return Err(E::TooMuchAtOnce);
        }
        let number = self.next_number();
        self.pools.push(Pool {
            number,
            name: name.to_owned(),
            system: system.clone(),
            oversell: Oversell::default(),
            raid: None,
            hot_spare: false,
        });
        Ok(())
    }

    pub(crate) fn rename_pool(&mut self, number: u32, name: &str) -> Result<(), E> {
        if !valid_name(name) {
            return Err(E::InvalidName);
        }
        let pool = self.pools.iter_mut().find(|p| p.number == number);
        name.clone_into(&mut pool.ok_or(E::UnknownPool)?.name);
        Ok(())
    }

    /// Takes a pool apart. No plan may be sold from it.
    pub(crate) fn delete_pool(&mut self, number: u32) -> Result<(), E> {
        if self.pool(number).is_none() {
            return Err(E::UnknownPool);
        }
        let used = self.plans.iter().any(|p| p.terms.pool == Some(number))
            || self
                .members
                .iter()
                .any(|(&g, m)| m.pool == number && self.occupied(g))
            || self.contracted_pool(number);
        if used {
            return Err(E::PoolInUse);
        }
        self.pools.retain(|p| p.number != number);
        self.members.retain(|_, m| m.pool != number);
        Ok(())
    }

    /// Overselling cannot be wound back below what is already sold, but the
    /// clients stay.
    pub(crate) fn set_oversell(&mut self, number: u32, oversell: Oversell) -> Result<(), E> {
        let all = [oversell.cpu, oversell.memory, oversell.disk];
        if all.iter().any(|p| !(100..=MAX_OVERSELL).contains(p)) {
            return Err(E::BadPlan);
        }
        let pool = self.pools.iter_mut().find(|p| p.number == number);
        pool.ok_or(E::UnknownPool)?.oversell = oversell;
        Ok(())
    }

    /// Whether a server is in a pool.
    pub fn pooled(&self, gear: u32) -> bool {
        self.members.contains_key(&gear)
    }

    /// Forgets all that was kept about a server that has been sold.
    pub(crate) fn forget_server(&mut self, gear: u32) {
        self.failed.retain(|&(of, _), _| of != gear);
        self.replacing.retain(|&(of, _), _| of != gear);
        self.supplies_out.retain(|&(of, _), _| of != gear);
        self.born.remove(&gear);
        self.colo_racks.remove(&gear);
    }

    /// The drive slots of a server whose drives have died.
    pub(crate) fn dead_drives(&self, gear: u32) -> Vec<crate::server::Slot> {
        let of = self.failed.keys().filter(|&&(g, _)| g == gear);
        of.map(|&(_, slot)| slot).collect()
    }

    /// Whether anyone's service or backups are on a server.
    pub fn occupied(&self, gear: u32) -> bool {
        self.clients
            .values()
            .any(|c| c.host == Some(gear) || c.backup.is_some_and(|(g, ..)| g == gear))
            || self.holds_contract(gear)
    }

    /// Puts a server in a pool, moves it to another, or takes it out. A server
    /// that joins a pool is wiped and has its system installed.
    pub(crate) fn assign(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        gear: u32,
        pool: Option<u32>,
    ) -> Result<(), E> {
        let item = plant.item(gear).ok_or(E::NoSuchGear)?;
        let Kind::Server { design, .. } = &item.kind else {
            return Err(E::NotAServer);
        };
        if self.members.get(&gear).map(|m| m.pool) == pool {
            return Err(E::NothingToDo);
        }
        if self.occupied(gear) {
            return Err(E::ServerInUse);
        }
        let Some(pool) = pool else {
            self.members.remove(&gear);
            return Ok(());
        };
        let system = &self.pool(pool).ok_or(E::UnknownPool)?.system;
        let os = registry.os.get(system).ok_or(E::UnknownItem)?;
        let figures = server::report(registry, design).figures;
        let fastest = crate::plant::device_ports(registry, &item.kind)
            .iter()
            .filter(|p| !p.management)
            .map(|p| p.speed_mbps)
            .max();
        let nodes = figures.nodes.max(1);
        let all = u32::from(nodes);
        let member = Member {
            pool,
            nodes,
            wired: wired_nodes(registry, plant, gear),
            install_left: os.spec.install_minutes,
            compute: figures.compute * all,
            ai: figures.ai,
            cores: figures.cores * all,
            threads: figures.threads * all,
            memory_gb: figures.memory_gb * all,
            ssd_gb: 0,
            hdd_gb: 0,
            nvme_gb: 0,
            backup_ssd_gb: 0,
            backup_hdd_gb: 0,
            port_mbps: fastest.unwrap_or(0),
            raid_memory_gb: 0,
            raid_threads: 0,
        };
        self.members.insert(gear, member);
        self.measure(registry, plant, gear);
        Ok(())
    }

    /// Wipes a server and installs its system again.
    pub(super) fn wipe(&mut self, registry: &Registry, gear: u32) {
        let Some(pool) = self.members.get(&gear).map(|m| m.pool) else {
            return;
        };
        let minutes = self
            .pool(pool)
            .and_then(|p| registry.os.get(&p.system))
            .map_or(0, |o| o.spec.install_minutes);
        if let Some(member) = self.members.get_mut(&gear) {
            member.install_left = minutes;
        }
    }

    /// Systems install over the network.
    pub(super) fn install_systems(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        network: &Network,
    ) {
        for (&gear, member) in &mut self.members {
            if member.nodes > 1 {
                member.wired = wired_nodes(registry, plant, gear);
            }
        }
        for (gear, member) in &mut self.members {
            if member.install_left > 0 && network.online.contains_key(gear) {
                member.install_left = member
                    .install_left
                    .saturating_sub(super::SAMPLE_MINUTES as u16);
            }
        }
    }
}

/// Whether a piece of gear is mounted, or waiting for the technician to do it.
pub(super) fn mounted(plant: &Plant, gear: u32) -> bool {
    plant.item(gear).is_some_and(|g| g.place != Place::Store)
}
