//! How a pooled server's drives are set up, what that leaves to sell, and what
//! happens when one of them dies.

use std::collections::BTreeSet;

use opendc_data::defs::{ControllerMode, DriveInterface, Media, RaidLevel, SlotKind};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Event, Ground, Leaving};
use crate::CommandError as E;
use crate::plant::{DriveWear, Kind, Network, Plant};
use crate::server::{ArrayRole, ArraySetup, Design, MAX_ARRAYS, Slot};

/// After this many days a drive wears out faster with each year.
const OLD_DAYS: u32 = 2 * 365;
const OLD_PERCENT_A_YEAR: u64 = 50;
/// A rebuild in software goes at this share of the speed of one on a
/// controller, in percent.
const SOFTWARE_REBUILD_PERCENT: u64 = 70;
/// How long clients are down while their data comes back from backups.
const RESTORE_MINUTES: u16 = 8 * 60;
/// The same from a backup array in the same server.
const LOCAL_RESTORE_MINUTES: u16 = 2 * 60;
/// How often, in percent, such a copy turns out to be spoilt too.
const LOCAL_COPY_SPOILT: u32 = 10;

/// An array that has lost its data.
#[derive(Clone, Copy, Debug)]
pub(super) struct Loss {
    pub gear: u32,
    pub media: Media,
    pub nvme: bool,
    pub role: ArrayRole,
    /// What it held, and what all the arrays like it held, itself included.
    pub part: u64,
    pub whole: u64,
}

impl Loss {
    /// Whether something that is on one of the arrays like this one was on
    /// this one. Nothing is left to chance where there is only the one.
    pub(super) fn hits(&self, rng: &mut crate::Rng) -> bool {
        self.part >= self.whole || {
            let whole = u32::try_from(self.whole).unwrap_or(u32::MAX);
            u64::from(rng.below(whole)) < self.part
        }
    }
}

/// The drives of one kind in a server, which are set up as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub media: Media,
    /// Whether these are NVMe drives, which are set up apart from others.
    pub nvme: bool,
    /// Where each drive is, and which it is.
    pub drives: Vec<(Slot, Id)>,
    /// How they are joined. Without it, losing any one loses data.
    pub level: Option<RaidLevel>,
    /// Whether a controller card does the work, and not the system.
    pub hardware: bool,
    /// The drive that stands by to take over, if one is kept.
    pub spare: Option<Slot>,
    pub usable_gb: u64,
    pub role: ArrayRole,
    /// Which of the design's chosen arrays this is. None for drives grouped
    /// by their kind.
    pub chosen: Option<usize>,
}

impl Group {
    /// How many drives can fail at once, whichever they are, without losing
    /// anything.
    pub fn survives(&self) -> usize {
        let working = self.drives.len() - usize::from(self.spare.is_some());
        match self.level {
            None | Some(RaidLevel::Raid0) => 0,
            Some(RaidLevel::Raid1) => working.saturating_sub(1),
            Some(RaidLevel::Raid5 | RaidLevel::Raid10) => 1,
            Some(RaidLevel::Raid6) => 2,
        }
    }
}

/// The fewest working drives that a level takes.
pub const fn fewest(level: RaidLevel) -> usize {
    match level {
        RaidLevel::Raid0 | RaidLevel::Raid1 => 2,
        RaidLevel::Raid5 => 3,
        RaidLevel::Raid6 | RaidLevel::Raid10 => 4,
    }
}

/// What an array of `n` drives, the smallest of them `smallest`, holds.
pub fn holds(level: RaidLevel, n: u64, smallest: u64) -> u64 {
    smallest
        * match level {
            RaidLevel::Raid0 => n,
            RaidLevel::Raid1 => 1,
            RaidLevel::Raid5 => n.saturating_sub(1),
            RaidLevel::Raid6 => n.saturating_sub(2),
            RaidLevel::Raid10 => n / 2,
        }
}

fn is_nvme(interface: DriveInterface) -> bool {
    matches!(interface, DriveInterface::NvmeU2 | DriveInterface::NvmeM2)
}

