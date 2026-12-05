//! Servers: designs made of real parts, the rules for what fits, and what a
//! finished design can do.

mod figures;
mod helper;
mod rules;
mod shop;

use opendc_data::defs::RaidLevel;
use opendc_data::defs::{ServerDesign, SlotKind};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

pub(crate) use figures::from_the_wall;
pub use figures::{Figures, Report, report, risks};
pub use helper::complete;
pub use rules::{
    Fault, Reason, board_fits, check, cpu_of_dimm, faults, fitting_order, part_listing, slot_count,
    unavailable,
};
pub(crate) use shop::check_stock;
pub use shop::{
    ASSEMBLY_MINUTES, CARRY_MINUTES, Goods, HANDLING_MINUTES, LEAD_SPREAD, LEAD_STEP, Line,
    MAX_DESIGNS, MAX_ORDER_COUNT,
    MAX_ORDERS, MAX_PART_COUNT, Order, Sale, SaleLine, SaleLock, SavedDesign, SavedNetDesign, Shop,
    Trust, delivery_minutes, goods_minutes, goods_price, lock_on, net_delivery_minutes, net_price,
    price, trusted_with,
};

/// One place in a server that takes a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Slot {
    pub kind: SlotKind,
    /// Counted from zero.
    pub index: u8,
}

impl Slot {
    pub const fn new(kind: SlotKind, index: u8) -> Self {
        Self { kind, index }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fit {
    pub slot: Slot,
    pub part: Id,
}

/// What an array is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrayRole {
    /// Holds what the server runs.
    #[default]
    Primary,
    /// Holds nothing but backups.
    Backup,
}

/// Drives that the player has chosen to set up as one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArraySetup {
    #[serde(default)]
    pub raid: Option<RaidLevel>,
    #[serde(default)]
    pub hot_spare: bool,
    #[serde(default)]
    pub role: ArrayRole,
    /// The slots of its drives, which must all be of one kind.
    #[serde(default)]
    pub slots: Vec<Slot>,
}

/// The most arrays that can be chosen in one server.
pub const MAX_ARRAYS: usize = 8;

/// A case, a motherboard and what is fitted to them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Design {
    pub chassis: Id,
    pub board: Id,
    /// In order of slot, at most one part in each.
    #[serde(default)]
    parts: Vec<Fit>,
    /// Drives chosen into arrays. The rest are grouped by their kind, as the
    /// server's pool asks.
    #[serde(default)]
    pub arrays: Vec<ArraySetup>,
}

impl Design {
    pub fn new(chassis: Id, board: Id) -> Self {
        Self {
            chassis,
            board,
            parts: Vec::new(),
            arrays: Vec::new(),
        }
    }

    /// The fitted parts, in order of slot.
    pub fn parts(&self) -> &[Fit] {
        &self.parts
    }

    pub fn part(&self, slot: Slot) -> Option<&Id> {
        let found = self.parts.iter().find(|fit| fit.slot == slot);
        found.map(|fit| &fit.part)
    }

    /// Puts a part in a slot, in place of what was there. Whether it works is
    /// for [`faults`] to say.
    pub fn set(&mut self, slot: Slot, part: Id) {
        match self.parts.binary_search_by_key(&slot, |fit| fit.slot) {
            Ok(i) => self.parts[i].part = part,
            Err(i) => self.parts.insert(i, Fit { slot, part }),
        }
    }

    pub fn remove(&mut self, slot: Slot) {
        self.parts.retain(|fit| fit.slot != slot);
        for array in &mut self.arrays {
            array.slots.retain(|&s| s != slot);
        }
        self.arrays.retain(|a| !a.slots.is_empty());
    }

    /// Whether the parts are in order with one to a slot, as they must be.
    /// Designs from files may not be.
    pub fn is_tidy(&self) -> bool {
        self.parts.windows(2).all(|w| w[0].slot < w[1].slot)
    }

    /// Fits a part into up to `count` free slots of a kind, choosing them in
    /// the order that serves best. Returns how many were fitted.
    pub fn fill(
        &mut self,
        registry: &Registry,
        kind: SlotKind,
        part: &Id,
        count: u8,
    ) -> Result<u8, Reason> {
        let mut fitted = 0;
        let mut refused = None;
        for slot in fitting_order(registry, self, kind) {
            if fitted == count {
                break;
            }
            if self.part(slot).is_some() {
                continue;
            }
            match check(registry, self, slot, part) {
                Ok(()) => {
                    self.set(slot, part.clone());
                    fitted += 1;
                }
                Err(reason) => refused = refused.or(Some(reason)),
            }
        }
        match refused {
            Some(reason) if fitted == 0 => Err(reason),
            _ => Ok(fitted),
        }
    }

    /// Builds one of the ready-made designs that mods offer.
    pub fn from_preset(registry: &Registry, preset: &ServerDesign) -> Result<Self, Reason> {
        let mut design = Self::new(preset.chassis.clone(), preset.board.clone());
        for line in &preset.parts {
            let fitted = design.fill(registry, line.slot, &line.part, line.count)?;
            if fitted < line.count {
                return Err(Reason::new("rule.no_room", [line.part.to_string()]));
            }
        }
        match faults(registry, &design).into_iter().next() {
            Some(fault) => Err(fault.reason),
            None => Ok(design),
        }
    }
}
