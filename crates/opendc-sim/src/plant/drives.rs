//! How worn each drive is: the ones in servers, and the spares in the store.

use opendc_data::defs::Media;
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Kind, Plant, Stock};
use crate::Rng;
use crate::server::Slot;

/// The whole of a solid state drive's rated writes, in millionths.
pub const WORN_OUT_PPM: u32 = 1_000_000;
/// Where a drive bought used may be: the least, and how far above it.
const USED_HDD_HOURS: (u32, u32) = (20_000, 35_000);
const USED_SSD_HOURS: (u32, u32) = (10_000, 30_000);
const USED_SSD_PPM: (u32, u32) = (150_000, 550_000);

/// What one drive has been through. It stays with the drive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveWear {
    /// Hours it has been powered.
    pub hours: u32,
    /// How much of a solid state drive's rated writes are used up, in
    /// millionths. Always zero for a spinning one.
    pub written_ppm: u32,
    /// Sectors it has given up on. Any at all mean it is on its way out.
    pub bad_sectors: u32,
    /// Days it has left once it is failing, or zero.
    pub(crate) days_left: u8,
}

impl DriveWear {
    pub fn failing(&self) -> bool {
        self.days_left > 0
    }

    /// Whole percent of a solid state drive's rated writes used up.
    pub fn percent(&self) -> u32 {
        self.written_ppm / (WORN_OUT_PPM / 100)
    }

    /// The wear of a drive as a supplier sends it.
    pub(crate) fn delivered(rng: &mut Rng, media: Media, used: bool) -> Self {
        if !used {
            return Self::default();
        }
        let mut within = |(least, more): (u32, u32)| least + rng.below(more);
        match media {
            Media::Hdd => Self {
                hours: within(USED_HDD_HOURS),
                ..Self::default()
            },
            Media::Ssd => Self {
                hours: within(USED_SSD_HOURS),
                written_ppm: within(USED_SSD_PPM),
                ..Self::default()
            },
        }
    }

    /// What sets one drive apart as the better one to fit.
    fn rank(&self) -> (bool, u32, u32) {
        (self.failing(), self.written_ppm, self.hours)
    }
}

/// The drive parts whose spares can stand in for a drive of `part`, itself
/// first: the same media, connection, size and capacity, and the same grade,
/// whether they are sold new or used. The server keeps the figures of the part
/// it was designed with; the spare brings its own wear.
pub fn stand_ins(registry: &Registry, part: &Id) -> Vec<Id> {
    let Some(wanted) = registry.drive.get(part).map(|d| &d.spec.item) else {
        return Vec::new();
    };
    let mut found = vec![part.clone()];
    for (id, entry) in &registry.drive {
        let drive = &entry.spec.item;
        if id != part
            && drive.media == wanted.media
            && drive.interface == wanted.interface
            && drive.form == wanted.form
            && drive.capacity_gb == wanted.capacity_gb
            && drive.grade == wanted.grade
        {
            found.push(id.clone());
        }
    }
    found
}

/// A drive as a supplier sends it, or nothing if the part is no drive.
pub(crate) fn delivered(registry: &Registry, rng: &mut Rng, part: &Id) -> Option<DriveWear> {
    let media = registry.drive.get(part)?.spec.item.media;
    let used = registry.listing(part).is_some_and(|l| l.used);
    Some(DriveWear::delivered(rng, media, used))
}

impl Plant {
    /// The wear of a drive in a server.
    pub fn drive_wear(&self, gear: u32, slot: Slot) -> DriveWear {
        self.wear.get(&(gear, slot)).copied().unwrap_or_default()
    }

    pub(crate) fn drive_wear_mut(&mut self, gear: u32, slot: Slot) -> &mut DriveWear {
        self.wear.entry((gear, slot)).or_default()
    }

    /// The drives of a server, whether or not any system uses them.
    pub fn drives_in(&self, registry: &Registry, gear: u32) -> Vec<(Slot, Id)> {
        let Some(Kind::Server { design, .. }) = self.item(gear).map(|g| &g.kind) else {
            return Vec::new();
        };
        design
            .parts()
            .iter()
            .filter(|fit| registry.drive.contains_key(&fit.part))
            .map(|fit| (fit.slot, fit.part.clone()))
            .collect()
    }

    /// The wear of every spare drive of a kind.
    pub fn spare_drives(&self, part: &Id) -> &[DriveWear] {
        self.shelf.get(part).map_or(&[], Vec::as_slice)
    }

    /// Every kind of spare drive, with the wear of each.
    pub fn drive_shelf(&self) -> impl Iterator<Item = (&Id, &[DriveWear])> {
        self.shelf.iter().map(|(part, all)| (part, all.as_slice()))
    }

    /// The best spare of a kind, by its place among them.
    pub fn best_spare(&self, part: &Id) -> Option<usize> {
        let all = self.spare_drives(part).iter().enumerate();
        all.min_by_key(|(_, wear)| wear.rank()).map(|(i, _)| i)
    }

    /// The best spare that can stand in for a drive of `part`, new or used:
    /// which kind it is, and its place among that kind. A spare of the very
    /// same part wins a tie.
    pub fn best_stand_in(&self, registry: &Registry, part: &Id) -> Option<(Id, usize)> {
        stand_ins(registry, part)
            .into_iter()
            .filter_map(|kind| {
                let at = self.best_spare(&kind)?;
                Some((self.spare_drives(&kind)[at].rank(), kind, at))
            })
            .min_by_key(|(rank, ..)| *rank)
            .map(|(_, kind, at)| (kind, at))
    }

    /// Puts a drive in the store.
    pub(crate) fn shelve_drive(&mut self, part: Id, wear: DriveWear) {
        let stock = Stock {
            part: part.clone(),
            length_m: 0,
        };
        *self.spares.entry(stock).or_default() += 1;
        self.shelf.entry(part).or_default().push(wear);
    }

    /// Notes the wear of a spare that is counted already.
    pub(crate) fn note_spare(&mut self, part: Id, wear: DriveWear) {
        self.shelf.entry(part).or_default().push(wear);
    }

    /// Takes one spare drive out of the store.
    pub(crate) fn unshelve_drive(&mut self, part: &Id, at: usize) -> Option<DriveWear> {
        let all = self.shelf.get_mut(part)?;
        if at >= all.len() {
            return None;
        }
        let wear = all.remove(at);
        if all.is_empty() {
            self.shelf.remove(part);
        }
        self.take_spare(&Stock {
            part: part.clone(),
            length_m: 0,
        });
        Some(wear)
    }

    /// Puts a drive in a server's slot, and gives back the one that was there.
    pub(crate) fn fit_drive(&mut self, gear: u32, slot: Slot, wear: DriveWear) -> DriveWear {
        self.wear.insert((gear, slot), wear).unwrap_or_default()
    }

    /// The spare drives of a game saved before drives had any wear.
    pub(crate) fn unnoted_spare_drives(&self, registry: &Registry) -> Vec<(Id, u32)> {
        self.spares
            .iter()
            .filter(|(stock, _)| registry.drive.contains_key(&stock.part))
            .map(|(stock, &count)| (stock.part.clone(), count))
            .collect()
    }
}
