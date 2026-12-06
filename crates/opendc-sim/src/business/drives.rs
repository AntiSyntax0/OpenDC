//! Drives wear as they run. The company can read how far each has gone, and
//! change one before it dies.

use opendc_data::defs::Media;
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::storage::{age_percent, rebuild_minutes};
use super::{Business, Event, Ground};
use crate::plant::{DriveWear, Plant, WORN_OUT_PPM};
use crate::server::Slot;
use crate::{CommandError as E, Complexity, Skill};

/// A drive that has run for less than this may be one that was bad from the
/// start.
const INFANT_HOURS: u32 = 30 * 24;
const INFANT_PERCENT: u64 = 150;
/// A solid state drive starts to fail more often past this much of its rated
/// writes, and much more often past all of them.
const SSD_SOUND_PPM: u32 = 200_000;
const SSD_PERCENT_A_POINT: u64 = 3;
const SSD_SPENT_PERCENT_A_POINT: u64 = 20;
/// Whole drive writes a day, in thousandths, with clients on a server and
/// without.
const BUSY_WRITES: u32 = 200;
const IDLE_WRITES: u32 = 20;
/// At the engineer level, how often wear gives a sign before it kills, in
/// percent. At the technician level it always does.
const SIGNS_PERCENT: u32 = 60;
/// How often a drive that dies out of the blue gives a short warning first, in
/// percent, at the technician and engineer levels. Experts get none.
const SUDDEN_SIGNS_TECHNICIAN: u32 = 50;
const SUDDEN_SIGNS_ENGINEER: u32 = 25;
/// How long that warning is: the least, and how many days above it.
const SUDDEN_DAYS: (u32, u32) = (1, 3);
const SUDDEN_BAD_SECTORS: (u32, u32) = (2, 6);
/// How much likelier a drive is to die while an array beside it rebuilds, in
/// percent of its usual chance: the rebuild reads every drive in full.
const REBUILD_STRAIN_PERCENT: u64 = 300;
/// How long a failing drive has: the least, and how many days above it.
const DAYS_LEFT: (u32, u32) = (5, 10);
const FIRST_BAD_SECTORS: (u32, u32) = (8, 24);
const MORE_BAD_SECTORS: u32 = 40;
/// Failure rates are given in hundredths of a percent a year.
const CHANCES: u64 = 365 * 10_000 * 100 * 100;

pub const MIN_LIMIT_HOURS: u32 = 5_000;
pub const MAX_LIMIT_HOURS: u32 = 100_000;
pub const MIN_LIMIT_PERCENT: u8 = 10;
pub const MAX_LIMIT_PERCENT: u8 = 100;

/// When the company calls a drive worn, and what is done about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveCare {
    /// A spinning drive is worn from this many hours.
    pub hours: u32,
    /// A solid state drive is worn from this much of its rated writes.
    pub percent: u8,
    /// Whether the technician changes worn and failing drives by themselves.
    /// Only at the technician level.
    pub auto: bool,
}

impl Default for DriveCare {
    fn default() -> Self {
        Self {
            hours: 45_000,
            percent: 80,
            auto: false,
        }
    }
}

/// What a drive is warned about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveAlert {
    /// It has bad sectors, and will not last.
    Failing,
    /// It is past the company's limit.
    Worn,
}

/// A working drive being changed for a spare.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replacement {
    /// The kind of drive.
    pub part: Id,
    /// The spare that goes in.
    pub spare: DriveWear,
    /// Minutes of copying left, once the technician has fitted the spare.
    /// None while the job waits.
    pub copying: Option<u32>,
    /// Whether the server is out of service while the drive is copied.
    pub offline: bool,
}

impl Replacement {
    pub fn stops_the_server(&self) -> bool {
        self.offline && self.copying.is_some()
    }
}

/// A day's writes on a solid state drive, in millionths of its rating.
fn day_of_writes(registry: &Registry, part: &Id, busy: bool) -> u32 {
    let Some(drive) = registry.drive.get(part).map(|d| &d.spec.item) else {
        return 0;
    };
    if drive.media != Media::Ssd {
        return 0;
    }
    // A drive with no rating is taken for a modest one.
    let rating = drive.endurance_tbw.unwrap_or(drive.capacity_gb * 3 / 5);
    let writes = if busy { BUSY_WRITES } else { IDLE_WRITES };
    drive.capacity_gb.saturating_mul(writes) / rating.max(1)
}