/// What kind a drive is: only drives of one kind make an array.
pub fn drive_kind(registry: &Registry, part: &Id) -> Option<(Media, bool)> {
    let drive = &registry.drive.get(part)?.spec.item;
    Some((drive.media, is_nvme(drive.interface)))
}

/// What is needed to set up one array.
struct Wanted<'a> {
    kind: (Media, bool),
    drives: Vec<(Slot, Id)>,
    raid: Option<RaidLevel>,
    hot_spare: bool,
    role: ArrayRole,
    chosen: Option<usize>,
    software: &'a [RaidLevel],
}

/// Sets up one array as far as the drives, any controller card and the system
/// allow.
fn group(registry: &Registry, design: &Design, wanted: Wanted<'_>) -> Group {
    let Wanted {
        kind: (media, nvme),
        drives,
        raid,
        hot_spare,
        role,
        chosen,
        software,
    } = wanted;
    let found = drives
        .iter()
        .filter_map(|(_, part)| registry.drive.get(part))
        .map(|d| &d.spec.item);
    let sizes: Vec<u64> = found.clone().map(|d| u64::from(d.capacity_gb)).collect();
    let interfaces: Vec<DriveInterface> = found.map(|d| d.interface).collect();
    let on_card = |level: RaidLevel| {
        design
            .parts()
            .iter()
            .filter(|f| f.slot.kind == SlotKind::Card)
            .filter_map(|f| registry.controller.get(&f.part))
            .map(|c| &c.spec.item)
            .filter(|c| c.mode == ControllerMode::Raid)
            .any(|c| {
                c.raid_levels.contains(&level)
                    && interfaces.iter().all(|i| c.interfaces.contains(i))
            })
    };
    let can = |level: RaidLevel| on_card(level) || software.contains(&level);
    // A hot spare is only any use beside an array that can survive.
    let spared = |n: usize| {
        let keeps = hot_spare && raid.is_some_and(|r| r != RaidLevel::Raid0);
        (keeps && n >= 3).then(|| n - 1)
    };
    let working = spared(drives.len()).unwrap_or(drives.len());
    let level = raid.and_then(|wanted| {
        [wanted, RaidLevel::Raid1]
            .into_iter()
            .find(|&l| working >= fewest(l) && can(l))
    });
    let spare = level
        .and(spared(drives.len()))
        .and_then(|_| drives.last().map(|&(slot, _)| slot));
    let working = drives.len() - usize::from(spare.is_some());
    let smallest = sizes.iter().copied().min().unwrap_or(0);
    let usable_gb = match level {
        Some(level) => holds(level, working as u64, smallest),
        None => sizes.iter().sum(),
    };
    Group {
        media,
        nvme,
        drives,
        level,
        hardware: level.is_some_and(on_card),
        spare,
        usable_gb,
        role,
        chosen,
    }
}

/// How a server's drives come out. The arrays chosen in its design come first,
/// each as it asks. The other drives are grouped by their kind and set up with
/// the level of RAID, and perhaps the hot spare, that the pool asks for. A
/// controller card does the work if it can, and otherwise the system, if it
/// can. Where there are too few drives for a level, two or more are mirrored
/// and one stands alone.
pub fn layout(
    registry: &Registry,
    design: &Design,
    system: Option<&Id>,
    raid: Option<RaidLevel>,
    hot_spare: bool,
) -> Vec<Group> {
    let software = system
        .and_then(|s| registry.os.get(s))
        .map_or(&[] as &[_], |o| o.spec.software_raid.as_slice());
    let kind_at = |slot: Slot| {
        let part = design.part(slot)?;
        Some((drive_kind(registry, part)?, part.clone()))
    };
    let mut taken = BTreeSet::new();
    let mut groups = Vec::new();
    for (index, setup) in design.arrays.iter().enumerate() {
        // What does not fit, after parts have been changed, is passed over.
        let mut kind = None;
        let mut drives = Vec::new();
        for &slot in &setup.slots {
            if let Some((found, part)) = kind_at(slot)
                && *kind.get_or_insert(found) == found
                && taken.insert(slot)
            {
                drives.push((slot, part));
            }
        }
        if let Some(kind) = kind
            && !drives.is_empty()
        {
            drives.sort_by_key(|&(slot, _)| slot);
            let wanted = Wanted {
                kind,
                drives,
                raid: setup.raid,
                hot_spare: setup.hot_spare,
                role: setup.role,
                chosen: Some(index),
                software,
            };
            groups.push(group(registry, design, wanted));
        }
    }
    for kind in [(Media::Ssd, true), (Media::Ssd, false), (Media::Hdd, false)] {
        let drives: Vec<(Slot, Id)> = design
            .parts()
            .iter()
            .filter(|f| !taken.contains(&f.slot))
            .filter(|f| drive_kind(registry, &f.part) == Some(kind))
            .map(|f| (f.slot, f.part.clone()))
            .collect();
        if !drives.is_empty() {
            let wanted = Wanted {
                kind,
                drives,
                raid,
                hot_spare,
                role: ArrayRole::Primary,
                chosen: None,
                software,
            };
            groups.push(group(registry, design, wanted));
        }
    }
    groups
}

