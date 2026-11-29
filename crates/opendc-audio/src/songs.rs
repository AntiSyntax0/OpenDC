//! The tunes that come with the game, six of each kind. Each is a pair of
//! sections written as chords, a bar between each `|`, with the choice of who
//! plays and how. The composer makes the arrangement and the melodies from
//! them, the same every time. All of them were written for OpenDC and are
//! under the game's license, as is the code that plays them.

use crate::Mood;
use crate::instruments::Instrument as I;

pub struct Song {
    pub title: &'static str,
    pub mood: Mood,
    /// Beats a minute, four to a bar.
    pub bpm: u16,
    pub(crate) a: &'static str,
    pub(crate) b: &'static str,
    /// Who has the tune.
    pub(crate) lead: I,
    /// Who takes the solos and answers.
    pub(crate) answer: I,
    pub(crate) comp: I,
    pub(crate) bass: I,
    /// Which of its kind's patterns it uses.
    pub(crate) groove: u8,
    pub(crate) seed: u32,
}

macro_rules! song {
    ($title:literal, $mood:ident, $bpm:literal, $lead:ident, $answer:ident, $comp:ident,
     $bass:ident, $groove:literal, $seed:literal, $a:literal, $b:literal) => {
        Song {
            title: $title,
            mood: Mood::$mood,
            bpm: $bpm,
            a: $a,
            b: $b,
            lead: I::$lead,
            answer: I::$answer,
            comp: I::$comp,
            bass: I::$bass,
            groove: $groove,
            seed: $seed,
        }
    };
}

