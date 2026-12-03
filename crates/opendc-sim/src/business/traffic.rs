//! How busy everything is: traffic on the cables and the internet lines, and
//! the load that clients put on shared servers. Busy means slow.

use std::collections::BTreeMap;

use opendc_data::Registry;
use opendc_data::defs::{ProductKind, Service};
use serde::{Deserialize, Serialize};

use super::pools::demand_of;
use super::{Business, Client, ClientState, GB_PER_MBPS, Ground};
use crate::Complexity;
use crate::campus::Campus;
use crate::plant::{End, Network, Plant};

/// Seconds in the thirty days a traffic allowance covers.
const MONTH_SECONDS: u64 = 30 * 24 * 60 * 60;
/// The chance that an hour of burstable traffic is a rush.
const BURST_PERCENT: u32 = 2;
/// How long a client's disk takes to fill up, in days.
const FILL_DAYS: u32 = 180;

/// How busy a time of day is for someone busiest at `peak`, in percent of
/// their average.
pub fn hour_percent(hour: u32, peak: u8) -> u32 {
    let apart = hour.abs_diff(peak.into()) % 24;
    let apart = apart.min(24 - apart);
    60 + 120 * 6u32.saturating_sub(apart) / 6
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkLoad {
    /// In the hour last measured, in kilobits per second.
    pub kbps: u64,
    /// The most in any hour of the last day or so.
    pub peak_kbps: u64,
    pub capacity_mbps: u32,
}

impl LinkLoad {
    pub fn percent(self) -> u32 {
        percent(self.kbps, u64::from(self.capacity_mbps) * 1000)
    }

    pub fn peak_percent(self) -> u32 {
        percent(self.peak_kbps, u64::from(self.capacity_mbps) * 1000)
    }

    fn measure(&mut self, kbps: u64) {
        self.kbps = kbps;
        // The peak fades, so old rushes are forgotten.
        self.peak_kbps = kbps.max(self.peak_kbps * 98 / 100);
    }
}

/// The load on a shared server in percent of what it really has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostLoad {
    pub cpu: u32,
    pub memory: u32,
    pub disk: u32,
    /// The most the processors have had to do in the last day or so.
    pub peak_cpu: u32,
    /// The processor time and memory that tenants used in the hour measured,
    /// batch work apart.
    pub used_cpu_milli: u64,
    pub used_memory_mb: u64,
}