/// Whether arrays chosen for a design make sense with its drives.
pub fn check_arrays(registry: &Registry, design: &Design, arrays: &[ArraySetup]) -> bool {
    let mut taken = BTreeSet::new();
    arrays.len() <= MAX_ARRAYS
        && arrays.iter().all(|setup| {
            let mut kinds = setup.slots.iter().map(|&slot| {
                let part = design.part(slot)?;
                drive_kind(registry, part)
            });
            let first = kinds.next().flatten();
            first.is_some()
                && kinds.all(|k| k == first)
                && setup.slots.iter().all(|&s| taken.insert(s))
        })
}

/// Whether something of this size may have data on an array of this kind. What
/// only has to be solid state may be on NVMe too.
pub(super) fn keeps_on(size: &opendc_data::defs::Sizing, media: Media, nvme: bool) -> bool {
    match media {
        Media::Ssd if nvme => size.solid_gb() > 0,
        Media::Ssd => size.ssd_gb > 0,
        Media::Hdd => size.hdd_gb > 0,
    }
}

/// A drive that has died.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveFault {
    pub part: Id,
    /// A new one is waiting for the technician to fit it.
    pub queued: bool,
    /// The dead one has been swapped for a new one.
    pub swapped: bool,
    /// A hot spare took its place.
    pub covered: bool,
    /// Whether it took data with it. The server is out of service until the
    /// drive has been swapped, unless the array held only backups.
    pub lost: bool,
    /// Whether its array holds backups.
    #[serde(default)]
    pub backup: bool,
    /// Minutes of rebuilding still to do, and nothing before it starts.
    pub rebuild: Option<u32>,
    /// The spare on its way in, while the technician has the job.
    #[serde(default)]
    pub(crate) fitted: Option<DriveWear>,
}

impl DriveFault {
    /// Whether the server is out of service because of it.
    pub fn stops_the_server(&self) -> bool {
        self.lost && !self.swapped && !self.backup
    }

    /// Whether the array is still short of a drive because of it.
    pub fn exposes(&self) -> bool {
        !(self.covered && self.rebuild == Some(0))
    }
}

/// How long it takes to rebuild onto a drive.
pub(super) fn rebuild_minutes(registry: &Registry, part: &Id, hardware: bool) -> u32 {
    let Some(drive) = registry.drive.get(part).map(|d| &d.spec.item) else {
        return 60;
    };
    let percent = if hardware {
        100
    } else {
        SOFTWARE_REBUILD_PERCENT
    };
    let mbs = (u64::from(drive.write_mbs) * percent / 100).max(1);
    let seconds = u64::from(drive.capacity_gb) * 1000 / mbs;
    u32::try_from(seconds / 60).unwrap_or(u32::MAX).max(30)
}

/// How a spinning drive's chance of failing grows as it ages, in percent of
/// its rating.
pub(super) fn age_percent(days: u32) -> u64 {
    if days < OLD_DAYS {
        100
    } else {
        100 + OLD_PERCENT_A_YEAR * (u64::from(days - OLD_DAYS) / 365 + 1)
    }
}

fn design_of(plant: &Plant, gear: u32) -> Option<&Design> {
    match &plant.item(gear)?.kind {
        Kind::Server { design, .. } => Some(design),
        _ => None,
    }
}