/// How much more often than its rating a drive fails for being worn, in
/// percent on top.
fn wear_percent(media: Media, wear: &DriveWear) -> u64 {
    match media {
        Media::Hdd => age_percent(wear.hours / 24).saturating_sub(100),
        Media::Ssd => {
            let points = |ppm: u32| u64::from(ppm / (WORN_OUT_PPM / 100));
            let over = points(wear.written_ppm.saturating_sub(SSD_SOUND_PPM));
            let spent = points(wear.written_ppm.saturating_sub(WORN_OUT_PPM));
            over * SSD_PERCENT_A_POINT + spent * SSD_SPENT_PERCENT_A_POINT
        }
    }
}

impl Business {
    pub fn drive_care(&self) -> DriveCare {
        self.drive_care
    }

    /// What the player is warned about a drive. Experts read the numbers for
    /// themselves.
    pub fn drive_alert(&self, media: Media, wear: &DriveWear) -> Option<DriveAlert> {
        if self.level_of(Skill::Hardware) == Complexity::Expert {
            return None;
        }
        if wear.failing() {
            return Some(DriveAlert::Failing);
        }
        let worn = match media {
            Media::Hdd => wear.hours >= self.drive_care.hours,
            Media::Ssd => wear.percent() >= u32::from(self.drive_care.percent),
        };
        worn.then_some(DriveAlert::Worn)
    }

    /// A working drive that is being changed.
    pub fn replacement(&self, gear: u32, slot: Slot) -> Option<&Replacement> {
        self.replacing.get(&(gear, slot))
    }

    /// Every working drive that is being changed.
    pub fn replacements(&self) -> impl Iterator<Item = (u32, Slot, &Replacement)> {
        self.replacing.iter().map(|(&(g, s), r)| (g, s, r))
    }

    /// Whether the data on a drive is also on others, so that a server can
    /// stay up while it is changed. A server in no pool has no data to keep
    /// it down for.
    pub fn can_change_live(
        &self,
        registry: &Registry,
        plant: &Plant,
        gear: u32,
        slot: Slot,
    ) -> bool {
        let groups = self.arrays(registry, plant, gear);
        let Some(group) = groups
            .iter()
            .find(|g| g.drives.iter().any(|&(s, _)| s == slot))
        else {
            return true;
        };
        let short = group
            .drives
            .iter()
            .filter(|&&(s, _)| {
                group.spare != Some(s) && self.failed.get(&(gear, s)).is_some_and(|f| f.exposes())
            })
            .count();
        group.spare == Some(slot) || group.survives() > short
    }

    /// The minutes of copying that changing a drive would take.
    pub fn copy_minutes(&self, registry: &Registry, plant: &Plant, gear: u32, slot: Slot) -> u32 {
        let live = self.can_change_live(registry, plant, gear, slot);
        let groups = self.arrays(registry, plant, gear);
        let group = groups
            .iter()
            .find(|g| g.drives.iter().any(|&(s, _)| s == slot));
        match group {
            Some(group) if group.spare != Some(slot) => {
                let part = group.drives.iter().find(|&&(s, _)| s == slot);
                part.map_or(0, |(_, part)| {
                    // With the server down the drive is cloned at full speed.
                    rebuild_minutes(registry, part, !live || group.hardware)
                })
            }
            _ => 0,
        }
    }

    pub(crate) fn set_drive_care(&mut self, care: DriveCare) -> Result<(), E> {
        if care == self.drive_care {
            return Err(E::NothingToDo);
        }
        if !(MIN_LIMIT_HOURS..=MAX_LIMIT_HOURS).contains(&care.hours)
            || !(MIN_LIMIT_PERCENT..=MAX_LIMIT_PERCENT).contains(&care.percent)
        {
            return Err(E::BadDriveLimit);
        }
        if care.auto && self.level_of(Skill::Hardware) != Complexity::Technician {
            return Err(E::NoAutoDrives);
        }
        self.drive_care = care;
        Ok(())
    }

