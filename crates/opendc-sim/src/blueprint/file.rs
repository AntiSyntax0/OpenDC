//! A blueprint as a file: what players keep, pass on and put in mods.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::Blueprint;
use crate::MAX_NAME_CHARS;

/// The layout of the file. Raised if one is ever made that older versions
/// would read wrongly.
pub const BLUEPRINT_FORMAT: u32 = 2;
/// Larger files than this are not blueprints.
pub const MAX_BLUEPRINT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TAGS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintFile {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(flatten)]
    pub blueprint: Blueprint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlueprintFileError {
    TooLarge,
    /// Not a blueprint, or damaged. Says what is wrong.
    Unreadable(String),
    /// Made by a newer version of the game.
    Newer,
    /// Read, but it does not hold together.
    Unsound,
}

impl std::fmt::Display for BlueprintFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => f.write_str("the file is too large for a blueprint"),
            Self::Unreadable(why) => write!(f, "not a blueprint: {why}"),
            Self::Newer => f.write_str("the blueprint is from a newer version"),
            Self::Unsound => f.write_str("the blueprint does not hold together"),
        }
    }
}

impl std::error::Error for BlueprintFileError {}

/// Whether text can be the name or a tag of a blueprint.
fn fits(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= MAX_NAME_CHARS
        && !text.chars().any(char::is_control)
}

impl BlueprintFile {
    pub fn new(name: &str, blueprint: Blueprint) -> Self {
        // One of racks alone is written so that older versions read it too.
        let format = if blueprint.is_area() {
            BLUEPRINT_FORMAT
        } else {
            1
        };
        Self {
            format,
            name: name.to_owned(),
            tags: Vec::new(),
            blueprint,
        }
    }

    /// Reads a file, which may come from anyone.
    pub fn parse(text: &str) -> Result<Self, BlueprintFileError> {
        use BlueprintFileError as E;
        if text.len() > MAX_BLUEPRINT_BYTES {
            return Err(E::TooLarge);
        }
        let table: toml::Table =
            toml::from_str(text).map_err(|e| E::Unreadable(e.message().to_owned()))?;
        match table.get("format").and_then(toml::Value::as_integer) {
            Some(n) if n > i64::from(BLUEPRINT_FORMAT) => return Err(E::Newer),
            Some(_) => {}
            None => return Err(E::Unreadable("it has no format number".into())),
        }
        let mut file: Self =
            toml::from_str(text).map_err(|e| E::Unreadable(e.message().to_owned()))?;
        let mut seen = BTreeSet::new();
        file.tags.retain(|t| fits(t) && seen.insert(t.clone()));
        file.tags.truncate(MAX_TAGS);
        if !fits(&file.name) || !file.blueprint.is_sound() {
            return Err(E::Unsound);
        }
        Ok(file)
    }

    pub fn to_text(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }
}