impl Business {
    /// How a pooled server's drives are set up.
    pub fn arrays(&self, registry: &Registry, plant: &Plant, gear: u32) -> Vec<Group> {
        let Some(pool) = self.members.get(&gear).and_then(|m| self.pool(m.pool)) else {
            return Vec::new();
        };
        design_of(plant, gear).map_or_else(Vec::new, |design| {
            layout(
                registry,
                design,
                Some(&pool.system),
                pool.raid,
                pool.hot_spare,
            )
        })
    }

    /// The dead drives of a server, by their slots.
    pub fn faults_on(&self, gear: u32) -> impl Iterator<Item = (Slot, &DriveFault)> {
        let all = Slot::new(SlotKind::Cpu, 0);
        self.failed
            .range((gear, all)..)
            .take_while(move |((g, _), _)| *g == gear)
            .map(|(&(_, slot), fault)| (slot, fault))
    }

    /// How far along the rebuild onto a drive is, in whole percent, while one
    /// is under way. Worked out from the time left, so nothing is kept for it.
    pub fn rebuild_percent(
        &self,
        registry: &Registry,
        plant: &Plant,
        gear: u32,
        slot: Slot,
    ) -> Option<u8> {
        let fault = self.failed.get(&(gear, slot))?;
        let left = u64::from(fault.rebuild.filter(|&m| m > 0)?);
        let hardware = self
            .arrays(registry, plant, gear)
            .iter()
            .any(|g| g.hardware && g.drives.iter().any(|&(s, _)| s == slot));
        let total = u64::from(rebuild_minutes(registry, &fault.part, hardware)).max(left);
        u8::try_from((total - left) * 100 / total).ok()
    }

    /// Whether another drive of the same array is being rebuilt.
    pub fn rebuilding_beside(
        &self,
        registry: &Registry,
        plant: &Plant,
        gear: u32,
        slot: Slot,
    ) -> bool {
        let rebuilding = |f: &DriveFault| f.rebuild.is_some_and(|m| m > 0);
        if !self.faults_on(gear).any(|(_, f)| rebuilding(f)) {
            return false;
        }
        let groups = self.arrays(registry, plant, gear);
        let Some(group) = groups
            .iter()
            .find(|g| g.drives.iter().any(|&(s, _)| s == slot))
        else {
            return false;
        };
        self.faults_on(gear)
            .any(|(s, f)| s != slot && rebuilding(f) && group.drives.iter().any(|&(d, _)| d == s))
    }

    /// Notes the servers whose arrays are being rebuilt, each minute. A
    /// server that is slow for the whole of an hour's rebuild is slow for the
    /// hour, and so is one that was rebuilding for only a part of it.
    pub(super) fn note_rebuilds(&mut self, registry: &Registry, plant: &Plant) {
        let mut seen: Vec<(u32, bool)> = Vec::new();
        for (&(gear, slot), fault) in &self.failed {
            if fault.stops_the_server() || !fault.rebuild.is_some_and(|m| m > 0) {
                continue;
            }
            let hardware = self
                .arrays(registry, plant, gear)
                .iter()
                .any(|g| g.hardware && g.drives.iter().any(|&(s, _)| s == slot));
            seen.push((gear, hardware));
        }
        // A failing processor slows what runs on it, all through the hour.
        for (gear, item) in plant.gear() {
            if item.installed && item.health.errors & crate::plant::CPU_ERRORS != 0 {
                seen.push((gear, false));
            }
        }
        for (gear, hardware) in seen {
            let all = self.rebuilt.entry(gear).or_insert(hardware);
            *all &= hardware;
        }
    }

    /// Slows the clients of the servers that were rebuilding in the hour that
    /// ends: every hour with software RAID, every other hour with a
    /// controller card.
    pub(super) fn slow_by_rebuilds(&mut self, hour: u32) {
        let rebuilt = std::mem::take(&mut self.rebuilt);
        let hosts: BTreeSet<u32> = rebuilt
            .into_iter()
            .filter(|&(_, hardware)| !hardware || hour.is_multiple_of(2))
            .map(|(gear, _)| gear)
            .collect();
        if hosts.is_empty() {
            return;
        }
        for client in self.clients.values_mut() {
            if client.state == super::ClientState::Active
                && client.host.is_some_and(|h| hosts.contains(&h))
            {
                client.slow_now = true;
            }
        }
    }

