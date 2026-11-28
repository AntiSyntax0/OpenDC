//! The base game, built into the program for the browser demo. `build.rs` lists
//! its files.

use opendc_data::ModSource;

include!(concat!(env!("OUT_DIR"), "/base_mod.rs"));

pub fn base() -> ModSource {
    IMAGES.iter().fold(
        ModSource::from_files("base", FILES.iter().copied()),
        |source, (path, bytes)| source.with_image(*path, bytes.to_vec()),
    )
}
