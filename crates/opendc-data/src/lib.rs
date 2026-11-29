//! OpenDC content: definitions, mod discovery and the loader that merges mods
//! into a [`Registry`]. The base game goes through the same path as any mod.

mod date;
pub mod defs;
pub mod geom;
mod hash;
mod id;
mod loader;
mod manifest;
mod picture;
mod registry;
mod source;
mod validate;

pub use date::Date;
pub use hash::fnv1a64;
pub use id::{Id, collect_ids};
pub use loader::{Conflict, DisabledMod, LoadError, LoadOutcome, ModScripts, Report, load};
pub use manifest::{API_VERSION, BASE_MOD, Manifest};
pub use picture::Picture;
pub use registry::{BlueprintText, Entry, Listing, Part, PartInfo, Registry};
pub use source::{Limits, ModSource, SourceError, discover};
pub use validate::{RACK_SPRITES, SHELF_SPRITES, TRAY_SPRITES, WALL_SPRITES};
