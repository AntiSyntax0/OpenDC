//! Backup jobs: each night what has changed is copied from the servers that
//! run clients to the servers that keep their backups. A job is one
//! connection, so it goes no faster than one port on its way, however many
//! cables work as one there. It is followed at the expert level of the
//! network.

use std::collections::BTreeMap;

use opendc_data::Registry;
use serde::{Deserialize, Serialize};

use super::contracts::ContractState;
use super::traffic::{path, through};
use super::{Business, ClientState};
use crate::campus::Campus;
use crate::plant::{Network, Plant};
use crate::{CommandError as E, Complexity};

/// How much of a backup has to be copied again each night, in percent.
pub const BACKUP_CHANGE_PERCENT: u64 = 5;

pub(super) fn usual_hour() -> u8 {
    2
}

/// What keeping a live copy of a disk streams, in kilobits a second for each
/// gigabyte of the disk.
pub const REPLICA_KBPS_PER_GB: u64 = 15;

/// What is left to copy from one server to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupJob {
    pub from: u32,
    pub to: u32,
    /// In megabytes.
    pub left_mb: u64,
    /// What a whole night's copying comes to, in megabytes.
    pub nightly_mb: u64,
    /// The speed in the hour last run, in kilobits a second on average.
    pub kbps: u64,
    /// The speed of the slowest port on its way, in megabits a second.
    pub port_mbps: u32,
    /// How many hours it has been under way.
    pub hours: u16,
}

/// What a job loads in an hour.
pub(super) struct JobLoad {
    pub kbps: u64,
    pub cables: Vec<u32>,
    pub devices: Vec<u32>,
}

/// The cables and the devices between two machines: up from each to where
/// their ways to the internet meet.
fn between(network: &Network, a: u32, b: u32) -> (Vec<u32>, Vec<u32>) {
    let [ca, cb] = [a, b].map(|g| path(network, g).collect::<Vec<u32>>());
    let [da, db] = [a, b].map(|g| through(network, g).collect::<Vec<u32>>());
    let mut cables: Vec<u32> = ca.iter().copied().filter(|c| !cb.contains(c)).collect();
    cables.extend(cb.iter().copied().filter(|c| !ca.contains(c)));
    let meet = da.iter().copied().find(|d| db.contains(d));
    let mut devices = Vec::new();
    for way in [&da, &db] {
        devices.extend(way.iter().copied().take_while(|&d| Some(d) != meet));
    }
    devices.extend(meet);
    (cables, devices)
}

impl Business {
    pub fn backup_hour(&self) -> u8 {
        self.backup_hour
    }

    /// The backup jobs with something left to copy.
    pub fn backup_jobs(&self) -> &[BackupJob] {
        &self.backup_jobs
    }

    pub(crate) fn set_backup_hour(&mut self, hour: u8) -> Result<(), E> {
        if self.levels.network != Complexity::Expert {
            return Err(E::NetworkNotExpert);
        }
        if hour >= 24 || hour == self.backup_hour {
            return Err(E::NothingToDo);
        }
        self.backup_hour = hour;
        Ok(())
    }

    /// For each pair of servers, the size of the backups kept on the one for
    /// what runs on the other, in gigabytes.
    fn backed_up(&self) -> BTreeMap<(u32, u32), u64> {
        let mut pairs = BTreeMap::new();
        let mut add = |from: Option<u32>, backup: Option<(u32, u32, bool)>| {
            if let (Some(from), Some((to, gb, _))) = (from, backup)
                && from != to
            {
                *pairs.entry((from, to)).or_default() += u64::from(gb);
            }
        };
        for client in self.clients.values() {
            if client.state == ClientState::Active {
                add(client.host, client.backup);
            }
        }
        for contract in self.contracts() {
            if contract.state == ContractState::Active {
                for unit in &contract.places {
                    add(unit.host, unit.backup);
                }
            }
        }
        pairs
    }

    /// The steady streams that keep live copies of clients' disks, which load
    /// what lies between the server and its copy.
    pub(super) fn replica_loads(&self, registry: &Registry, network: &Network) -> Vec<JobLoad> {
        let mut loads = Vec::new();
        for client in self.clients.values() {
            let replicated = client
                .addons
                .iter()
                .any(|a| registry.addon.get(a).is_some_and(|a| a.spec.replica));
            let (Some(host), Some((copy, ..)), true) = (client.host, client.backup, replicated)
            else {
                continue;
            };
            if client.state != ClientState::Active
                || host == copy
                || ![host, copy].iter().all(|g| network.online.contains_key(g))
            {
                continue;
            }
            let (cables, devices) = between(network, host, copy);
            loads.push(JobLoad {
                kbps: u64::from(client.terms.size.disk_gb()) * REPLICA_KBPS_PER_GB,
                cables,
                devices,
            });
        }
        loads
    }

    /// Starts the night's jobs when it is time, and runs those under way for
    /// an hour. Gives what they load.
    pub(super) fn run_backup_jobs(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        campus: &Campus,
        network: &Network,
        hour: u32,
    ) -> Vec<JobLoad> {
        if self.levels.network != Complexity::Expert {
            self.backup_jobs.clear();
            return Vec::new();
        }
        let pairs = self.backed_up();
        self.backup_jobs
            .retain(|j| pairs.contains_key(&(j.from, j.to)));
        if hour == u32::from(self.backup_hour) {
            for (&(from, to), &gb) in &pairs {
                // Gigabytes by a percentage is that many times ten
                // megabytes.
                let nightly = gb * BACKUP_CHANGE_PERCENT * 10;
                let at = self
                    .backup_jobs
                    .iter()
                    .position(|j| (j.from, j.to) == (from, to));
                if let Some(at) = at {
                    // What is left over is part of tonight's, and no more
                    // than everything ever has to be copied.
                    let job = &mut self.backup_jobs[at];
                    if job.left_mb == 0 {
                        job.hours = 0;
                    }
                    job.left_mb = (job.left_mb + nightly).min(gb * 1000);
                    job.nightly_mb = nightly;
                } else {
                    self.backup_jobs.push(BackupJob {
                        from,
                        to,
                        left_mb: nightly,
                        nightly_mb: nightly,
                        kbps: 0,
                        port_mbps: 0,
                        hours: 0,
                    });
                }
            }
            self.backup_jobs.sort_by_key(|j| (j.from, j.to));
        }
        let mut loads = Vec::new();
        for job in &mut self.backup_jobs {
            job.kbps = 0;
            if job.left_mb == 0
                || ![job.from, job.to]
                    .iter()
                    .all(|g| network.online.contains_key(g))
            {
                continue;
            }
            let (cables, devices) = between(network, job.from, job.to);
            // Equipment from before these rules carries backups as it always
            // has: unseen.
            if !devices.iter().any(|&d| !plant.loops_excused(d)) {
                job.left_mb = 0;
                continue;
            }
            let port = cables
                .iter()
                .filter_map(|&c| plant.link_speed(registry, campus, plant.link(c)?))
                .min()
                .unwrap_or(0);
            // Kilobits left, over an hour.
            let wanted = (job.left_mb * 8000).div_ceil(3600);
            job.port_mbps = port;
            job.kbps = wanted.min(u64::from(port) * 1000);
            job.hours = job.hours.saturating_add(1);
            job.left_mb = job.left_mb.saturating_sub(job.kbps * 3600 / 8000);
            loads.push(JobLoad {
                kbps: job.kbps,
                cables,
                devices,
            });
        }
        // Those that are done stay until the hour is measured again, so that
        // what they did can be seen.
        self.backup_jobs.retain(|j| j.left_mb > 0 || j.kbps > 0);
        loads
    }
}