    /// Asks the technician to change a working drive for the best spare.
    pub(crate) fn replace_drive(
        &mut self,
        ground: &mut Ground<'_>,
        gear: u32,
        slot: Slot,
    ) -> Result<(), E> {
        let drives = ground.plant.drives_in(ground.registry, gear);
        let part = drives.iter().find(|&&(s, _)| s == slot);
        let part = part.ok_or(E::NoSuchDrive)?.1.clone();
        if self.failed.contains_key(&(gear, slot)) {
            return Err(E::DriveDead);
        }
        if self.replacing.contains_key(&(gear, slot)) {
            return Err(E::AlreadyReplacing);
        }
        let best = ground.plant.best_stand_in(ground.registry, &part);
        let spare = best
            .and_then(|(kind, at)| ground.plant.unshelve_drive(&kind, at))
            .ok_or(E::NoSpareDrive)?;
        self.replacing.insert(
            (gear, slot),
            Replacement {
                part,
                spare,
                copying: None,
                offline: false,
            },
        );
        ground.plant.add_swap_work(ground.registry, gear, slot);
        Ok(())
    }

    /// Throws a spare drive away.
    pub(crate) fn discard_drive(plant: &mut Plant, part: &Id, index: u32) -> Result<(), E> {
        let index = usize::try_from(index).map_err(|_| E::NoSuchDrive)?;
        plant.unshelve_drive(part, index).ok_or(E::NoSuchDrive)?;
        Ok(())
    }

    /// The technician has put in the spare for a working drive. The copying
    /// starts. Returns whether there was such a job.
    pub(super) fn start_copy(&mut self, ground: &mut Ground<'_>, gear: u32, slot: Slot) -> bool {
        if !self.replacing.contains_key(&(gear, slot)) {
            return false;
        }
        let live = self.can_change_live(ground.registry, ground.plant, gear, slot);
        let minutes = self.copy_minutes(ground.registry, ground.plant, gear, slot);
        if let Some(replacement) = self.replacing.get_mut(&(gear, slot)) {
            replacement.copying = Some(minutes);
            replacement.offline = !live;
        }
        if minutes == 0 {
            self.finish_replacement(ground, gear, slot);
        }
        true
    }

    /// The new drive has the data: the old one goes to the store.
    fn finish_replacement(&mut self, ground: &mut Ground<'_>, gear: u32, slot: Slot) {
        let Some(replacement) = self.replacing.remove(&(gear, slot)) else {
            return;
        };
        let old = ground.plant.fit_drive(gear, slot, replacement.spare);
        ground.plant.shelve_drive(replacement.part.clone(), old);
        let drive = ground.registry.name_of(&replacement.part);
        let drive = drive.unwrap_or_default().to_owned();
        let server = ground
            .plant
            .item(gear)
            .map_or_else(String::new, |g| g.name.clone());
        self.tell(ground.date, &server, &drive, Event::DriveReplaced);
    }

    /// Copying goes on while the server is in its place.
    pub(super) fn copy_drives(&mut self, ground: &mut Ground<'_>) {
        let mut done = Vec::new();
        for (&(gear, slot), replacement) in &mut self.replacing {
            if let Some(left) = replacement.copying
                && ground.plant.item(gear).is_some_and(|g| g.installed)
            {
                let left = left.saturating_sub(super::SAMPLE_MINUTES);
                replacement.copying = Some(left);
                if left == 0 {
                    done.push((gear, slot));
                }
            }
        }
        for (gear, slot) in done {
            self.finish_replacement(ground, gear, slot);
        }
    }

    /// Returns the spare of a job the technician no longer has on their list.
    pub(super) fn check_replacements(&mut self, plant: &mut Plant) {
        let dropped: Vec<(u32, Slot)> = self
            .replacing
            .iter()
            .filter(|&(&(g, s), r)| r.copying.is_none() && !plant.has_swap_work(g, s))
            .map(|(&at, _)| at)
            .collect();
        for at in dropped {
            if let Some(replacement) = self.replacing.remove(&at) {
                plant.shelve_drive(replacement.part, replacement.spare);
            }
        }
    }

    /// A drive that dies while it is being changed is dealt with as any other
    /// dead one.
    pub(super) fn give_up_replacement(&mut self, plant: &mut Plant, gear: u32, slot: Slot) {
        if let Some(replacement) = self.replacing.remove(&(gear, slot)) {
            plant.drop_swap_work(gear, slot);
            plant.shelve_drive(replacement.part, replacement.spare);
        }
    }

