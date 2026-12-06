//! A game written out as bytes, and read back. Files are the game's business.
//!
//! A save is a mark that says what it is, the version of the layout, a header
//! that can be read on its own for a list of saves, the whole state, and a
//! check that the state arrived undamaged.
//!
//! The header and the state are MessagePack with every field named, so that a
//! later version can still read them. When changing anything that is saved:
//!
//! - raise [`SAVE_VERSION`], so that older builds refuse the save rather than
//!   lose what they do not know about;
//! - give a new field `#[serde(default)]`, and if its usual value is not the
//!   right one for an old save, set it right in `bring_up_to_date`;
//! - do not rename or remove a field or a variant, or change what it holds,
//!   without code that converts old saves;
//! - add a save made by the new version to `tests/saves`. The tests load every
//!   one of them.

mod legacy;

use std::fmt;

use opendc_data::{Date, Id, Registry, collect_ids, fnv1a64};
use serde::{Deserialize, Serialize};

use crate::{GameState, Money};

const MARK: &[u8; 8] = b"OPENDCSV";
/// Raised whenever the layout of a save changes.
pub const SAVE_VERSION: u16 = 39;
/// The oldest layout that can still be read: that of OpenDC 0.1.
pub const OLDEST_SAVE_VERSION: u16 = 2;
/// The first layout that names its fields.
const FIRST_NAMED: u16 = 4;

/// A mod that a game was played with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedMod {
    pub id: String,
    pub version: String,
}

/// What a list of saves shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveHeader {
    /// What the player called it.
    pub name: String,
    pub company: String,
    pub date: Date,
    pub cash: Money,
    /// Of the mods and data the game was played with.
    pub content: u64,
    /// When it was written, in seconds since 1970.
    pub written: u64,
    /// The mods that were on, in load order. Old saves do not say.
    #[serde(default)]
    pub mods: Vec<SavedMod>,
}

/// The header as versions 2 and 3 wrote it.
#[derive(Deserialize)]
struct OldHeader {
    name: String,
    company: String,
    date: Date,
    cash: Money,
    content: u64,
    written: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// Not a save of this game.
    NotASave,
    /// Written by a newer version, or one too old to read.
    OtherVersion,
    /// The game uses things that the mods and data now in play do not have.
    MissingContent(Vec<Id>),
    Damaged,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASave => f.write_str("this is not an OpenDC save"),
            Self::OtherVersion => f.write_str("the save is from a version this one cannot read"),
            Self::MissingContent(ids) => {
                f.write_str("the save uses things that are missing:")?;
                ids.iter().try_for_each(|id| write!(f, " {id}"))
            }
            Self::Damaged => f.write_str("the save is damaged"),
        }
    }
}

impl std::error::Error for SaveError {}

impl SaveHeader {
    /// The header for saving a game now.
    pub fn of(
        registry: &Registry,
        mods: Vec<SavedMod>,
        game: &GameState,
        name: &str,
        written: u64,
    ) -> Self {
        Self {
            name: name.to_owned(),
            company: game.company().name.clone(),
            date: game.date(),
            cash: game.company().cash,
            content: registry.fingerprint(),
            written,
            mods,
        }
    }
}

/// A game read back from a save.
#[derive(Debug)]
pub struct Loaded {
    pub header: SaveHeader,
    pub game: GameState,
    /// The layout the save was written in.
    pub version: u16,
    /// Whether the mods or data differ from those it was saved with.
    pub other_content: bool,
}

pub fn encode(header: &SaveHeader, game: &GameState) -> Vec<u8> {
    let head = rmp_serde::to_vec_named(header).expect("a header is always serializable");
    let state = rmp_serde::to_vec_named(game).expect("game state is always serializable");
    let mut bytes = MARK.to_vec();
    bytes.extend(SAVE_VERSION.to_le_bytes());
    let length = u32::try_from(head.len()).expect("a header is small");
    bytes.extend(length.to_le_bytes());
    bytes.extend(head);
    bytes.extend(fnv1a64(&state).to_le_bytes());
    bytes.extend(state);
    bytes
}

