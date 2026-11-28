//! How a pooled server's drives are set up, what that leaves to sell, and what
//! happens when one of them dies.

use opendc_data::defs::{ControllerMode, DriveInterface, Media, RaidLevel, SlotKind};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Event, Ground, Leaving};
use crate::CommandError as E;
use crate::plant::{Kind, Network, Plant, Stock};
use crate::server::{Design, Slot};

/// Failure rates are given in hundredths of a percent a year.
const CHANCES: u64 = 365 * 10_000 * 100 * 100;
/// New drives that are going to fail often do so early.
const INFANT_DAYS: u32 = 30;
const INFANT_PERCENT: u64 = 150;
/// After this many days a drive wears out faster with each year.
const OLD_DAYS: u32 = 2 * 365;
const OLD_PERCENT_A_YEAR: u64 = 50;
/// A rebuild in software goes at this share of the speed of one on a
/// controller, in percent.
const SOFTWARE_REBUILD_PERCENT: u64 = 70;
/// How long clients are down while their data comes back from backups.
const RESTORE_MINUTES: u16 = 8 * 60;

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

const fn fewest(level: RaidLevel) -> usize {
    match level {
        RaidLevel::Raid0 | RaidLevel::Raid1 => 2,
        RaidLevel::Raid5 => 3,
        RaidLevel::Raid6 | RaidLevel::Raid10 => 4,
    }
}