    /// With the technician told to, changes one drive at a time in each
    /// server for a sound spare.
    pub(super) fn auto_replace(&mut self, ground: &mut Ground<'_>) {
        if !self.drive_care.auto || self.level_of(Skill::Hardware) != Complexity::Technician {
            return;
        }
        let servers: Vec<u32> = self.members.keys().copied().collect();
        for gear in servers {
            let busy = self.replacing.keys().any(|&(g, _)| g == gear)
                || self.faults_on(gear).next().is_some();
            if busy || !ground.plant.item(gear).is_some_and(|g| g.installed) {
                continue;
            }
            // The failing ones come first.
            let mut wanted: Vec<(bool, Slot, Id)> = ground
                .plant
                .drives_in(ground.registry, gear)
                .into_iter()
                .filter_map(|(slot, part)| {
                    let media = ground.registry.drive.get(&part)?.spec.item.media;
                    let wear = ground.plant.drive_wear(gear, slot);
                    let alert = self.drive_alert(media, &wear)?;
                    Some((alert != DriveAlert::Failing, slot, part))
                })
                .collect();
            wanted.sort_by_key(|&(later, slot, _)| (later, slot));
            for (_, slot, part) in wanted {
                let Some(media) = ground.registry.drive.get(&part).map(|d| d.spec.item.media)
                else {
                    continue;
                };
                let best = ground.plant.best_stand_in(ground.registry, &part);
                let sound = best.is_some_and(|(kind, at)| {
                    let spare = ground.plant.spare_drives(&kind)[at];
                    self.drive_alert(media, &spare).is_none()
                });
                if sound && self.replace_drive(ground, gear, slot).is_ok() {
                    break;
                }
            }
        }
    }

    /// A day in the life of every drive that is powered: they wear, and some
    /// of those in service die.
    pub(super) fn age_drives(&mut self, ground: &mut Ground<'_>) {
        let servers: Vec<u32> = ground
            .plant
            .gear()
            .filter(|(_, g)| g.installed)
            .map(|(id, _)| id)
            .collect();
        for gear in servers {
            let drives = ground.plant.drives_in(ground.registry, gear);
            if drives.is_empty() {
                continue;
            }
            let pooled = self.members.contains_key(&gear);
            let used: Vec<Slot> = self
                .arrays(ground.registry, ground.plant, gear)
                .into_iter()
                .flat_map(|g| g.drives)
                .map(|(slot, _)| slot)
                .collect();
            if pooled {
                self.born.entry(gear).or_insert(self.day);
            }
            let busy = self.occupied(gear);
            for (slot, part) in drives {
                if self.failed.contains_key(&(gear, slot)) {
                    continue;
                }
                let dies = used.contains(&slot) && self.roll_drive(ground, gear, slot, &part);
                let wear = ground.plant.drive_wear_mut(gear, slot);
                wear.hours = wear.hours.saturating_add(24);
                let writes = day_of_writes(ground.registry, &part, busy && used.contains(&slot));
                wear.written_ppm = wear.written_ppm.saturating_add(writes);
                if dies {
                    self.fail_drive(ground, gear, slot);
                }
            }
        }
    }