    /// Every dead drive.
    pub fn failed_drives(&self) -> impl Iterator<Item = (u32, Slot, &DriveFault)> {
        self.failed.iter().map(|(&(g, s), f)| (g, s, f))
    }

    /// Whether a server is out of service because of its drives: data on it
    /// was lost, or a drive that nothing else has a copy of is being cloned.
    pub fn broken(&self, gear: u32) -> bool {
        self.faults_on(gear).any(|(_, f)| f.stops_the_server())
            || self
                .replacements()
                .any(|(g, _, r)| g == gear && r.stops_the_server())
    }

    /// Every server that is out of service because of its drives.
    pub(super) fn out_of_service(&self) -> BTreeSet<u32> {
        let lost = self.failed_drives().filter(|(.., f)| f.stops_the_server());
        let cloning = self.replacements().filter(|(.., r)| r.stops_the_server());
        lost.map(|(g, ..)| g)
            .chain(cloning.map(|(g, ..)| g))
            .collect()
    }

    /// How often drives fail, in percent of what is true to life.
    pub fn failure_percent(&self) -> u16 {
        self.failure_percent
    }

    pub(crate) fn set_failure_percent(&mut self, percent: u16) {
        self.failure_percent = percent;
    }

    pub(crate) fn set_pool_storage(
        &mut self,
        registry: &Registry,
        plant: &Plant,
        number: u32,
        raid: Option<RaidLevel>,
        hot_spare: bool,
    ) -> Result<(), E> {
        let pool = self.pool(number).ok_or(E::UnknownPool)?;
        if (pool.raid, pool.hot_spare) == (raid, hot_spare) {
            return Err(E::NothingToDo);
        }
        let servers: Vec<u32> = self
            .members
            .iter()
            .filter(|(_, m)| m.pool == number)
            .map(|(&g, _)| g)
            .collect();
        // New arrays start empty, so nobody may be using the old ones.
        if servers.iter().any(|&g| self.occupied(g)) {
            return Err(E::PoolInUse);
        }
        if let Some(pool) = self.pools.iter_mut().find(|p| p.number == number) {
            (pool.raid, pool.hot_spare) = (raid, hot_spare);
        }
        for gear in servers {
            self.measure(registry, plant, gear);
            self.wipe(registry, gear);
        }
        Ok(())
    }

    /// Chooses the arrays of one server. Nobody may be on it.
    pub(crate) fn set_server_arrays(
        &mut self,
        registry: &Registry,
        plant: &mut Plant,
        gear: u32,
        arrays: &[ArraySetup],
    ) -> Result<(), E> {
        let design = design_of(plant, gear).ok_or(E::NotAServer)?;
        if design.arrays == arrays {
            return Err(E::NothingToDo);
        }
        if !check_arrays(registry, design, arrays) {
            return Err(E::BadArrays);
        }
        // New arrays start empty, so nobody may be using the old ones.
        if self.occupied(gear) {
            return Err(E::ServerInUse);
        }
        plant.set_arrays(gear, arrays.to_vec())?;
        // Nothing is left to be lost or rebuilt. A dead drive stays dead
        // until it is swapped.
        for (&(at, _), fault) in &mut self.failed {
            if at == gear {
                (fault.lost, fault.covered, fault.backup) = (false, false, false);
                fault.rebuild = None;
            }
        }
        self.failed
            .retain(|&(at, _), fault| at != gear || !fault.swapped);
        if self.members.contains_key(&gear) {
            self.measure(registry, plant, gear);
            self.wipe(registry, gear);
        }
        Ok(())
    }

    /// Works out how much of each server's solid state space is on NVMe, for
    /// a game saved before the two were counted apart.
    pub(crate) fn count_nvme(&mut self, registry: &Registry, plant: &Plant) {
        let servers: Vec<u32> = self.members.keys().copied().collect();
        for gear in servers {
            let found: u64 = self
                .arrays(registry, plant, gear)
                .iter()
                .filter(|g| g.nvme && g.role == ArrayRole::Primary)
                .map(|g| g.usable_gb)
                .sum();
            if let Some(member) = self.members.get_mut(&gear) {
                let nodes = u32::from(member.nodes.max(1));
                let found = u32::try_from(found).unwrap_or(u32::MAX);
                member.nvme_gb = found.saturating_mul(nodes).min(member.ssd_gb);
            }
        }
    }

