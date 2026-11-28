//! A game written out as bytes, and read back. Files are the game's business.
//!
//! A save is a mark that says what it is, the version of the layout, a header
//! that can be read on its own for a list of saves, the whole state, and a
//! check that the state arrived undamaged.

use std::fmt;

use opendc_data::{Date, Registry, fnv1a64};
use serde::{Deserialize, Serialize};

use crate::{GameState, Money};

const MARK: &[u8; 8] = b"OPENDCSV";
/// Raised whenever the layout of a save changes.
pub const SAVE_VERSION: u16 = 3;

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// Not a save of this game.
    NotASave,
    /// Written by a version with another layout.
    OtherVersion,
    /// Made with other mods or data.
    OtherContent,
    Damaged,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotASave => "this is not an OpenDC save",
            Self::OtherVersion => "the save is from another version of the game",
            Self::OtherContent => "the save was made with different mods or data",
            Self::Damaged => "the save is damaged",
        })
    }
}

impl std::error::Error for SaveError {}

impl SaveHeader {
    /// The header for saving a game now.
    pub fn of(registry: &Registry, game: &GameState, name: &str, written: u64) -> Self {
        Self {
            name: name.to_owned(),
            company: game.company().name.clone(),
            date: game.date(),
            cash: game.company().cash,
            content: registry.fingerprint(),
            written,
        }
    }
}

pub fn encode(header: &SaveHeader, game: &GameState) -> Vec<u8> {
    let head = postcard::to_stdvec(header).expect("a header is always serializable");
    let state = postcard::to_stdvec(game).expect("game state is always serializable");
    let mut bytes = MARK.to_vec();
    bytes.extend(SAVE_VERSION.to_le_bytes());
    let length = u32::try_from(head.len()).expect("a header is small");
    bytes.extend(length.to_le_bytes());
    bytes.extend(head);
    bytes.extend(fnv1a64(&state).to_le_bytes());
    bytes.extend(state);
    bytes
}

/// The header, and what follows it.
fn open(bytes: &[u8]) -> Result<(SaveHeader, &[u8]), SaveError> {
    let rest = bytes.strip_prefix(MARK).ok_or(SaveError::NotASave)?;
    let (version, rest) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
    if u16::from_le_bytes(*version) != SAVE_VERSION {
        return Err(SaveError::OtherVersion);
    }
    let (length, rest) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
    let length = u32::from_le_bytes(*length) as usize;
    let (head, rest) = rest.split_at_checked(length).ok_or(SaveError::Damaged)?;
    let header = postcard::from_bytes(head).map_err(|_| SaveError::Damaged)?;
    Ok((header, rest))
}

pub fn read_header(bytes: &[u8]) -> Result<SaveHeader, SaveError> {
    open(bytes).map(|(header, _)| header)
}

/// Reads a game back. It must be played with the content it was saved with.
pub fn decode(registry: &Registry, bytes: &[u8]) -> Result<(SaveHeader, GameState), SaveError> {
    let (header, rest) = open(bytes)?;
    if header.content != registry.fingerprint() {
        return Err(SaveError::OtherContent);
    }
    let (check, state) = rest.split_first_chunk().ok_or(SaveError::Damaged)?;
    if u64::from_le_bytes(*check) != fnv1a64(state) {
        return Err(SaveError::Damaged);
    }
    let game = postcard::from_bytes(state).map_err(|_| SaveError::Damaged)?;
    Ok((header, game))
}