    /// Whether a drive in service dies today. Wear may show itself first.
    fn roll_drive(&mut self, ground: &mut Ground<'_>, gear: u32, slot: Slot, part: &Id) -> bool {
        let Some(drive) = ground.registry.drive.get(part).map(|d| &d.spec.item) else {
            return false;
        };
        let (media, rate) = (drive.media, u64::from(drive.yearly_failure_bp));
        let wear = ground.plant.drive_wear(gear, slot);
        // A failing drive has its days numbered, and nothing else happens to
        // it meanwhile.
        if wear.failing() {
            let more = 1 + ground.rng.below(MORE_BAD_SECTORS);
            let wear = ground.plant.drive_wear_mut(gear, slot);
            wear.bad_sectors = wear.bad_sectors.saturating_add(more);
            wear.days_left -= 1;
            return wear.days_left == 0;
        }
        // A dense case has one of these in every node.
        let nodes = self.members.get(&gear).map_or(1, |m| m.nodes.max(1));
        // Heat wears drives out: twice as fast after an hour of fast fans in
        // a day, and three times after six.
        // So does air that is too dry or too damp.
        let heat = ground
            .plant
            .item(gear)
            .map_or(100, |g| g.climate.stress_percent());
        let strain = if self.rebuilding_beside(ground.registry, ground.plant, gear, slot) {
            REBUILD_STRAIN_PERCENT
        } else {
            100
        };
        let each =
            rate * u64::from(nodes) * u64::from(self.failure_percent) * heat / 100 * strain / 100;
        let new = if wear.hours < INFANT_HOURS {
            INFANT_PERCENT
        } else {
            100
        };
        let sudden = u128::from(each * new) * u128::from(u32::MAX);
        let from_wear = u128::from(each * wear_percent(media, &wear)) * u128::from(u32::MAX);
        let roll = u128::from(ground.rng.below(u32::MAX)) * u128::from(CHANCES);
        if roll < sudden {
            // Some drives that die out of the blue say so a day or two before.
            let chance = match self.level_of(Skill::Hardware) {
                Complexity::Technician => SUDDEN_SIGNS_TECHNICIAN,
                Complexity::Engineer => SUDDEN_SIGNS_ENGINEER,
                Complexity::Expert => 0,
            };
            if chance == 0 || ground.rng.below(100) >= chance {
                return true;
            }
            let days = SUDDEN_DAYS.0 + ground.rng.below(SUDDEN_DAYS.1);
            let sectors = SUDDEN_BAD_SECTORS.0 + ground.rng.below(SUDDEN_BAD_SECTORS.1);
            self.show_signs(ground, (gear, slot), part, days, sectors);
            return false;
        }
        if roll >= sudden + from_wear {
            return false;
        }
        let warns = match self.level_of(Skill::Hardware) {
            Complexity::Technician => true,
            Complexity::Engineer => ground.rng.below(100) < SIGNS_PERCENT,
            Complexity::Expert => false,
        };
        if !warns {
            return true;
        }
        let days = DAYS_LEFT.0 + ground.rng.below(DAYS_LEFT.1);
        let sectors = FIRST_BAD_SECTORS.0 + ground.rng.below(FIRST_BAD_SECTORS.1);
        self.show_signs(ground, (gear, slot), part, days, sectors);
        false
    }

    /// A drive starts to fail, with its days numbered, and the company is told.
    fn show_signs(
        &mut self,
        ground: &mut Ground<'_>,
        (gear, slot): (u32, Slot),
        part: &Id,
        days: u32,
        sectors: u32,
    ) {
        let wear = ground.plant.drive_wear_mut(gear, slot);
        wear.days_left = u8::try_from(days).unwrap_or(u8::MAX);
        wear.bad_sectors = sectors;
        let drive = ground.registry.name_of(part).unwrap_or_default().to_owned();
        let server = ground
            .plant
            .item(gear)
            .map_or_else(String::new, |g| g.name.clone());
        self.tell(ground.date, &server, &drive, Event::DriveFailing);
    }

    /// Gives wear to the drives of a game saved before they had any, going by
    /// how long each server has been in service.
    pub(crate) fn guess_wear(
        &mut self,
        registry: &Registry,
        plant: &mut Plant,
        rng: &mut crate::Rng,
    ) {
        let servers: Vec<u32> = plant.gear().map(|(id, _)| id).collect();
        for gear in servers {
            let days = self.drive_age_days(gear).unwrap_or(0);
            for (slot, part) in plant.drives_in(registry, gear) {
                let Some(mut wear) = crate::plant::delivered_drive(registry, rng, &part) else {
                    continue;
                };
                wear.hours = wear.hours.saturating_add(days.saturating_mul(24));
                let writes = day_of_writes(registry, &part, true).saturating_mul(days);
                wear.written_ppm = wear.written_ppm.saturating_add(writes);
                plant.fit_drive(gear, slot, wear);
            }
        }
        for (part, count) in plant.unnoted_spare_drives(registry) {
            for _ in 0..count {
                if let Some(wear) = crate::plant::delivered_drive(registry, rng, &part) {
                    plant.note_spare(part.clone(), wear);
                }
            }
        }
    }
}
