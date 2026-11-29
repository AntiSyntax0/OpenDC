//! OpenDC's music and sound. The tunes are written here as chords and
//! arrangements, and played by a small synthesizer in the manner of a 16-bit
//! sound chip. The effects are made the 8-bit way. Nothing is recorded.
//! The classical pieces are out-of-copyright works written out note by note
//! (see docs/MUSIC.md).
//!
//! Only [`output`] touches a sound device. Everything else only makes numbers,
//! so it can be tested, and written to files to listen to.

mod ambience;
mod compose;
mod dsp;
mod files;
mod instruments;
mod mixer;
mod output;
mod pieces;
mod sfx;
mod songs;
mod theory;
pub mod wav;

pub use ambience::Ambient;
pub use compose::{Note, Score, compose};
pub use mixer::{Mixer, Now, Source, Track};
pub use output::Output;
pub use sfx::{Category, Sfx, render as render_effect};
pub use songs::{SONGS, Song};

/// The kind of music a track is. The player picks which kinds are heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mood {
    Jazz,
    Ambient,
    Funk,
    Celtic,
    Classical,
    Reggae,
    Pop,
    Rock,
    Techno,
    Synthwave,
    /// Tracks of the player's own, or of mods, that say nothing else.
    Added,
}

impl Mood {
    pub const ALL: [Self; 11] = [
        Self::Jazz,
        Self::Ambient,
        Self::Funk,
        Self::Celtic,
        Self::Classical,
        Self::Reggae,
        Self::Pop,
        Self::Rock,
        Self::Techno,
        Self::Synthwave,
        Self::Added,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Jazz => "jazz",
            Self::Ambient => "ambient",
            Self::Funk => "funk",
            Self::Celtic => "celtic",
            Self::Classical => "classical",
            Self::Reggae => "reggae",
            Self::Pop => "pop",
            Self::Rock => "rock",
            Self::Techno => "techno",
            Self::Synthwave => "synthwave",
            Self::Added => "added",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}
