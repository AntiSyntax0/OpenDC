//! Parts on sale: now and then one kind of part is cheaper for a few days.

use super::security::dice;
use super::{Business, Event, Ground};

/// The kinds of part that go on sale.
const KINDS: [(&str, &str); 8] = [
    ("cpu", "Processors"),
    ("memory", "Memory"),
    ("drive", "Drives"),
    ("nic", "Network cards"),
    ("accelerator", "Accelerators"),
    ("switch", "Switches"),
    ("cooler", "Coolers"),
    ("psu", "Power supplies"),
];
/// Chance in a thousand each day that a sale starts, while none is on.
const START_MILLI: u32 = 70;
/// The sale lasts 3 to 5 days, and takes 15 to 35 percent off.
const SHORTEST: u8 = 3;
const LONGEST: u8 = 5;
const LEAST_OFF: u32 = 15;
const MOST_OFF: u32 = 35;
const SALT: u64 = 0x5A1E_0000;

impl Business {
    /// Days left of the sale that is on.
    pub fn sale_days(&self) -> u8 {
        self.sale_days
    }

    /// A day of sales: one ends, or one may begin.
    pub(super) fn sales_day(&mut self, ground: &mut Ground<'_>) {
        let (seed, today) = (self.security_seed, self.day);
        let roll = |k: u64, below: u32| dice(seed, today, SALT + k, below);
        if self.sale_days > 0 {
            self.sale_days -= 1;
            if self.sale_days == 0 {
                ground.shop.set_sale(None);
            }
            return;
        }
        if roll(0, 1000) >= START_MILLI {
            return;
        }
        let kinds: Vec<(&str, &str)> = KINDS
            .into_iter()
            .filter(|(k, _)| has_parts(ground.registry, k))
            .collect();
        if kinds.is_empty() {
            return;
        }
        let (kind, label) = kinds[roll(1, kinds.len() as u32) as usize];
        let off = LEAST_OFF + roll(2, MOST_OFF - LEAST_OFF + 1);
        self.sale_days = SHORTEST + roll(3, u32::from(LONGEST - SHORTEST) + 1) as u8;
        ground.shop.set_sale(Some((kind.to_owned(), off as u8)));
        self.tell(ground.date, label, &off.to_string(), Event::SaleBegins);
    }
}

fn has_parts(registry: &opendc_data::Registry, kind: &str) -> bool {
    match kind {
        "cpu" => !registry.cpu.is_empty(),
        "memory" => !registry.memory.is_empty(),
        "drive" => !registry.drive.is_empty(),
        "nic" => !registry.nic.is_empty(),
        "accelerator" => !registry.accelerator.is_empty(),
        "switch" => !registry.switch.is_empty(),
        "cooler" => !registry.cooler.is_empty(),
        "psu" => !registry.psu.is_empty(),
        _ => false,
    }
}