    /// Works out what a pooled server has to sell, as its drives are set up.
    pub(super) fn measure(&mut self, registry: &Registry, plant: &Plant, gear: u32) {
        let groups = self.arrays(registry, plant, gear);
        let total = |wanted: &dyn Fn(&Group) -> bool| {
            let found = groups.iter().filter(|g| wanted(g));
            u32::try_from(found.map(|g| g.usable_gb).sum::<u64>()).unwrap_or(u32::MAX)
        };
        let usable = |media: Media, role: ArrayRole| {
            total(&move |g: &Group| g.media == media && g.role == role)
        };
        // The system's own RAID takes some memory, and with parity some of a
        // processor too.
        let software = groups.iter().filter(|g| g.level.is_some() && !g.hardware);
        let parity = software
            .clone()
            .any(|g| matches!(g.level, Some(RaidLevel::Raid5 | RaidLevel::Raid6)));
        let memory = u8::from(software.count() > 0);
        let primary = ArrayRole::Primary;
        let (ssd, hdd) = (usable(Media::Ssd, primary), usable(Media::Hdd, primary));
        let nvme = total(&|g| g.nvme && g.role == primary);
        let backup_ssd = usable(Media::Ssd, ArrayRole::Backup);
        let backup_hdd = usable(Media::Hdd, ArrayRole::Backup);
        if let Some(member) = self.members.get_mut(&gear) {
            let nodes = u32::from(member.nodes.max(1));
            (member.ssd_gb, member.hdd_gb) = (ssd.saturating_mul(nodes), hdd.saturating_mul(nodes));
            member.nvme_gb = nvme.saturating_mul(nodes);
            member.backup_ssd_gb = backup_ssd.saturating_mul(nodes);
            member.backup_hdd_gb = backup_hdd.saturating_mul(nodes);
            member.raid_memory_gb = memory;
            member.raid_threads = u8::from(parity);
        }
    }

    /// A drive dies.
    pub(crate) fn fail_drive(&mut self, ground: &mut Ground<'_>, gear: u32, slot: Slot) {
        if self.failed.contains_key(&(gear, slot)) {
            return;
        }
        let groups = self.arrays(ground.registry, ground.plant, gear);
        let Some(group) = groups
            .iter()
            .find(|g| g.drives.iter().any(|&(s, _)| s == slot))
        else {
            return;
        };
        let Some(part) = group.drives.iter().find(|&&(s, _)| s == slot) else {
            return;
        };
        let part = part.1.clone();
        self.give_up_replacement(ground.plant, gear, slot);
        let groups = self.arrays(ground.registry, ground.plant, gear);
        let Some(group) = groups
            .iter()
            .find(|g| g.drives.iter().any(|&(s, _)| s == slot))
        else {
            return;
        };
        let idle_spare = group.spare == Some(slot);
        // The spare takes over if it is whole and not already busy.
        let covered = group.spare.is_some_and(|spare| {
            spare != slot
                && !self.failed.contains_key(&(gear, spare))
                && !self
                    .faults_on(gear)
                    .any(|(s, f)| f.covered && group.drives.iter().any(|&(d, _)| d == s))
        });
        let short = group
            .drives
            .iter()
            .filter(|(s, _)| {
                self.failed
                    .get(&(gear, *s))
                    .is_some_and(|f| f.exposes() && group.spare != Some(*s))
            })
            .count();
        let lost = !idle_spare && short + 1 > group.survives();
        let rebuild = if idle_spare {
            Some(0)
        } else if covered && !lost {
            Some(rebuild_minutes(ground.registry, &part, group.hardware))
        } else {
            None
        };
        // The share of the server's space of this kind that is on this array.
        let alike = |g: &&Group| {
            g.role == group.role
                && match group.role {
                    ArrayRole::Primary => (g.media, g.nvme) == (group.media, group.nvme),
                    ArrayRole::Backup => g.media == group.media,
                }
        };
        let loss = Loss {
            gear,
            media: group.media,
            nvme: group.nvme,
            role: group.role,
            part: group.usable_gb,
            whole: groups.iter().filter(alike).map(|g| g.usable_gb).sum(),
        };
        let drive = ground
            .registry
            .name_of(&part)
            .unwrap_or_default()
            .to_owned();
        let server = ground
            .plant
            .item(gear)
            .map_or_else(String::new, |g| g.name.clone());
        self.failed.insert(
            (gear, slot),
            DriveFault {
                part,
                queued: false,
                swapped: false,
                covered: covered || idle_spare,
                lost,
                backup: loss.role == ArrayRole::Backup,
                rebuild,
                fitted: None,
            },
        );
        self.tell(ground.date, &server, &drive, Event::DriveFailed);
        if lost {
            self.lose_data(ground, loss);
        }
        self.fit_spares(ground);
    }