/// The version, the header, and what follows it.
fn open(bytes: &[u8]) -> Result<(u16, SaveHeader, &[u8]), SaveError> {
    let rest = bytes.strip_prefix(MARK).ok_or(SaveError::NotASave)?;
    let (version, rest) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
    let version = u16::from_le_bytes(*version);
    if !(OLDEST_SAVE_VERSION..=SAVE_VERSION).contains(&version) {
        return Err(SaveError::OtherVersion);
    }
    let (length, rest) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
    let length = u32::from_le_bytes(*length) as usize;
    let (head, rest) = rest.split_at_checked(length).ok_or(SaveError::Damaged)?;
    let header = if version < FIRST_NAMED {
        let old: OldHeader = postcard::from_bytes(head).map_err(|_| SaveError::Damaged)?;
        SaveHeader {
            name: old.name,
            company: old.company,
            date: old.date,
            cash: old.cash,
            content: old.content,
            written: old.written,
            mods: Vec::new(),
        }
    } else {
        rmp_serde::from_slice(head).map_err(|_| SaveError::Damaged)?
    };
    Ok((version, header, rest))
}

pub fn read_header(bytes: &[u8]) -> Result<SaveHeader, SaveError> {
    open(bytes).map(|(_, header, _)| header)
}

/// Reads a game back. The mods and data may have changed since it was saved, so
/// long as everything the game uses is still there.
pub fn decode(registry: &Registry, bytes: &[u8]) -> Result<Loaded, SaveError> {
    let (version, header, rest) = open(bytes)?;
    let (check, state) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
    if u64::from_le_bytes(*check) != fnv1a64(state) {
        return Err(SaveError::Damaged);
    }
    let upgraded;
    let state = if version < FIRST_NAMED {
        upgraded = legacy::upgrade(version, state).ok_or(SaveError::Damaged)?;
        &upgraded
    } else {
        state
    };
    let (game, used) = collect_ids(|| rmp_serde::from_slice::<GameState>(state));
    let mut game = game.map_err(|_| SaveError::Damaged)?;
    let missing: Vec<Id> = used.into_iter().filter(|id| !registry.has(id)).collect();
    if !missing.is_empty() {
        return Err(SaveError::MissingContent(missing));
    }
    bring_up_to_date(registry, version, &mut game);
    Ok(Loaded {
        other_content: header.content != registry.fingerprint(),
        header,
        game,
        version,
    })
}

/// Sets right what an old save could not know.
fn bring_up_to_date(registry: &Registry, version: u16, game: &mut GameState) {
    // Version 3 began to keep count of the client names given out.
    if version < 3 {
        game.business.count_names_in_use(registry);
    }
    // Version 7 began to count NVMe space apart from other solid state space.
    if version < 7 {
        game.business.count_nvme(registry, &game.plant);
    }
    // Version 10 brought outages. An older company gets time to make ready.
    if version < 10 {
        game.prepare_for_outages();
    }
    // Version 12 split reputation into levels.
    if version < 12 {
        game.business.count_levels();
    }
    // Version 13 began to keep the wear of each drive.
    if version < 13 {
        game.guess_drive_wear(registry);
    }
    // Version 18 gave each part of the game a level of its own.
    if version < 18 {
        game.business.spread_complexity();
        // And began to warm the air: see `give_old_save_cooling`.
        game.give_old_save_cooling(registry);
    }
    // Version 19 brought management controllers, and servers that hang or
    // lose a part.
    if version < 19 {
        game.give_old_save_hardware(registry);
    }
    // Version 20 brought heat waves.
    if version < 20 {
        game.prepare_weather();
    }
    // Version 22 had cooling equipment wear, and tanks want checks.
    if version < 22 {
        game.give_old_save_upkeep();
    }
    // Version 23 changed how air gets about, and brought ducts.
    if version < 23 {
        game.give_old_save_airflow();
    }
    // Version 26 brought routers, and a level for the network.
    if version < 26 {
        game.give_old_save_network();
    }
    // Version 28 brought spanning tree and link aggregation.
    if version < 28 {
        game.give_old_save_trees();
    }
    // Version 29 brought VLANs, which keep clients apart above the technician
    // level of the network.
    if version < 29 {
        game.give_old_save_vlans(registry);
    }
    // Version 36 brought several sites. An older game has the one.
    if version < 36 {
        game.give_old_save_sites();
    }
    // Version 37 began to keep which way shelving and furniture runs.
    if version < 37 {
        game.orient_old_shelving();
    }
}