pub const SONGS: [Song; 18] = [
    song!(
        "First Rack Blues",
        Jazz,
        126,
        Vibes,
        Clarinet,
        ElectricPiano,
        UprightBass,
        0,
        11,
        "F13|Bb9|F13|Cm7 F7|Bb9|Bdim7|F13 D7b9|Gm9 C13",
        "Gm9|C13|F13|D7b9|Gm9|C13|Am7 D7b9|Gm7 C7"
    ),
    song!(
        "Cold Aisle Strut",
        Jazz,
        138,
        Clarinet,
        ElectricPiano,
        ElectricPiano,
        UprightBass,
        1,
        23,
        "Cm9|Cm9|Fm9|Cm9|Abmaj7|G7b9|Cm9 Am7b5|Dm7b5 G7b9",
        "Fm9|Bb13|Ebmaj9|Abmaj7|Dm7b5|G7b9|Cm9|G7b9"
    ),
    song!(
        "Uplink at Dawn",
        Jazz,
        108,
        Flute,
        Vibes,
        ElectricPiano,
        UprightBass,
        2,
        37,
        "Dmaj9|Bm9|Em9|A13|F#m7 B7b9|Em9 A13|Dmaj9 B7|Em7 A7sus4",
        "Gmaj7|Gm6|F#m7|B7b9|Em9|A13|Dmaj9|A7sus4"
    ),
    song!(
        "Invoice Paid",
        Jazz,
        148,
        Brass,
        Vibes,
        Organ,
        UprightBass,
        3,
        41,
        "Bbmaj7 G7|Cm7 F7|Dm7 G7|Cm7 F7|Bb7|Ebmaj7 Ebm6|Dm7 G7|Cm7 F7",
        "D7|D7|G13|G13|C9|C9|F13|F7b9"
    ),
    song!(
        "Night Shift Waltz in Four",
        Jazz,
        96,
        ElectricPiano,
        Clarinet,
        ElectricPiano,
        UprightBass,
        2,
        53,
        "Ebmaj9|C7b9|Fm9|Bb13|Gm7|C7b9|Fm9|Bb7sus4",
        "Abmaj7|Abm6|Gm7|C7b9|F9|F9|Fm9|Bb13"
    ),
    song!(
        "Patch Panel Shuffle",
        Jazz,
        132,
        Vibes,
        Brass,
        ElectricPiano,
        UprightBass,
        0,
        67,
        "G13|C9|G13|G13|C9|C#dim7|G13 E7b9|Am9 D13",
        "Cmaj7|Cm6|Bm7|E7b9|Am9|D13|G6 E7b9|Am7 D7"
    ),
    song!(
        "Humming Halls",
        Ambient,
        72,
        Flute,
        Bell,
        Bell,
        SubBass,
        0,
        71,
        "Cmaj9|Cmaj9|Am9|Am9|Fmaj7#11|Fmaj7#11|G7sus4|G7sus4",
        "Em7|Em7|Fmaj9|Fmaj9|Dm9|Dm9|G7sus4|G7sus4"
    ),
    song!(
        "Fiber Light",
        Ambient,
        80,
        Bell,
        Flute,
        Pluck,
        SubBass,
        1,
        83,
        "Dmaj9|Dmaj9|F#m7|F#m7|Gmaj7#11|Gmaj7#11|Em9|A7sus4",
        "Bm9|Bm9|Gmaj9|Gmaj9|Em9|Em9|A7sus4|A7sus4"
    ),
    song!(
        "Quiet Uptime",
        Ambient,
        66,
        ElectricPiano,
        Vibes,
        Pluck,
        SubBass,
        2,
        97,
        "Fmaj9|Fmaj9|Em7|Am9|Dm9|Dm9|Bbmaj7#11|C7sus4",
        "Gm9|Gm9|Am7|Am7|Bbmaj9|Bbmaj9|C7sus4|C7sus4"
    ),
    song!(
        "Snow on the Chillers",
        Ambient,
        76,
        Vibes,
        Bell,
        Bell,
        SubBass,
        3,
        101,
        "Am9|Am9|Fmaj7|Fmaj7|Cmaj9|Cmaj9|Gsus4|G",
        "Dm9|Dm9|Am9|Am9|Bbmaj7#11|Bbmaj7#11|E7sus4|E7sus4"
    ),
    song!(
        "Overnight Backup",
        Ambient,
        70,
        Flute,
        ElectricPiano,
        Pluck,
        SubBass,
        1,
        113,
        "Ebmaj9|Ebmaj9|Cm9|Cm9|Abmaj7#11|Abmaj7#11|Fm9|Bb7sus4",
        "Gm7|Gm7|Abmaj9|Abmaj9|Fm9|Fm9|Bb7sus4|Bb7sus4"
    ),
    song!(
        "Green Lights",
        Ambient,
        84,
        Bell,
        Flute,
        Pluck,
        SubBass,
        2,
        127,
        "Gadd9|Gadd9|Em9|Em9|Cmaj7#11|Cmaj7#11|D7sus4|D7sus4",
        "Bm7|Bm7|Cmaj9|Cmaj9|Am9|Am9|D7sus4|D7sus4"
    ),
    song!(
        "Load Test",
        Funk,
        104,
        SynthLead,
        Brass,
        Clav,
        SlapBass,
        0,
        131,
        "Em9|Em9|A13|A13|Em9|Em9|Cmaj7|B7b9",
        "Am9|D9|Gmaj7|Cmaj7|F#m7b5|B7b9|Em9|B7sus4"
    ),
    song!(
        "Breaker Panel Boogie",
        Funk,
        112,
        Brass,
        SynthLead,
        Clav,
        SlapBass,
        1,
        149,
        "E9|E9|E9|G9 A9|E9|E9|C9|B7b9",
        "A13|A13|E9|E9|F#m7|B13|C9|B9"
    ),
    song!(
        "Overclocked",
        Funk,
        118,
        SquareLead,
        SynthLead,
        ElectricPiano,
        SlapBass,
        2,
        157,
        "Am9|D9|Am9|D9|Am9|D9|Fmaj7|E7b9",
        "Dm9|G13|Cmaj9|Fmaj7|Bm7b5|E7b9|Am9|E7sus4"
    ),
    song!(
        "Same Day Delivery",
        Funk,
        100,
        SynthLead,
        Organ,
        Clav,
        SlapBass,
        1,
        163,
        "Cm9|F9|Cm9|F9|Abmaj7|Bb13|Cm9|G7b9",
        "Fm9|Bb9|Ebmaj7|Abmaj7|Dm7b5|G7b9|Cm9|Bb9"
    ),
    song!(
        "Redundant Pair",
        Funk,
        108,
        SquareLead,
        Brass,
        Organ,
        SlapBass,
        0,
        179,
        "D9|D9|G9|D9|D9|D9|Bb9|A7sus4",
        "Gmaj7|F#m7|Em9|A13|Gmaj7|F#m7 B7b9|Em9|A7sus4"
    ),
    song!(
        "Ship It Friday",
        Funk,
        114,
        Brass,
        SquareLead,
        Clav,
        SlapBass,
        2,
        191,
        "Gm9|C9|Gm9|C9|Ebmaj7|F13|Gm9|D7b9",
        "Cm9|F13|Bbmaj9|Ebmaj7|Am7b5|D7b9|Gm9|D7sus4"
    ),
];