    /// An array is gone, and with it what was on it.
    fn lose_data(&mut self, ground: &mut Ground<'_>, loss: Loss) {
        let gear = loss.gear;
        let primary = loss.role == ArrayRole::Primary;
        // Backups are on arrays of their own where there are any, and
        // otherwise among everything else.
        let apart = self.keeps_backups_apart(gear);
        let local_copies = apart
            && !self
                .faults_on(gear)
                .any(|(_, f)| f.backup && f.lost && !f.swapped);
        let mut gone = Vec::new();
        let mut homeless = Vec::new();
        for client in self.clients.values() {
            let dedicated = client.terms.product == opendc_data::defs::ProductKind::Dedicated;
            if primary
                && client.host == Some(gear)
                && (dedicated || keeps_on(&client.terms.size, loss.media, loss.nvme))
                // With more arrays than one of a kind, each client's data
                // is on one of them.
                && (dedicated || loss.hits(ground.rng))
            {
                gone.push(client.number);
            }
            if let Some((at, _, solid)) = client.backup
                && at == gear
                && apart != primary
                && solid == (loss.media == Media::Ssd)
                && loss.hits(ground.rng)
            {
                homeless.push(client.number);
            }
        }
        // In a dense case the dead drive was in one node, so only one of the
        // whole-server clients there loses anything.
        let whole: Vec<u32> = gone
            .iter()
            .copied()
            .filter(|&n| {
                self.client(n)
                    .is_some_and(|c| c.terms.product == opendc_data::defs::ProductKind::Dedicated)
            })
            .collect();
        if whole.len() > 1 {
            let one = whole[ground.rng.below(whole.len() as u32) as usize];
            gone.retain(|&n| n == one || !whole.contains(&n));
        }
        let mut leaving = Vec::new();
        for number in gone {
            let backup = self.client(number).and_then(|c| c.backup);
            // A copy in the same machine comes back much sooner, but now and
            // then whatever took the array has spoilt it too.
            let restore = match backup {
                Some((at, ..)) if at != gear => Some(RESTORE_MINUTES),
                Some(_) if local_copies && ground.rng.below(100) >= LOCAL_COPY_SPOILT => {
                    Some(LOCAL_RESTORE_MINUTES)
                }
                _ => None,
            };
            let Some(client) = self.clients.get_mut(&number) else {
                continue;
            };
            let (who, plan) = (client.name.clone(), client.terms.name.clone());
            let weight = client.weight();
            if let Some(minutes) = restore {
                client.down_minutes = (client.down_minutes + minutes).min(24 * 60);
                client.upset(if minutes < RESTORE_MINUTES { 40 } else { 100 });
                self.tell(ground.date, &who, &plan, Event::Restored);
            } else {
                // A spoilt copy is no copy.
                if backup.is_some_and(|(at, ..)| at == gear) {
                    client.backup = None;
                }
                client.upset(600);
                self.credit(-2000 * weight);
                self.tell(ground.date, &who, &plan, Event::DataLost);
                if ground.rng.below(100) < 50 {
                    leaving.push(number);
                }
            }
        }
        // Backups that were here have to start again somewhere.
        for number in homeless {
            let Some((gb, host)) = self
                .client(number)
                .and_then(|c| Some((c.backup?.1, c.host)))
            else {
                continue;
            };
            if let Some(client) = self.clients.get_mut(&number) {
                client.backup = None;
                client.upset(50);
            }
            let place = self.backup_place_apart(ground.registry, ground.plant, gb, 0, host);
            if let Some((at, solid)) = place.filter(|&(at, _)| at != gear)
                && let Some(client) = self.clients.get_mut(&number)
            {
                client.backup = Some((at, gb, solid));
            }
        }
        for number in leaving {
            self.leave(ground, number, Leaving::Unhappy);
        }
        self.lose_contract_data(ground, loss);
        // Whatever is left on the machine has to be set up afresh. Losing
        // only backups leaves what it runs alone.
        if primary {
            self.wipe(ground.registry, gear);
        }
    }