impl HostLoad {
    pub fn overloaded(self) -> bool {
        self.cpu > 100 || self.memory > 100 || self.disk > 100
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traffic {
    pub links: BTreeMap<u32, LinkLoad>,
    /// All internet lines together.
    pub internet: LinkLoad,
    /// What passes through each switch and router, counted both ways, against
    /// its switching capacity.
    #[serde(default)]
    pub devices: BTreeMap<u32, LinkLoad>,
    pub hosts: BTreeMap<u32, HostLoad>,
}

fn percent(amount: u64, of: u64) -> u32 {
    if amount == 0 {
        return 0;
    }
    u32::try_from(amount.saturating_mul(100) / of.max(1)).unwrap_or(u32::MAX)
}

/// The traffic a client sends in a month, in gigabytes.
fn monthly_gb(client: &Client) -> u64 {
    let committed = u64::from(client.need.commit_mbps) * u64::from(GB_PER_MBPS);
    let said = match client.need.traffic_gb {
        // Busy hours make the 95th percentile nearly twice the average, so
        // someone averaging a bit over half their committed rate fits it.
        0 if committed > 0 => committed * 55 / 100,
        0 => u64::from(client.need.disk_gb()) * 4 / 10,
        gb => gb.into(),
    };
    said.max(20) * u64::from(client.appetite) / 100
}

/// The bytes in a packet of everyday traffic, on average.
const PACKET_BYTES: u64 = 800;

/// The packets a second, in thousands, of everyday traffic going through at a
/// rate that counts both ways, in kilobits per second. Each packet is counted
/// once.
pub fn everyday_kpps(both_ways_kbps: u64) -> u64 {
    both_ways_kbps / 2 / (PACKET_BYTES * 8)
}

/// Spreads what a set of cables carries over them, each by its share. The
/// traffic of many connections evens out over a set.
fn split_shares(shares: &[Vec<(u32, u32)>], cables: &mut BTreeMap<u32, u64>) {
    for set in shares {
        let total: u64 = set.iter().filter_map(|(c, _)| cables.get(c)).sum();
        let parts: u64 = set.iter().map(|&(_, part)| u64::from(part)).sum();
        let mut left = total;
        for (i, &(cable, part)) in set.iter().enumerate() {
            let this = if i + 1 == set.len() {
                left
            } else {
                total.saturating_mul(part.into()) / parts.max(1)
            };
            left -= this.min(left);
            cables.insert(cable, this);
        }
    }
}

/// The switches and routers between a machine and the internet, nearest first.
pub(super) fn through(network: &Network, gear: u32) -> impl Iterator<Item = u32> {
    let mut at = network.toward.get(&gear).and_then(|w| w.1);
    std::iter::from_fn(move || {
        let device = at?;
        at = network.toward.get(&device).and_then(|w| w.1);
        Some(device)
    })
}

/// The cables between a machine and the internet, nearest first.
pub(super) fn path(network: &Network, gear: u32) -> impl Iterator<Item = u32> {
    let mut at = network.toward.get(&gear).copied();
    std::iter::from_fn(move || {
        let (cable, next) = at?;
        at = next.and_then(|g| network.toward.get(&g).copied());
        Some(cable)
    })
}

impl Business {
    pub fn traffic(&self) -> &Traffic {
        &self.traffic
    }

    /// An hour's traffic and load, and who found it slow.
    pub(super) fn measure_traffic(
        &mut self,
        ground: &mut Ground<'_>,
        network: &Network,
        hour: u32,
    ) {
        let (registry, plant, campus) = (ground.registry, &*ground.plant, &*ground.campus);
        let mut flows: Vec<(u32, u32, u64)> = Vec::new();
        for client in self.clients.values_mut() {
            client.slow_now = false;
            if client.state != ClientState::Active {
                continue;
            }
            let Some(segment) = registry.segment.get(&client.segment) else {
                continue;
            };
            let curve = u64::from(hour_percent(hour, segment.spec.peak_hour));
            let machines: Vec<u32> = if client.terms.product == ProductKind::Colo {
                plant.client_gear(client.number).map(|(id, _)| id).collect()
            } else {
                client.host.into_iter().collect()
            };
            let machines: Vec<u32> = machines
                .into_iter()
                .filter(|g| network.online.contains_key(g))
                .collect();
            if machines.is_empty() {
                continue;
            }
            let usual = monthly_gb(client) * 8_000_000 / MONTH_SECONDS;
            let port = u64::from(client.terms.size.port_mbps) * 1000;
            let mut kbps = usual * curve / 100;
            // Burstable traffic comes in rushes.
            let burstable = client.terms.size.commit_mbps > 0;
            if burstable && ground.rng.below(100) < BURST_PERCENT {
                kbps = kbps.saturating_mul(u64::from(3 + ground.rng.below(10)));
            }
            if port > 0 {
                kbps = kbps.min(port);
            }
            if burstable {
                client.sample(kbps);
            }
            client.month_traffic_mb += kbps * 3600 / 8 / 1000;
            for &gear in &machines {
                flows.push((client.number, gear, kbps / machines.len() as u64));
            }
        }
        let contracted = self.contract_flows(registry, network, hour);
        let mut by_jobs = self.run_backup_jobs(registry, plant, campus, network, hour);
        by_jobs.extend(self.replica_loads(registry, network));
        let mut cables: BTreeMap<u32, u64> = BTreeMap::new();
        let mut devices: BTreeMap<u32, u64> = BTreeMap::new();
        for &(_, gear, kbps) in flows.iter().chain(&contracted) {
            for cable in path(network, gear) {
                *cables.entry(cable).or_default() += kbps;
            }
            for device in through(network, gear) {
                *devices.entry(device).or_default() += kbps * 2;
            }
        }
        // A backup job loads what lies between its two servers.
        for job in &by_jobs {
            for &cable in &job.cables {
                *cables.entry(cable).or_default() += job.kbps;
            }
            for &device in &job.devices {
                *devices.entry(device).or_default() += job.kbps * 2;
            }
        }
        // The two switches of a pair share what goes through either.
        for &(a, b) in &network.twins {
            let [x, y] = [a, b].map(|g| devices.get(&g).copied().unwrap_or(0));
            devices.insert(a, (x + y).div_ceil(2));
            devices.insert(b, (x + y) / 2);
        }
        split_shares(&network.shares, &mut cables);
        let mut slowed = self.load_lines(registry, plant, campus, network, &cables);
        // One of a set that is full slows what goes by any of it.
        for set in &network.shares {
            if set.iter().any(|(c, _)| slowed.contains(c)) {
                slowed.extend(set.iter().map(|&(c, _)| c));
            }
        }
        let by_packets = self.levels.network == Complexity::Expert;
        // Everything behind a device that cannot keep up goes out by its way.
        for device in self.load_devices(registry, plant, network, &devices, by_packets) {
            slowed.extend(network.toward.get(&device).map(|w| w.0));
        }
        let crowded: Vec<u32> = flows
            .iter()
            .filter(|&&(_, gear, _)| path(network, gear).any(|c| slowed.contains(&c)))
            .map(|&(client, ..)| client)
            .collect();
        for number in crowded {
            if let Some(client) = self.clients.get_mut(&number) {
                client.slow_now = true;
            }
        }
        self.slow_by_rebuilds(hour);
        let mut slow: Vec<u32> = contracted
            .iter()
            .filter(|&&(_, gear, _)| path(network, gear).any(|c| slowed.contains(&c)))
            .map(|&(contract, ..)| contract)
            .collect();
        slow.extend(self.load_hosts(registry, hour));
        self.slow_contracts(&slow);
        for client in self.clients.values_mut() {
            if client.slow_now {
                client.slow_hours = (client.slow_hours + 1).min(24);
            }
        }
    }

    /// Records what each switch and router passes, and says which are asked
    /// for more than they can do. Packets count only where `by_packets` says.
    fn load_devices(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        network: &Network,
        devices: &BTreeMap<u32, u64>,
        by_packets: bool,
    ) -> Vec<u32> {
        let mut over = Vec::new();
        self.traffic.devices.retain(|&id, _| {
            network.online.contains_key(&id) && plant.switch_spec(registry, id).is_some()
        });
        for &id in network.online.keys() {
            let Some(spec) = plant.switch_spec(registry, id) else {
                continue;
            };
            let kbps = devices.get(&id).copied().unwrap_or(0);
            let load = self.traffic.devices.entry(id).or_default();
            load.capacity_mbps = spec.switching_gbps().saturating_mul(1000);
            load.measure(kbps);
            if let Some((mbps, kpps)) = plant.capacity_limit(registry, id)
                && (kbps > mbps * 1000 || (by_packets && everyday_kpps(kbps) > kpps))
            {
                over.push(id);
            }
        }
        over
    }

    /// Records the load on each data cable, and says which carry more than
    /// they can.
    fn load_lines(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        network: &Network,
        cables: &BTreeMap<u32, u64>,
    ) -> Vec<u32> {
        // Cables to one internet line share its plan.
        let uplink = |cable: u32| {
            let link = plant.link(cable)?;
            [link.a, link.b].into_iter().find_map(|end| match end {
                End::Uplink { hookup, .. } => Some(hookup),
                _ => None,
            })
        };
        let mut lines: BTreeMap<u32, u64> = BTreeMap::new();
        for (&cable, &kbps) in cables {
            if let Some(hookup) = uplink(cable) {
                *lines.entry(hookup).or_default() += kbps;
            }
        }
        let plan = |hookup: u32| {
            campus
                .hookup(hookup)
                .and_then(|h| h.active.as_ref())
                .map_or(0, |s| s.capacity)
        };
        let mut slowed = Vec::new();
        self.traffic
            .links
            .retain(|id, _| network.links.contains_key(id));
        for &id in network.links.keys() {
            let speed = plant
                .link(id)
                .and_then(|l| plant.link_speed(registry, campus, l))
                .unwrap_or(0);
            let load = self.traffic.links.entry(id).or_default();
            load.capacity_mbps = speed;
            load.measure(cables.get(&id).copied().unwrap_or(0));
            let mut over = load.percent() > 100;
            if let Some(hookup) = uplink(id) {
                let all = lines.get(&hookup).copied().unwrap_or(0);
                over |= all > u64::from(plan(hookup)) * 1000;
            }
            if over {
                slowed.push(id);
            }
        }
        let capacity = campus.capacity(Service::Internet);
        self.traffic.internet.capacity_mbps = u32::try_from(capacity).unwrap_or(u32::MAX);
        self.traffic.internet.measure(lines.values().sum());
        slowed
    }

    /// The load on shared servers, and the clients who feel it. Returns the
    /// contracts that do.
    fn load_hosts(&mut self, registry: &Registry, hour: u32) -> Vec<u32> {
        let mut loads = BTreeMap::new();
        let mut slow = Vec::new();
        let mut slow_contracts = Vec::new();
        for (&gear, member) in &self.members {
            let Some(pool) = self.pool(member.pool) else {
                continue;
            };
            let kept = registry
                .os
                .get(&pool.system)
                .map_or(0, |o| o.spec.memory_gb);
            let (mut cpu, mut memory, mut disk) = (0u64, 0u64, 0u64);
            let mut tenants = Vec::new();
            for client in self.clients.values() {
                let stores = client.backup.filter(|&(at, ..)| at == gear);
                if let Some((_, gb, _)) = stores {
                    disk += u64::from(gb) / 2;
                }
                if client.host != Some(gear)
                    || client.state != ClientState::Active
                    || client.terms.product == ProductKind::Dedicated
                {
                    continue;
                }
                let Some(segment) = registry.segment.get(&client.segment) else {
                    continue;
                };
                let use_ = &segment.spec;
                let sold = demand_of(registry, &client.terms);
                let curve = u64::from(hour_percent(hour, use_.peak_hour));
                cpu += sold.cpu_milli * u64::from(use_.cpu_percent) * curve / 10_000;
                memory += sold.memory_mb * u64::from(use_.memory_percent) / 100;
                // Disks start a third as full as they will get.
                let age = self.day.saturating_sub(client.state_day).min(FILL_DAYS);
                let full = u64::from(use_.disk_percent) * u64::from(FILL_DAYS + 2 * age)
                    / u64::from(3 * FILL_DAYS);
                disk += (sold.ssd_gb + sold.hdd_gb) * full / 100;
                tenants.push(client.number);
            }
            let (contracts, copies, contract_tenants) = self.contract_use(registry, gear, hour);
            cpu += contracts.cpu_milli;
            memory += contracts.memory_mb;
            disk += contracts.ssd_gb + contracts.hdd_gb + copies;
            let peak = self.traffic.hosts.get(&gear).map_or(0, |l| l.peak_cpu);
            let busy = percent(cpu, u64::from(member.threads) * 1000);
            let load = HostLoad {
                cpu: busy,
                memory: percent(
                    memory,
                    u64::from(member.memory_gb.saturating_sub(kept)) * 1024,
                ),
                disk: percent(disk, u64::from(member.ssd_gb + member.hdd_gb)),
                peak_cpu: busy.max(peak * 98 / 100),
                used_cpu_milli: cpu,
                used_memory_mb: memory,
            };
            if load.overloaded() {
                slow.extend(tenants);
                slow_contracts.extend(contract_tenants);
            }
            loads.insert(gear, load);
        }
        self.traffic.hosts = loads;
        for number in slow {
            if let Some(client) = self.clients.get_mut(&number) {
                client.slow_now = true;
            }
        }
        slow_contracts
    }
}
