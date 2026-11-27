//! `mod.toml`.

use std::collections::BTreeMap;

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::id::is_name;

/// Version of the data format that this build understands.
pub const API_VERSION: u32 = 1;
/// The mod that contains the base game.
pub const BASE_MOD: &str = "base";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub api: u32,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    /// Required mods and the versions that are acceptable.
    #[serde(default)]
    pub dependencies: BTreeMap<String, VersionReq>,
    /// Mods to load first when they are present.
    #[serde(default)]
    pub load_after: Vec<String>,
}

impl Manifest {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let manifest: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        if !is_name(&manifest.id) {
            return Err(format!(
                "mod id '{}' may only use lowercase letters, digits, _ and -",
                manifest.id
            ));
        }
        if manifest.api != API_VERSION {
            return Err(format!(
                "needs mod API {}, but this game provides API {API_VERSION}",
                manifest.api
            ));
        }
        if manifest.dependencies.contains_key(&manifest.id) {
            return Err("a mod cannot depend on itself".into());
        }
        Ok(manifest)
    }
}