/// What an array of `n` drives, the smallest of them `smallest`, holds.
fn holds(level: RaidLevel, n: u64, smallest: u64) -> u64 {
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

/// How a server's drives come out when its pool asks for a level of RAID and
/// perhaps a hot spare. A controller card does it if it can, and otherwise
/// the system, if it can. Where there are too few drives for the level, two or
/// more are mirrored and one stands alone.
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
    let controllers: Vec<_> = design
        .parts()
        .iter()
        .filter(|f| f.slot.kind == SlotKind::Card)
        .filter_map(|f| registry.controller.get(&f.part))
        .filter(|c| c.spec.item.mode == ControllerMode::Raid)
        .collect();
    [(Media::Ssd, true), (Media::Ssd, false), (Media::Hdd, false)]
        .into_iter()
        .filter_map(|(media, nvme)| {
            let mut drives = Vec::new();
            let mut sizes = Vec::new();
            let mut interfaces: Vec<DriveInterface> = Vec::new();
            for fit in design.parts() {
                if let Some(drive) = registry.drive.get(&fit.part)
                    && drive.spec.item.media == media
                    && is_nvme(drive.spec.item.interface) == nvme
                {
                    drives.push((fit.slot, fit.part.clone()));
                    sizes.push(u64::from(drive.spec.item.capacity_gb));
                    interfaces.push(drive.spec.item.interface);
                }
            }
            if drives.is_empty() {
                return None;
            }
            let on_card = |level: RaidLevel| {
                controllers.iter().any(|c| {
                    let c = &c.spec.item;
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
            Some(Group {
                media,
                nvme,
                drives,
                level,
                hardware: level.is_some_and(on_card),
                spare,
                usable_gb,
            })
        })
        .collect()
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
    /// drive has been swapped.
    pub lost: bool,
    /// Minutes of rebuilding still to do, and nothing before it starts.
    pub rebuild: Option<u32>,
}

impl DriveFault {
    /// Whether the array is still short of a drive because of it.
    pub fn exposes(&self) -> bool {
        !(self.covered && self.rebuild == Some(0))
    }
}

/// How long it takes to rebuild onto a drive.
fn rebuild_minutes(registry: &Registry, part: &Id, hardware: bool) -> u32 {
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

/// A drive's chance of failing as it ages, in percent of its rating.
fn age_percent(days: u32) -> u64 {
    if days < INFANT_DAYS {
        INFANT_PERCENT
    } else if days < OLD_DAYS {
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

    /// Every dead drive.
    pub fn failed_drives(&self) -> impl Iterator<Item = (u32, Slot, &DriveFault)> {
        self.failed.iter().map(|(&(g, s), f)| (g, s, f))
    }

    /// Whether a server is out of service because data on it was lost.
    pub fn broken(&self, gear: u32) -> bool {
        self.faults_on(gear).any(|(_, f)| f.lost && !f.swapped)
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

    /// Works out how much of each server's solid state space is on NVMe, for
    /// a game saved before the two were counted apart.
    pub(crate) fn count_nvme(&mut self, registry: &Registry, plant: &Plant) {
        let servers: Vec<u32> = self.members.keys().copied().collect();
        for gear in servers {
            let found: u64 = self
                .arrays(registry, plant, gear)
                .iter()
                .filter(|g| g.nvme)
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
        let usable = |media: Media| {
            let gb: u64 = groups
                .iter()
                .filter(|g| g.media == media)
                .map(|g| g.usable_gb)
                .sum();
            u32::try_from(gb).unwrap_or(u32::MAX)
        };
        // The system's own RAID takes some memory, and with parity some of a
        // processor too.
        let software = groups.iter().filter(|g| g.level.is_some() && !g.hardware);
        let parity = software
            .clone()
            .any(|g| matches!(g.level, Some(RaidLevel::Raid5 | RaidLevel::Raid6)));
        let memory = u8::from(software.count() > 0);
        let (ssd, hdd) = (usable(Media::Ssd), usable(Media::Hdd));
        let nvme: u64 = groups.iter().filter(|g| g.nvme).map(|g| g.usable_gb).sum();
        let nvme = u32::try_from(nvme).unwrap_or(u32::MAX);
        if let Some(member) = self.members.get_mut(&gear) {
            let nodes = u32::from(member.nodes.max(1));
            (member.ssd_gb, member.hdd_gb) = (ssd.saturating_mul(nodes), hdd.saturating_mul(nodes));
            member.nvme_gb = nvme.saturating_mul(nodes);
            member.raid_memory_gb = memory;
            member.raid_threads = u8::from(parity);
        }
    }

    /// A day in the life of every drive in service: some may die.
    pub(super) fn age_drives(&mut self, ground: &mut Ground<'_>) {
        let servers: Vec<u32> = self.members.keys().copied().collect();
        for gear in servers {
            let Some(item) = ground.plant.item(gear) else {
                continue;
            };
            if !item.installed {
                continue;
            }
            let born = *self.born.entry(gear).or_insert(self.day);
            let age = age_percent(self.day.saturating_sub(born));
            let slots: Vec<(Slot, Id)> = self
                .arrays(ground.registry, ground.plant, gear)
                .into_iter()
                .flat_map(|g| g.drives)
                .collect();
            for (slot, part) in slots {
                if self.failed.contains_key(&(gear, slot)) {
                    continue;
                }
                let rate = ground
                    .registry
                    .drive
                    .get(&part)
                    .map_or(0, |d| u64::from(d.spec.item.yearly_failure_bp));
                // A dense case has one of these in every node.
                let nodes = self.members.get(&gear).map_or(1, |m| m.nodes.max(1));
                let odds = rate * u64::from(nodes) * age * u64::from(self.failure_percent);
                let roll = u128::from(ground.rng.below(u32::MAX)) * u128::from(CHANCES);
                if roll < u128::from(odds) * u128::from(u32::MAX) {
                    self.fail_drive(ground, gear, slot);
                }
            }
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
        let (media, nvme) = (group.media, group.nvme);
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
                rebuild,
            },
        );
        self.tell(ground.date, &server, &drive, Event::DriveFailed);
        if lost {
            self.lose_data(ground, gear, media, nvme);
        }
        self.fit_spares(ground);
    }

    /// An array is gone, and with it what was on it.
    fn lose_data(&mut self, ground: &mut Ground<'_>, gear: u32, media: Media, nvme: bool) {
        let uses = |size: &opendc_data::defs::Sizing| keeps_on(size, media, nvme);
        let mut gone = Vec::new();
        let mut homeless = Vec::new();
        for client in self.clients.values() {
            let dedicated = client.terms.product == opendc_data::defs::ProductKind::Dedicated;
            if client.host == Some(gear) && (dedicated || uses(&client.terms.size)) {
                gone.push(client.number);
            }
            if let Some((at, _, solid)) = client.backup
                && at == gear
                && solid == (media == Media::Ssd)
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
            let backed_up = self
                .client(number)
                .and_then(|c| c.backup)
                .is_some_and(|(at, ..)| at != gear);
            let Some(client) = self.clients.get_mut(&number) else {
                continue;
            };
            let (who, plan) = (client.name.clone(), client.terms.name.clone());
            let weight = client.weight();
            if backed_up {
                client.down_minutes = (client.down_minutes + RESTORE_MINUTES).min(24 * 60);
                client.upset(100);
                self.tell(ground.date, &who, &plan, Event::Restored);
            } else {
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
            let gb = self
                .client(number)
                .and_then(|c| c.backup)
                .map_or(0, |(_, gb, _)| gb);
            if let Some(client) = self.clients.get_mut(&number) {
                client.backup = None;
                client.upset(50);
            }
            let place = self.backup_place(ground.registry, ground.plant, gb);
            if let Some((at, solid)) = place.filter(|&(at, _)| at != gear)
                && let Some(client) = self.clients.get_mut(&number)
            {
                client.backup = Some((at, gb, solid));
            }
        }
        for number in leaving {
            self.leave(ground, number, Leaving::Unhappy);
        }
        self.lose_contract_data(ground, gear, media, nvme);
        // Whatever is left on the machine has to be set up afresh.
        self.wipe(ground.registry, gear);
    }

    /// Gives the technician a new drive for each dead one there is a spare
    /// for.
    pub(super) fn fit_spares(&mut self, ground: &mut Ground<'_>) {
        for (&(gear, slot), fault) in &mut self.failed {
            if fault.queued || fault.swapped || !self.members.contains_key(&gear) {
                continue;
            }
            let stock = Stock {
                part: fault.part.clone(),
                length_m: 0,
            };
            if ground.plant.take_spare(&stock) {
                fault.queued = true;
                ground.plant.add_swap_work(gear, slot);
            }
        }
    }

    /// The technician has fitted a new drive.
    pub(crate) fn swap_done(&mut self, ground: &mut Ground<'_>, gear: u32, slot: Slot) {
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
    pub(super) fn check_swaps(&mut self, plant: &Plant) {
        for (&(gear, slot), fault) in &mut self.failed {
            if fault.queued && !plant.has_swap_work(gear, slot) {
                fault.queued = false;
            }
        }
    }
}
