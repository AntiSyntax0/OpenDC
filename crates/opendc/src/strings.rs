//! Interface text from the mods' language files.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_sim::business::LEVEL_POINTS;

/// A place on the ladder of reputation, in words: a level, and any points
/// into it. `total` counts the points of every level.
pub fn standing(strings: &Strings, total: u32) -> String {
    let level = (total / LEVEL_POINTS + 1).to_string();
    match total % LEVEL_POINTS {
        0 => strings.with("ui.level", &level),
        points => strings
            .with("ui.level_points", &level)
            .replacen("{}", &points.to_string(), 1),
    }
}

#[derive(Default)]
pub struct Strings {
    text: BTreeMap<String, String>,
    /// Keys that were asked for and not found, to catch gaps in tests.
    missing: RefCell<BTreeSet<String>>,
}

impl Strings {
    pub fn new(registry: &Registry, language: &str) -> Self {
        let mut text = BTreeMap::new();
        // English first, so it fills any gaps.
        for code in ["en", language] {
            if let Some(table) = registry.lang.get(code) {
                text.extend(table.clone());
            }
        }
        Self {
            text,
            missing: RefCell::default(),
        }
    }

    fn find(&self, key: &str) -> Option<String> {
        let found = self.text.get(key).cloned();
        if found.is_none() {
            self.missing.borrow_mut().insert(key.to_owned());
        }
        found
    }

    /// The text for `key`, or the key itself so a gap is easy to see.
    pub fn get(&self, key: &str) -> String {
        self.find(key).unwrap_or_else(|| key.to_owned())
    }

    /// [`Strings::get`] with `{}` replaced by `value`.
    pub fn with(&self, key: &str, value: &str) -> String {
        self.get(key).replacen("{}", value, 1)
    }

    /// The label of a data field. A mod's own field names stay readable.
    pub fn field(&self, name: &str) -> String {
        self.find(&format!("ui.field.{name}"))
            .unwrap_or_else(|| name.replace('_', " "))
    }

    /// The text for one of a field's fixed choices.
    pub fn value(&self, value: &str) -> String {
        self.find(&format!("ui.value.{value}"))
            .unwrap_or_else(|| value.to_owned())
    }

    #[cfg(test)]
    pub fn take_missing(&self) -> Vec<String> {
        std::mem::take(&mut *self.missing.borrow_mut())
            .into_iter()
            .collect()
    }
}
