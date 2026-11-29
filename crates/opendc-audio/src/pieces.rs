//! The classical pieces: well-known works that are long out of copyright, set
//! down here note by note for OpenDC from their themes, with arrangements of
//! its own. `docs/MUSIC.md` names each work and who wrote it. The notation is
//! described at `compose::classical::read`.

use crate::instruments::Instrument as I;
use Backing as B;

/// A way of filling in under the melody, from a pass's chords.
#[derive(Clone, Copy, Debug)]
pub enum Backing {
    Pads,
    Bass,
    Pizzicato,
    Waltz,
    Sway,
    Beats,
    Rolling,
    Drum,
}

/// One time through a part of a piece.
pub struct Pass {
    /// A chord or more a bar, a bar between each `|`.
    pub(crate) chords: &'static str,
    /// Quarter notes a minute.
    pub(crate) bpm: u16,
    /// Each line: its notes, who plays it, semitones to move it, how loud.
    pub(crate) lines: &'static [(&'static str, I, i32, f32)],
    pub(crate) backing: &'static [(Backing, I, f32)],
}

pub struct Piece {
    pub(crate) title: &'static str,
    /// Sixteenths to a bar.
    pub(crate) bar: u32,
    pub(crate) passes: &'static [Pass],
    /// Makes up for how softly its few players play.
    pub(crate) loud: f32,
    /// The last chord, who holds it and who tops it.
    pub(crate) ending: (&'static str, I, I),
}

const ODE: &str = "E4:4 E4:4 F4:4 G4:4 | G4:4 F4:4 E4:4 D4:4 | C4:4 C4:4 D4:4 E4:4 | E4:6 D4:2 D4:8 | E4:4 E4:4 F4:4 G4:4 | G4:4 F4:4 E4:4 D4:4 | C4:4 C4:4 D4:4 E4:4 | D4:6 C4:2 C4:8 | D4:4 D4:4 E4:4 C4:4 | D4:4 E4:2 F4:2 E4:4 C4:4 | D4:4 E4:2 F4:2 E4:4 D4:4 | C4:4 D4:4 G3:8 | E4:4 E4:4 F4:4 G4:4 | G4:4 F4:4 E4:4 D4:4 | C4:4 C4:4 D4:4 E4:4 | D4:6 C4:2 C4:8";
const ODE_CHORDS: &str = "C|G|C|C G|C|G|C|G C|G C|G C|G C|D7 G|C|G|C|G C";
const MINUET_A: &str = "D5:4 G4:2 A4:2 B4:2 C5:2 | D5:4 G4:4 G4:4 | E5:4 C5:2 D5:2 E5:2 F#5:2 | G5:4 G4:4 G4:4 | C5:4 D5:2 C5:2 B4:2 A4:2 | B4:4 C5:2 B4:2 A4:2 G4:2 | F#4:4 G4:2 A4:2 B4:2 G4:2 | A4:12 | D5:4 G4:2 A4:2 B4:2 C5:2 | D5:4 G4:4 G4:4 | E5:4 C5:2 D5:2 E5:2 F#5:2 | G5:4 G4:4 G4:4 | C5:4 D5:2 C5:2 B4:2 A4:2 | B4:4 C5:2 B4:2 A4:2 G4:2 | A4:4 B4:2 A4:2 G4:2 F#4:2 | G4:12";
const MINUET_B: &str = "B5:4 G5:2 A5:2 B5:2 G5:2 | A5:4 D5:2 E5:2 F#5:2 D5:2 | G5:4 E5:2 F#5:2 G5:2 D5:2 | C#5:4 B4:2 C#5:2 A4:4 | A4:2 B4:2 C#5:2 D5:2 E5:2 F#5:2 | G5:4 F#5:4 E5:4 | F#5:4 A4:4 C#5:4 | D5:12 | D5:4 G4:2 F#4:2 G4:4 | E5:4 G4:2 F#4:2 G4:4 | D5:4 C5:4 B4:4 | A4:2 G4:2 F#4:2 G4:2 A4:4 | D4:2 E4:2 F#4:2 G4:2 A4:2 B4:2 | C5:4 B4:4 A4:4 | B4:2 D5:2 G4:4 F#4:4 | G4:12";
const MINUET_A_CHORDS: &str = "G|G|C|G|Am|G|D|D7|G|G|C|G|Am|G|D7|G";
const MINUET_B_CHORDS: &str = "G|D|Em|A7|D|Em|D A7|D|G|C|G|D|D7|Am|G D|G";
const PRELUDE_LOW: &str = "C4:8 C4:8 | C4:8 C4:8 | B3:8 B3:8 | C4:8 C4:8 | C4:8 C4:8 | C4:8 C4:8 | B3:8 B3:8 | B3:8 B3:8 | A3:8 A3:8 | D3:8 D3:8 | G3:8 G3:8 | G3:8 G3:8 | F3:8 F3:8 | F3:8 F3:8 | E3:8 E3:8 | E3:8 E3:8 | D3:8 D3:8 | G2:8 G2:8 | C3:8 C3:8 | C3:8 C3:8 | F2:8 F2:8 | F#2:8 F#2:8 | Ab2:8 Ab2:8 | G2:8 G2:8 | G2:8 G2:8 | G2:8 G2:8 | G2:8 G2:8 | G2:8 G2:8 | G2:8 G2:8 | G2:8 G2:8 | G2:8 G2:8 | C2:8 C2:8";
const PRELUDE_MIDDLE: &str = "r:1 E4:7 r:1 E4:7 | r:1 D4:7 r:1 D4:7 | r:1 D4:7 r:1 D4:7 | r:1 E4:7 r:1 E4:7 | r:1 E4:7 r:1 E4:7 | r:1 D4:7 r:1 D4:7 | r:1 D4:7 r:1 D4:7 | r:1 C4:7 r:1 C4:7 | r:1 C4:7 r:1 C4:7 | r:1 A3:7 r:1 A3:7 | r:1 B3:7 r:1 B3:7 | r:1 Bb3:7 r:1 Bb3:7 | r:1 A3:7 r:1 A3:7 | r:1 Ab3:7 r:1 Ab3:7 | r:1 G3:7 r:1 G3:7 | r:1 F3:7 r:1 F3:7 | r:1 F3:7 r:1 F3:7 | r:1 D3:7 r:1 D3:7 | r:1 E3:7 r:1 E3:7 | r:1 G3:7 r:1 G3:7 | r:1 F3:7 r:1 F3:7 | r:1 C3:7 r:1 C3:7 | r:1 F3:7 r:1 F3:7 | r:1 F3:7 r:1 F3:7 | r:1 E3:7 r:1 E3:7 | r:1 D3:7 r:1 D3:7 | r:1 D3:7 r:1 D3:7 | r:1 Eb3:7 r:1 Eb3:7 | r:1 E3:7 r:1 E3:7 | r:1 D3:7 r:1 D3:7 | r:1 D3:7 r:1 D3:7 | r:1 C3:7 r:1 C3:7";
const PRELUDE_TOP: &str = "r:2 G4:1 C5:1 E5:1 G4:1 C5:1 E5:1 r:2 G4:1 C5:1 E5:1 G4:1 C5:1 E5:1 | r:2 A4:1 D5:1 F5:1 A4:1 D5:1 F5:1 r:2 A4:1 D5:1 F5:1 A4:1 D5:1 F5:1 | r:2 G4:1 D5:1 F5:1 G4:1 D5:1 F5:1 r:2 G4:1 D5:1 F5:1 G4:1 D5:1 F5:1 | r:2 G4:1 C5:1 E5:1 G4:1 C5:1 E5:1 r:2 G4:1 C5:1 E5:1 G4:1 C5:1 E5:1 | r:2 A4:1 E5:1 A5:1 A4:1 E5:1 A5:1 r:2 A4:1 E5:1 A5:1 A4:1 E5:1 A5:1 | r:2 F#4:1 A4:1 D5:1 F#4:1 A4:1 D5:1 r:2 F#4:1 A4:1 D5:1 F#4:1 A4:1 D5:1 | r:2 G4:1 D5:1 G5:1 G4:1 D5:1 G5:1 r:2 G4:1 D5:1 G5:1 G4:1 D5:1 G5:1 | r:2 E4:1 G4:1 C5:1 E4:1 G4:1 C5:1 r:2 E4:1 G4:1 C5:1 E4:1 G4:1 C5:1 | r:2 E4:1 G4:1 C5:1 E4:1 G4:1 C5:1 r:2 E4:1 G4:1 C5:1 E4:1 G4:1 C5:1 | r:2 D4:1 F#4:1 C5:1 D4:1 F#4:1 C5:1 r:2 D4:1 F#4:1 C5:1 D4:1 F#4:1 C5:1 | r:2 D4:1 G4:1 B4:1 D4:1 G4:1 B4:1 r:2 D4:1 G4:1 B4:1 D4:1 G4:1 B4:1 | r:2 E4:1 G4:1 C#5:1 E4:1 G4:1 C#5:1 r:2 E4:1 G4:1 C#5:1 E4:1 G4:1 C#5:1 | r:2 D4:1 A4:1 D5:1 D4:1 A4:1 D5:1 r:2 D4:1 A4:1 D5:1 D4:1 A4:1 D5:1 | r:2 D4:1 F4:1 B4:1 D4:1 F4:1 B4:1 r:2 D4:1 F4:1 B4:1 D4:1 F4:1 B4:1 | r:2 C4:1 G4:1 C5:1 C4:1 G4:1 C5:1 r:2 C4:1 G4:1 C5:1 C4:1 G4:1 C5:1 | r:2 A3:1 C4:1 F4:1 A3:1 C4:1 F4:1 r:2 A3:1 C4:1 F4:1 A3:1 C4:1 F4:1 | r:2 A3:1 C4:1 F4:1 A3:1 C4:1 F4:1 r:2 A3:1 C4:1 F4:1 A3:1 C4:1 F4:1 | r:2 G3:1 B3:1 F4:1 G3:1 B3:1 F4:1 r:2 G3:1 B3:1 F4:1 G3:1 B3:1 F4:1 | r:2 G3:1 C4:1 E4:1 G3:1 C4:1 E4:1 r:2 G3:1 C4:1 E4:1 G3:1 C4:1 E4:1 | r:2 Bb3:1 C4:1 E4:1 Bb3:1 C4:1 E4:1 r:2 Bb3:1 C4:1 E4:1 Bb3:1 C4:1 E4:1 | r:2 A3:1 C4:1 E4:1 A3:1 C4:1 E4:1 r:2 A3:1 C4:1 E4:1 A3:1 C4:1 E4:1 | r:2 A3:1 C4:1 Eb4:1 A3:1 C4:1 Eb4:1 r:2 A3:1 C4:1 Eb4:1 A3:1 C4:1 Eb4:1 | r:2 B3:1 C4:1 D4:1 B3:1 C4:1 D4:1 r:2 B3:1 C4:1 D4:1 B3:1 C4:1 D4:1 | r:2 G3:1 B3:1 D4:1 G3:1 B3:1 D4:1 r:2 G3:1 B3:1 D4:1 G3:1 B3:1 D4:1 | r:2 G3:1 C4:1 E4:1 G3:1 C4:1 E4:1 r:2 G3:1 C4:1 E4:1 G3:1 C4:1 E4:1 | r:2 G3:1 C4:1 F4:1 G3:1 C4:1 F4:1 r:2 G3:1 C4:1 F4:1 G3:1 C4:1 F4:1 | r:2 G3:1 B3:1 F4:1 G3:1 B3:1 F4:1 r:2 G3:1 B3:1 F4:1 G3:1 B3:1 F4:1 | r:2 A3:1 C4:1 F#4:1 A3:1 C4:1 F#4:1 r:2 A3:1 C4:1 F#4:1 A3:1 C4:1 F#4:1 | r:2 G3:1 C4:1 G4:1 G3:1 C4:1 G4:1 r:2 G3:1 C4:1 G4:1 G3:1 C4:1 G4:1 | r:2 G3:1 C4:1 F4:1 G3:1 C4:1 F4:1 r:2 G3:1 C4:1 F4:1 G3:1 C4:1 F4:1 | r:2 G3:1 B3:1 F4:1 G3:1 B3:1 F4:1 r:2 G3:1 B3:1 F4:1 G3:1 B3:1 F4:1 | r:2 G3:1 Bb3:1 E4:1 G3:1 Bb3:1 E4:1 r:2 G3:1 Bb3:1 E4:1 G3:1 Bb3:1 E4:1";
const PRELUDE_CHORDS: &str = "C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C|C";
const CANON_CHORDS: &str = "D A|Bm F#m|G D|G A";
const CANON_BASS: &str = "D3:8 A2:8 | B2:8 F#2:8 | G2:8 D2:8 | G2:8 A2:8";
const CANON_1: &str = "F#5:8 E5:8 | D5:8 C#5:8 | B4:8 A4:8 | B4:8 C#5:8";
const CANON_2: &str = "D5:8 C#5:8 | B4:8 A4:8 | G4:8 F#4:8 | G4:8 E4:8";
const CANON_3: &str =
    "D4:4 F#4:4 A4:4 G4:4 | F#4:4 D4:4 F#4:4 E4:4 | D4:4 B3:4 D4:4 A4:4 | G4:4 B4:4 A4:4 G4:4";
const CANON_4: &str =
    "F#4:4 D4:4 E4:4 C#5:4 | D5:4 F#5:4 A5:4 A4:4 | B4:4 G4:4 A4:4 F#4:4 | D4:4 D5:4 D5:6 C#5:2";
const CANON_5: &str = "D5:2 C#5:2 D5:2 D4:2 C#4:2 A4:2 E4:2 F#4:2 | D4:2 D5:2 C#5:2 B4:2 C#5:2 F#5:2 A5:2 B5:2 | G5:2 F#5:2 E5:2 G5:2 F#5:2 E5:2 D5:2 C#5:2 | B4:2 A4:2 G4:2 F#4:2 E4:2 G4:2 F#4:2 E4:2";
const ELISE_LEAD_IN: &str = "r:4 E5:1 D#5:1";
const ELISE_A: &str = "E5:1 D#5:1 E5:1 B4:1 D5:1 C5:1 | A4:2 r:1 C4:1 E4:1 A4:1 | B4:2 r:1 E4:1 G#4:1 B4:1 | C5:2 r:1 E4:1 E5:1 D#5:1 | E5:1 D#5:1 E5:1 B4:1 D5:1 C5:1 | A4:2 r:1 C4:1 E4:1 A4:1 | B4:2 r:1 E4:1 C5:1 B4:1 | A4:2 r:2 E5:1 D#5:1";
const ELISE_A_LOW: &str = "r:6 | A2:1 E3:1 A3:1 r:3 | E2:1 E3:1 G#3:1 r:3 | A2:1 E3:1 A3:1 r:3 | r:6 | A2:1 E3:1 A3:1 r:3 | E2:1 E3:1 G#3:1 r:3 | A2:1 E3:1 A3:1 r:3";
const ELISE_A_SHORT: &str = "E5:1 D#5:1 E5:1 B4:1 D5:1 C5:1 | A4:2 r:1 C4:1 E4:1 A4:1 | B4:2 r:1 E4:1 G#4:1 B4:1 | C5:2 r:1 E4:1 E5:1 D#5:1 | E5:1 D#5:1 E5:1 B4:1 D5:1 C5:1 | A4:2 r:1 C4:1 E4:1 A4:1 | B4:2 r:1 E4:1 C5:1 B4:1";
const ELISE_A_SHORT_LOW: &str = "r:6 | A2:1 E3:1 A3:1 r:3 | E2:1 E3:1 G#3:1 r:3 | A2:1 E3:1 A3:1 r:3 | r:6 | A2:1 E3:1 A3:1 r:3 | E2:1 E3:1 G#3:1 r:3";
const ELISE_B: &str = "A4:2 r:1 B4:1 C5:1 D5:1 | E5:3 G4:1 F5:1 E5:1 | D5:3 F4:1 E5:1 D5:1 | C5:3 E4:1 D5:1 C5:1 | B4:2 r:1 E4:1 E5:1 r:1 | r:1 E5:1 E6:1 r:2 D#5:1 | E5:1 r:2 D#5:1 E5:1 D#5:1";
const ELISE_B_LOW: &str = "A2:1 E3:1 A3:1 r:3 | C3:1 G3:1 C4:1 r:3 | G2:1 G3:1 B3:1 r:3 | A2:1 E3:1 A3:1 r:3 | E2:1 E3:1 E4:1 r:3 | r:6 | r:6";
const ELISE_A_CHORDS: &str = "Am|Am|E7|Am|Am|Am|E7|Am";
const ELISE_A_SHORT_CHORDS: &str = "Am|Am|E7|Am|Am|Am|E7";
const ELISE_B_CHORDS: &str = "Am|C|G|Am|E7|E7|E7";
const GYM_REST: &str = "r:12 | r:12 | r:12 | r:12";
const GYM_1: &str =
    "r:4 F#5:4 A5:4 | G5:4 F#5:4 C#5:4 | B4:4 C#5:4 D5:4 | A4:12 | F#4:12 | -:12 | -:12 | -:12";
const GYM_2: &str =
    "r:4 F#5:4 A5:4 | G5:4 F#5:4 C#5:4 | B4:4 C#5:4 D5:4 | A4:12 | C#5:12 | F#5:12 | E4:12 | -:12";
const GYM_4_CHORDS: &str = "Gmaj7|Dmaj7|Gmaj7|Dmaj7";
const GYM_8_CHORDS: &str = "Gmaj7|Dmaj7|Gmaj7|Dmaj7|Gmaj7|Dmaj7|Gmaj7|Dmaj7";
const LULLABY: &str = "E4:2 E4:2 / G4:6 E4:2 E4:4 | G4:8 E4:2 G4:2 | C5:4 B4:6 A4:2 | A4:4 G4:4 D4:2 E4:2 | F4:4 D4:4 D4:2 E4:2 | F4:8 D4:2 F4:2 | B4:2 A4:2 G4:4 B4:4 | C5:8 C4:2 C4:2 | C5:8 A4:2 F4:2 | G4:8 E4:2 C4:2 | F4:4 G4:4 A4:4 | G4:8 C4:2 C4:2 | C5:8 A4:2 F4:2 | G4:8 E4:2 C4:2 | F4:4 E4:4 D4:4 | C4:12";
const LULLABY_CHORDS: &str = "C|C|C|G7|G7|G7|G7|C|F|C|F G7|C|F|C|G7|C";
const KING: &str = "B2:2 C#3:2 D3:2 E3:2 F#3:2 D3:2 F#3:4 | F3:2 C#3:2 F3:4 E3:2 C3:2 E3:4 | B2:2 C#3:2 D3:2 E3:2 F#3:2 D3:2 F#3:2 B3:2 | A3:2 F#3:2 D3:2 F#3:2 A3:8 | B2:2 C#3:2 D3:2 E3:2 F#3:2 D3:2 F#3:4 | F3:2 C#3:2 F3:4 E3:2 C3:2 E3:4 | B2:2 C#3:2 D3:2 E3:2 F#3:2 D3:2 F#3:2 B3:2 | A3:2 F#3:2 D3:2 F#3:2 A3:8 | F#3:2 G#3:2 A#3:2 B3:2 C#4:2 A#3:2 C#4:4 | D4:2 A#3:2 D4:4 C#4:2 A#3:2 C#4:4 | F#3:2 G#3:2 A#3:2 B3:2 C#4:2 A#3:2 C#4:4 | D4:2 A#3:2 D4:4 C#4:8 | B2:2 C#3:2 D3:2 E3:2 F#3:2 D3:2 F#3:4 | F3:2 C#3:2 F3:4 E3:2 C3:2 E3:4 | B2:2 C#3:2 D3:2 E3:2 F#3:2 D3:2 F#3:2 B3:2 | A3:2 F#3:2 D3:2 F#3:2 A3:8";
const KING_CHORDS: &str = "Bm|Bm|Bm|D|Bm|Bm|Bm|D|F#|F#|F#|F#|Bm|Bm|Bm|D";
const LARGO: &str = "E4:6 G4:2 G4:8 | E4:6 D4:2 C4:8 | D4:6 E4:2 G4:6 E4:2 | D4:16 | E4:6 G4:2 G4:8 | E4:6 D4:2 C4:8 | D4:4 E4:4 D4:6 C4:2 | C4:16";
const LARGO_MIDDLE: &str = "A4:6 C5:2 C5:8 | B4:4 G4:4 A4:8 | A4:4 C5:4 B4:4 G4:4 | A4:16 | A4:6 C5:2 C5:8 | B4:4 G4:4 A4:8 | A4:4 C5:4 B4:4 G4:4 | A4:16";
const LARGO_CHORDS: &str = "C|C|C|G|C|C|G7|C";
const LARGO_MIDDLE_CHORDS: &str = "Am|Em|F G|Am|Am|Em|F G|Am";
const SPRING_LEAD_IN: &str = "r:14 E5:2";
const SPRING_A: &str = "G#5:2 G#5:2 G#5:2 F#5:1 E5:1 B5:6 B5:1 A5:1 | G#5:2 G#5:2 G#5:2 F#5:1 E5:1 B5:6 B5:1 A5:1 | G#5:2 A5:1 B5:1 A5:2 G#5:2 F#5:4 D#5:1 B4:1 E5:2";
const SPRING_B: &str = "B5:4 A5:1 G#5:1 A5:2 B5:2 C#6:2 B5:4 | B5:4 A5:1 G#5:1 A5:2 B5:2 C#6:2 B5:4 | C#6:2 B5:2 A5:2 G#5:2 F#5:1 E5:1 F#5:2 E5:4";
const SPRING_A_CHORDS: &str = "E|E|E B7";
const SPRING_B_CHORDS: &str = "E|E|A B7";
pub const ODE_TO_JOY: Piece = Piece {
    title: "Ode to Joy",
    bar: 16,
    loud: 1.35,
    passes: &[
        Pass {
            chords: ODE_CHORDS,
            bpm: 112,
            lines: &[(ODE, I::Cello, -12, 1.0)],
            backing: &[],
        },
        Pass {
            chords: ODE_CHORDS,
            bpm: 112,
            lines: &[(ODE, I::Violin, 0, 0.9), (ODE, I::Cello, -12, 0.5)],
            backing: &[(B::Bass, I::Cello, 0.7)],
        },
        Pass {
            chords: ODE_CHORDS,
            bpm: 116,
            lines: &[(ODE, I::Violin, 12, 0.8), (ODE, I::Horn, 0, 0.7)],
            backing: &[(B::Bass, I::Cello, 0.8), (B::Beats, I::Strings, 0.6)],
        },
        Pass {
            chords: ODE_CHORDS,
            bpm: 120,
            lines: &[
                (ODE, I::Brass, 0, 0.85),
                (ODE, I::Violin, 12, 0.85),
                (ODE, I::Flute, 12, 0.5),
            ],
            backing: &[
                (B::Pizzicato, I::Cello, 0.9),
                (B::Beats, I::Strings, 0.7),
                (B::Drum, I::Timpani, 0.8),
            ],
        },
    ],
    ending: ("C", I::Strings, I::Brass),
};
pub const MINUET_IN_G: Piece = Piece {
    title: "Minuet in G",
    bar: 12,
    loud: 1.15,
    passes: &[
        Pass {
            chords: MINUET_A_CHORDS,
            bpm: 112,
            lines: &[(MINUET_A, I::Harpsichord, 0, 0.95)],
            backing: &[(B::Bass, I::Cello, 0.7)],
        },
        Pass {
            chords: MINUET_A_CHORDS,
            bpm: 112,
            lines: &[(MINUET_A, I::Flute, 0, 0.95)],
            backing: &[(B::Bass, I::Cello, 0.7), (B::Waltz, I::Harpsichord, 0.5)],
        },
        Pass {
            chords: MINUET_B_CHORDS,
            bpm: 112,
            lines: &[(MINUET_B, I::Harpsichord, 0, 0.95)],
            backing: &[(B::Bass, I::Cello, 0.7)],
        },
        Pass {
            chords: MINUET_B_CHORDS,
            bpm: 112,
            lines: &[(MINUET_B, I::Violin, 0, 0.95)],
            backing: &[(B::Bass, I::Cello, 0.7), (B::Waltz, I::Harpsichord, 0.5)],
        },
        Pass {
            chords: MINUET_A_CHORDS,
            bpm: 112,
            lines: &[(MINUET_A, I::Oboe, 0, 0.95), (MINUET_A, I::Violin, 0, 0.5)],
            backing: &[(B::Bass, I::Cello, 0.75), (B::Waltz, I::Harpsichord, 0.55)],
        },
    ],
    ending: ("G", I::Harpsichord, I::Flute),
};
pub const PRELUDE_IN_C: Piece = Piece {
    title: "Prelude in C",
    bar: 16,
    loud: 2.0,
    passes: &[Pass {
        chords: PRELUDE_CHORDS,
        bpm: 63,
        lines: &[
            (PRELUDE_LOW, I::Piano, 0, 0.8),
            (PRELUDE_MIDDLE, I::Piano, 0, 0.65),
            (PRELUDE_TOP, I::Piano, 0, 0.7),
        ],
        backing: &[],
    }],
    ending: ("C", I::Piano, I::Piano),
};
pub const CANON_IN_D: Piece = Piece {
    title: "Canon in D",
    bar: 16,
    loud: 1.2,
    passes: &[
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[(CANON_BASS, I::Cello, 0, 0.85)],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_1, I::Violin, 0, 0.85),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_2, I::Violin, 0, 0.85),
                (CANON_1, I::Oboe, 0, 0.6),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_3, I::Violin, 0, 0.85),
                (CANON_2, I::Oboe, 0, 0.6),
                (CANON_1, I::Flute, 0, 0.55),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_4, I::Violin, 0, 0.85),
                (CANON_3, I::Oboe, 0, 0.6),
                (CANON_2, I::Flute, 0, 0.55),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_5, I::Violin, 0, 0.85),
                (CANON_4, I::Oboe, 0, 0.6),
                (CANON_3, I::Flute, 0, 0.55),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_1, I::Violin, 0, 0.85),
                (CANON_5, I::Oboe, 0, 0.6),
                (CANON_4, I::Flute, 0, 0.55),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
        Pass {
            chords: CANON_CHORDS,
            bpm: 60,
            lines: &[
                (CANON_BASS, I::Cello, 0, 0.85),
                (CANON_2, I::Violin, 0, 0.85),
                (CANON_1, I::Oboe, 0, 0.6),
                (CANON_5, I::Flute, 0, 0.55),
            ],
            backing: &[(B::Beats, I::Harpsichord, 0.35)],
        },
    ],
    ending: ("D", I::Strings, I::Violin),
};
pub const FUR_ELISE: Piece = Piece {
    title: "Fur Elise",
    bar: 6,
    loud: 1.7,
    passes: &[
        Pass {
            chords: "Am",
            bpm: 58,
            lines: &[(ELISE_LEAD_IN, I::Piano, 0, 0.8)],
            backing: &[],
        },
        Pass {
            chords: ELISE_A_CHORDS,
            bpm: 58,
            lines: &[(ELISE_A, I::Piano, 0, 0.9), (ELISE_A_LOW, I::Piano, 0, 0.7)],
            backing: &[],
        },
        Pass {
            chords: ELISE_A_SHORT_CHORDS,
            bpm: 58,
            lines: &[
                (ELISE_A_SHORT, I::Piano, 0, 0.9),
                (ELISE_A_SHORT_LOW, I::Piano, 0, 0.7),
            ],
            backing: &[],
        },
        Pass {
            chords: ELISE_B_CHORDS,
            bpm: 58,
            lines: &[(ELISE_B, I::Piano, 0, 0.9), (ELISE_B_LOW, I::Piano, 0, 0.7)],
            backing: &[],
        },
        Pass {
            chords: ELISE_A_CHORDS,
            bpm: 58,
            lines: &[(ELISE_A, I::Piano, 0, 0.9), (ELISE_A_LOW, I::Piano, 0, 0.7)],
            backing: &[],
        },
        Pass {
            chords: ELISE_A_SHORT_CHORDS,
            bpm: 58,
            lines: &[
                (ELISE_A_SHORT, I::Piano, 0, 0.9),
                (ELISE_A_SHORT_LOW, I::Piano, 0, 0.7),
            ],
            backing: &[],
        },
        Pass {
            chords: ELISE_B_CHORDS,
            bpm: 58,
            lines: &[(ELISE_B, I::Piano, 0, 0.9), (ELISE_B_LOW, I::Piano, 0, 0.7)],
            backing: &[],
        },
        Pass {
            chords: ELISE_A_CHORDS,
            bpm: 58,
            lines: &[(ELISE_A, I::Piano, 0, 0.9), (ELISE_A_LOW, I::Piano, 0, 0.7)],
            backing: &[],
        },
        Pass {
            chords: ELISE_A_CHORDS,
            bpm: 58,
            lines: &[(ELISE_A, I::Piano, 0, 0.9), (ELISE_A_LOW, I::Piano, 0, 0.7)],
            backing: &[(B::Bass, I::Strings, 0.5)],
        },
        Pass {
            chords: ELISE_A_SHORT_CHORDS,
            bpm: 58,
            lines: &[
                (ELISE_A_SHORT, I::Piano, 0, 0.9),
                (ELISE_A_SHORT_LOW, I::Piano, 0, 0.7),
            ],
            backing: &[(B::Bass, I::Strings, 0.5)],
        },
        Pass {
            chords: ELISE_B_CHORDS,
            bpm: 58,
            lines: &[(ELISE_B, I::Piano, 0, 0.9), (ELISE_B_LOW, I::Piano, 0, 0.7)],
            backing: &[(B::Bass, I::Strings, 0.5)],
        },
        Pass {
            chords: ELISE_A_CHORDS,
            bpm: 58,
            lines: &[(ELISE_A, I::Piano, 0, 0.9), (ELISE_A_LOW, I::Piano, 0, 0.7)],
            backing: &[],
        },
    ],
    ending: ("Am", I::Piano, I::Piano),
};
pub const GYMNOPEDIE: Piece = Piece {
    title: "Gymnopedie No. 1",
    bar: 12,
    loud: 1.5,
    passes: &[
        Pass {
            chords: GYM_4_CHORDS,
            bpm: 66,
            lines: &[(GYM_REST, I::Piano, 0, 0.5)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
        Pass {
            chords: GYM_8_CHORDS,
            bpm: 66,
            lines: &[(GYM_1, I::Piano, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
        Pass {
            chords: GYM_8_CHORDS,
            bpm: 66,
            lines: &[(GYM_2, I::Piano, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
        Pass {
            chords: GYM_4_CHORDS,
            bpm: 66,
            lines: &[(GYM_REST, I::Piano, 0, 0.5)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
        Pass {
            chords: GYM_8_CHORDS,
            bpm: 66,
            lines: &[(GYM_1, I::Oboe, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
        Pass {
            chords: GYM_8_CHORDS,
            bpm: 66,
            lines: &[(GYM_2, I::Flute, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
        Pass {
            chords: GYM_8_CHORDS,
            bpm: 66,
            lines: &[(GYM_1, I::Piano, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Sway, I::Piano, 0.45)],
        },
    ],
    ending: ("Dmaj7", I::Strings, I::Piano),
};
pub const LULLABY_SONG: Piece = Piece {
    title: "Lullaby",
    bar: 12,
    loud: 1.55,
    passes: &[
        Pass {
            chords: LULLABY_CHORDS,
            bpm: 80,
            lines: &[(LULLABY, I::Bell, 12, 0.9)],
            backing: &[(B::Rolling, I::Pluck, 0.4)],
        },
        Pass {
            chords: LULLABY_CHORDS,
            bpm: 80,
            lines: &[(LULLABY, I::Violin, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.55), (B::Waltz, I::Pluck, 0.45)],
        },
        Pass {
            chords: LULLABY_CHORDS,
            bpm: 80,
            lines: &[(LULLABY, I::Flute, 12, 0.9)],
            backing: &[
                (B::Bass, I::Cello, 0.55),
                (B::Waltz, I::Pluck, 0.45),
                (B::Pads, I::Strings, 0.45),
            ],
        },
        Pass {
            chords: LULLABY_CHORDS,
            bpm: 80,
            lines: &[(LULLABY, I::Bell, 12, 0.9)],
            backing: &[(B::Rolling, I::Pluck, 0.4), (B::Pads, I::Strings, 0.4)],
        },
    ],
    ending: ("C", I::Strings, I::Bell),
};
pub const MOUNTAIN_KING: Piece = Piece {
    title: "In the Hall of the Mountain King",
    bar: 16,
    loud: 1.3,
    passes: &[
        Pass {
            chords: KING_CHORDS,
            bpm: 92,
            lines: &[(KING, I::Pizzicato, 0, 1.0)],
            backing: &[],
        },
        Pass {
            chords: KING_CHORDS,
            bpm: 102,
            lines: &[(KING, I::Pizzicato, 12, 0.9), (KING, I::Cello, 0, 0.6)],
            backing: &[(B::Pizzicato, I::Pizzicato, 0.8)],
        },
        Pass {
            chords: KING_CHORDS,
            bpm: 114,
            lines: &[(KING, I::Oboe, 12, 0.85), (KING, I::Cello, 0, 0.7)],
            backing: &[(B::Pizzicato, I::Pizzicato, 0.8)],
        },
        Pass {
            chords: KING_CHORDS,
            bpm: 128,
            lines: &[(KING, I::Violin, 12, 0.85), (KING, I::Cello, 0, 0.8)],
            backing: &[
                (B::Pizzicato, I::Pizzicato, 0.8),
                (B::Beats, I::Strings, 0.5),
            ],
        },
        Pass {
            chords: KING_CHORDS,
            bpm: 146,
            lines: &[
                (KING, I::Violin, 24, 0.8),
                (KING, I::Horn, 12, 0.8),
                (KING, I::Cello, 0, 0.8),
            ],
            backing: &[
                (B::Pizzicato, I::Pizzicato, 0.8),
                (B::Beats, I::Strings, 0.65),
                (B::Drum, I::Timpani, 0.8),
            ],
        },
        Pass {
            chords: KING_CHORDS,
            bpm: 166,
            lines: &[
                (KING, I::Brass, 12, 0.9),
                (KING, I::Violin, 24, 0.85),
                (KING, I::Horn, 0, 0.8),
            ],
            backing: &[
                (B::Pizzicato, I::Pizzicato, 0.8),
                (B::Beats, I::Brass, 0.5),
                (B::Pizzicato, I::Timpani, 0.7),
            ],
        },
    ],
    ending: ("Bm", I::Brass, I::Violin),
};
pub const NEW_WORLD: Piece = Piece {
    title: "Largo from the New World",
    bar: 16,
    loud: 1.2,
    passes: &[
        Pass {
            chords: LARGO_CHORDS,
            bpm: 60,
            lines: &[(LARGO, I::Oboe, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.6), (B::Pads, I::Strings, 0.65)],
        },
        Pass {
            chords: LARGO_CHORDS,
            bpm: 60,
            lines: &[(LARGO, I::Oboe, 0, 0.9)],
            backing: &[(B::Bass, I::Cello, 0.6), (B::Pads, I::Strings, 0.65)],
        },
        Pass {
            chords: LARGO_MIDDLE_CHORDS,
            bpm: 60,
            lines: &[(LARGO_MIDDLE, I::Flute, 0, 0.9)],
            backing: &[
                (B::Bass, I::Cello, 0.6),
                (B::Pads, I::Strings, 0.65),
                (B::Rolling, I::Pluck, 0.3),
            ],
        },
        Pass {
            chords: LARGO_CHORDS,
            bpm: 60,
            lines: &[(LARGO, I::Horn, 0, 0.9)],
            backing: &[
                (B::Bass, I::Cello, 0.6),
                (B::Pads, I::Strings, 0.65),
                (B::Rolling, I::Pluck, 0.3),
            ],
        },
    ],
    ending: ("C", I::Strings, I::Horn),
};
pub const SPRING: Piece = Piece {
    title: "Spring",
    bar: 16,
    loud: 1.35,
    passes: &[
        Pass {
            chords: "E",
            bpm: 88,
            lines: &[(SPRING_LEAD_IN, I::Violin, 0, 0.9)],
            backing: &[],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_A, I::Violin, 0, 0.95),
                (SPRING_A, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[(SPRING_A, I::Violin, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_B_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_B, I::Violin, 0, 0.95),
                (SPRING_B, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_B_CHORDS,
            bpm: 88,
            lines: &[(SPRING_B, I::Violin, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_A, I::Violin, 0, 0.95),
                (SPRING_A, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[(SPRING_A, I::Flute, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_B_CHORDS,
            bpm: 88,
            lines: &[(SPRING_B, I::Flute, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_B_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_B, I::Violin, 0, 0.95),
                (SPRING_B, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[(SPRING_A, I::Violin, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_A, I::Violin, 0, 0.95),
                (SPRING_A, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_B_CHORDS,
            bpm: 88,
            lines: &[(SPRING_B, I::Oboe, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_B_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_B, I::Violin, 0, 0.95),
                (SPRING_B, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_A, I::Violin, 0, 0.95),
                (SPRING_A, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[(SPRING_A, I::Flute, 0, 0.6)],
            backing: &[(B::Beats, I::Strings, 0.3), (B::Bass, I::Cello, 0.45)],
        },
        Pass {
            chords: SPRING_A_CHORDS,
            bpm: 88,
            lines: &[
                (SPRING_A, I::Violin, 0, 0.95),
                (SPRING_A, I::Oboe, -12, 0.55),
            ],
            backing: &[
                (B::Beats, I::Strings, 0.55),
                (B::Bass, I::Cello, 0.7),
                (B::Beats, I::Harpsichord, 0.4),
            ],
        },
    ],
    ending: ("E", I::Strings, I::Violin),
};