    /// Gives the technician a new drive for each dead one there is a spare
    /// for.
    pub(super) fn fit_spares(&mut self, ground: &mut Ground<'_>) {
        for (&(gear, slot), fault) in &mut self.failed {
            if fault.queued || fault.swapped || !self.members.contains_key(&gear) {
                continue;
            }
            let best = ground.plant.best_stand_in(ground.registry, &fault.part);
            if let Some(wear) = best.and_then(|(kind, at)| ground.plant.unshelve_drive(&kind, at)) {
                fault.fitted = Some(wear);
                fault.queued = true;
                ground.plant.add_swap_work(ground.registry, gear, slot);
            }
        }
    }

    /// The technician has fitted a new drive.
    pub(crate) fn swap_done(&mut self, ground: &mut Ground<'_>, gear: u32, slot: Slot) {
        if self.start_copy(ground, gear, slot) {
            return;
        }
        let hardware_of = |groups: &[Group]| {
            groups
                .iter()
                .find(|g| g.drives.iter().any(|&(s, _)| s == slot))
                .is_some_and(|g| g.hardware)
        };
        let hardware = hardware_of(&self.arrays(ground.registry, ground.plant, gear));
        let Some(fault) = self.failed.get_mut(&(gear, slot)) else {
            return;
        };
        fault.swapped = true;
        fault.queued = false;
        // The dead one is thrown away.
        let fitted = fault.fitted.take().unwrap_or_default();
        ground.plant.fit_drive(gear, slot, fitted);
        if fault.lost || fault.rebuild == Some(0) {
            // Nothing to copy back.
            self.failed.remove(&(gear, slot));
        } else if fault.rebuild.is_none() {
            fault.rebuild = Some(rebuild_minutes(ground.registry, &fault.part, hardware));
        }
    }

    /// Rebuilds go on while the machine has its network, which stands for
    /// its being up.
    pub(super) fn rebuild(&mut self, ground: &mut Ground<'_>, network: &Network) {
        let step = super::SAMPLE_MINUTES;
        let mut done = Vec::new();
        for (&(gear, slot), fault) in &mut self.failed {
            if let Some(left) = fault.rebuild
                && left > 0
                && network.online.contains_key(&gear)
            {
                fault.rebuild = Some(left.saturating_sub(step));
            }
            if fault.rebuild == Some(0) && fault.swapped {
                done.push((gear, slot));
            }
        }
        for (gear, slot) in done {
            self.failed.remove(&(gear, slot));
            let server = ground
                .plant
                .item(gear)
                .map_or_else(String::new, |g| g.name.clone());
            self.tell(ground.date, &server, "", Event::Rebuilt);
        }
    }

    /// Whole days since a server's drives went into service.
    pub fn drive_age_days(&self, gear: u32) -> Option<u32> {
        self.born.get(&gear).map(|&b| self.day.saturating_sub(b))
    }

    /// Calls off swaps that the technician no longer has on their list, so
    /// that the spare can be given again.
    pub(super) fn check_swaps(&mut self, plant: &mut Plant) {
        for (&(gear, slot), fault) in &mut self.failed {
            if fault.queued && !plant.has_swap_work(gear, slot) {
                fault.queued = false;
                if let Some(wear) = fault.fitted.take() {
                    plant.shelve_drive(fault.part.clone(), wear);
                }
            }
        }
        self.check_replacements(plant);
    }
}
