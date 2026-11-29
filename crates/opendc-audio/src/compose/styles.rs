//! How the Celtic, reggae, pop, rock, techno and synthwave tunes are
//! arranged. Their melodies keep to the notes of the tune's key, and agree with
//! the chord on the beat.

use super::{Bar, Part, Role, Writer, bars_of, chord_at};
use crate::Mood;
use crate::dsp::Rng;
use crate::instruments::Instrument as I;
use crate::songs::Song;
use crate::theory::{Chord, Key};

/// The kinds of Celtic tune, by a song's groove.
const REEL: u8 = 0;
const JIG: u8 = 1;
const AIR: u8 = 2;

/// Sixteenths to a bar. Jigs and airs have bars of twelve.
pub(super) fn slots(song: &Song) -> u32 {
    if song.mood == Mood::Celtic && song.groove != REEL {
        12
    } else {
        16
    }
}

/// The sections in order, and which of the two each one is.
fn plan(song: &Song) -> Vec<(Role, u32)> {
    use Role::{Break, Head, Intro, Solo};
    let a = (Head, 0);
    let b = (Head, 1);
    let intro = (Intro, 0);
    match song.mood {
        // Twice through each half, and round again.
        Mood::Celtic => {
            let rounds = match song.groove {
                JIG => 4,
                REEL => 3,
                _ => 2,
            };
            let mut plan = vec![intro];
            for _ in 0..rounds {
                plan.extend([a, a, b, b]);
            }
            plan
        }
        Mood::Reggae => vec![intro, a, a, b, a, (Break, 0), (Solo, 0), b, a],
        Mood::Pop => vec![intro, a, b, a, b, (Break, 0), b, b],
        Mood::Rock => vec![intro, a, a, b, a, b, (Solo, 1), a, b, b],
        Mood::Techno => vec![intro, a, a, b, (Break, 1), a, b, b, a],
        _ => vec![intro, a, a, b, a, b, (Solo, 0), b, a],
    }
}

pub(super) fn form(song: &Song) -> Vec<Part> {
    let slots = slots(song);
    let (a, b) = (bars_of(song.a, slots), bars_of(song.b, slots));
    let mut parts: Vec<Part> = Vec::new();
    for (role, letter) in plan(song) {
        let section = if letter == 0 { &a } else { &b };
        let chosen: Vec<Bar> = match role {
            // Techno takes its time to begin.
            Role::Intro if song.mood != Mood::Techno => section[section.len() - 4..].to_vec(),
            _ => section.clone(),
        };
        let time = parts
            .iter()
            .filter(|p| p.role == role && p.letter == letter)
            .count() as u32;
        parts.push(Part {
            bars: chosen,
            after: a[0][0].1,
            role,
            letter,
            time,
        });
    }
    for i in 0..parts.len().saturating_sub(1) {
        parts[i].after = parts[i + 1].bars[0][0].1;
    }
    parts
}

/// How a melody goes, who has it, and any second instrument that plays it
/// too, with the semitones it is moved by.
type Voices = (&'static Style, I, Option<(I, i32)>);

/// The rhythm of a bar, as the slot and length of each note.
type Cell = &'static [(u32, u32)];

/// How a tune's melody goes.
struct Style {
    cells: &'static [Cell],
    /// Which of four ideas each bar of eight takes.
    order: [usize; 8],
    /// How far a note moves from the one before, in steps of the key.
    steps: &'static [i32],
    low: i32,
    high: i32,
}

const REEL_STYLE: Style = Style {
    cells: &[
        &[
            (0, 2),
            (2, 2),
            (4, 2),
            (6, 2),
            (8, 2),
            (10, 2),
            (12, 2),
            (14, 2),
        ],
        &[(0, 4), (4, 2), (6, 2), (8, 2), (10, 2), (12, 2), (14, 2)],
        &[(0, 2), (2, 2), (4, 2), (6, 2), (8, 4), (12, 2), (14, 2)],
        &[(0, 2), (2, 2), (4, 4), (8, 2), (10, 2), (12, 4)],
    ],
    order: [0, 1, 0, 2, 0, 1, 3, 2],
    steps: &[-1, -1, -1, 1, 1, 1, 2, -2, 3, -3],
    low: 67,
    high: 86,
};

const JIG_STYLE: Style = Style {
    cells: &[
        &[(0, 2), (2, 2), (4, 2), (6, 2), (8, 2), (10, 2)],
        &[(0, 4), (4, 2), (6, 2), (8, 2), (10, 2)],
        &[(0, 2), (2, 2), (4, 2), (6, 4), (10, 2)],
        &[(0, 4), (4, 2), (6, 4), (10, 2)],
    ],
    order: [0, 1, 0, 2, 0, 1, 3, 2],
    steps: &[-1, -1, -1, 1, 1, 1, 2, -2, 3, -2],
    low: 67,
    high: 86,
};

const AIR_STYLE: Style = Style {
    cells: &[
        &[(0, 6), (6, 2), (8, 4)],
        &[(0, 8), (8, 4)],
        &[(0, 4), (4, 4), (8, 4)],
        &[(0, 12)],
    ],
    order: [0, 1, 2, 3, 0, 1, 2, 3],
    steps: &[-1, -1, 1, 1, 2, -2, 3, -1],
    low: 67,
    high: 84,
};

const REGGAE_STYLE: Style = Style {
    cells: &[
        &[(2, 2), (4, 3), (10, 2), (12, 3)],
        &[(0, 3), (3, 3), (6, 4)],
        &[(6, 2), (8, 2), (10, 4)],
        &[(2, 2), (4, 2), (6, 6)],
    ],
    order: [0, 1, 0, 2, 0, 1, 3, 2],
    steps: &[-1, -1, 1, 1, 2, -2, 0],
    low: 64,
    high: 81,
};

const POP_VERSE: Style = Style {
    cells: &[
        &[(0, 2), (2, 2), (4, 3), (7, 3), (10, 4)],
        &[(2, 2), (4, 2), (6, 4), (12, 3)],
        &[(0, 3), (3, 3), (6, 2), (8, 6)],
        &[(4, 2), (6, 2), (8, 2), (10, 2), (12, 4)],
    ],
    order: [0, 1, 0, 2, 0, 1, 0, 3],
    steps: &[-1, -1, 1, 1, 0, 0, 2, -2],
    low: 62,
    high: 76,
};

const POP_CHORUS: Style = Style {
    cells: &[
        &[(0, 4), (4, 2), (6, 4), (10, 2), (12, 4)],
        &[(0, 6), (6, 6), (12, 4)],
        &[(0, 3), (3, 3), (6, 2), (8, 4), (12, 2), (14, 2)],
        &[(0, 8), (10, 2), (12, 4)],
    ],
    order: [0, 1, 0, 2, 0, 1, 0, 3],
    steps: &[-1, 1, 1, -1, 2, -2, 0, 3],
    low: 67,
    high: 83,
};

const ROCK_STYLE: Style = Style {
    cells: &[
        &[(0, 6), (6, 2), (8, 4), (12, 4)],
        &[(0, 4), (4, 4), (10, 6)],
        &[(2, 2), (4, 4), (8, 2), (10, 2), (12, 4)],
        &[(0, 10), (12, 4)],
    ],
    order: [0, 1, 0, 2, 0, 1, 0, 3],
    steps: &[-1, -1, 1, 1, 2, -2, 0],
    low: 64,
    high: 81,
};

const ROCK_SOLO: Style = Style {
    cells: &[
        &[(0, 2), (2, 2), (4, 2), (6, 2), (8, 2), (10, 2), (12, 4)],
        &[(0, 1), (1, 1), (2, 2), (4, 4), (8, 1), (9, 1), (10, 6)],
        &[(0, 6), (6, 2), (8, 2), (10, 2), (12, 2), (14, 2)],
        &[(2, 2), (4, 10)],
    ],
    order: [0, 1, 0, 2, 1, 0, 2, 3],
    steps: &[-1, -1, 1, 1, 1, -1, 2, -2],
    low: 69,
    high: 88,
};

const TECHNO_STYLE: Style = Style {
    cells: &[
        &[(0, 2), (3, 2), (6, 2), (10, 2), (12, 2)],
        &[(2, 1), (5, 1), (8, 1), (11, 1), (14, 2)],
        &[(0, 3), (6, 3), (12, 4)],
        &[(0, 1), (2, 1), (4, 1), (7, 1), (10, 1), (13, 1)],
    ],
    // One riff, over and over.
    order: [0, 0, 0, 1, 0, 0, 0, 2],
    steps: &[0, 0, -2, 2, 1, -1, 4, -4],
    low: 64,
    high: 79,
};

const WAVE_STYLE: Style = Style {
    cells: &[
        &[(0, 6), (6, 10)],
        &[(0, 4), (4, 2), (6, 6), (12, 4)],
        &[(2, 4), (6, 2), (8, 8)],
        &[(0, 12), (12, 2), (14, 2)],
    ],
    order: [0, 1, 0, 2, 0, 1, 3, 2],
    steps: &[-1, -1, 1, 1, 2, -2, 4, -3],
    low: 66,
    high: 83,
};

impl Writer<'_> {
    pub(super) fn style_bar(&mut self, at: u32, part: &Part, i: usize) {
        match self.song.mood {
            Mood::Celtic => self.celtic_bar(at, part, i),
            Mood::Reggae => self.reggae_bar(at, part, i),
            Mood::Pop => self.pop_bar(at, part, i),
            Mood::Rock => self.rock_bar(at, part, i),
            Mood::Techno => self.techno_bar(at, part, i),
            _ => self.wave_bar(at, part, i),
        }
    }

    /// A chord strummed, one string a moment after another.
    fn strum(&mut self, by: I, bar: u32, slot: u32, length: u32, chord: Chord, level: f32) {
        let from = self.time(bar, slot);
        let held = length as f32 * self.beat / 4.0 * 0.92;
        for (n, note) in chord.voicing(60).into_iter().enumerate() {
            self.play(by, from + n as f32 * 0.012, held, note, level);
        }
    }

    /// The last bars of a section, led out of on the toms.
    fn tom_fill(&mut self, at: u32) {
        for (slot, note, level) in [(10, 52, 0.7), (12, 48, 0.8), (13, 48, 0.6), (14, 43, 0.9)] {
            self.hit(I::Tom, at, slot, 1, note, level);
        }
    }

    fn celtic_bar(&mut self, at: u32, part: &Part, i: usize) {
        let song = self.song;
        let bar = &part.bars[i];
        let slots = self.slots;
        // Each time round, more of the band joins in.
        let round = if part.role == Role::Intro {
            0
        } else {
            part.time / 2
        };
        let home = bars_of(song.a, slots)[0][0].1;
        let drones = song.groove == AIR || round >= 2 || part.role == Role::Intro;
        if drones && i.is_multiple_of(2) {
            let root = home.root_above(43);
            self.hit(I::Drone, at, 0, slots * 2, root, 0.8);
        }
        let first = chord_at(bar, 0);
        if song.groove == AIR {
            // A harp rolling up through the chord.
            let low = first.root_above(48);
            let mut notes = vec![low, first.tone_near(low + 7)];
            let mut up = first.voicing(66);
            notes.append(&mut up);
            notes.push(first.tone_near(76));
            for step in 0..6 {
                let note = notes[step as usize % notes.len()];
                let level = if step == 0 { 0.8 } else { 0.55 };
                self.hit(song.comp, at, step * 2, 4, note, level);
            }
            if round >= 1 {
                self.chord(at, 0, slots, first, 0.7, I::Strings);
                let root = first.root_above(36);
                self.hit(song.bass, at, 0, slots, root, 0.7);
            }
            return;
        }
        let half = slots / 2;
        for beat in 0..2 {
            let from = beat * half;
            let chord = chord_at(bar, from);
            let root = chord.root_above(40);
            let note = if beat == 0 {
                root
            } else {
                chord.tone_near(root + 7)
            };
            self.hit(song.bass, at, from, 3, note, 0.75);
            // The strum falls just before the next bass note.
            let strum = from + 4;
            self.strum(song.comp, at, strum, 3, chord, 0.7);
            if song.groove == REEL && round >= 1 {
                self.strum(song.comp, at, strum + 2, 1, chord, 0.4);
            }
        }
        if round >= 3 {
            self.chord(at, 0, slots, first, 0.6, I::Accordion);
        }
        if part.role != Role::Intro && round >= 1 {
            for slot in (0..slots).step_by(2) {
                let level = if slot % half == 0 {
                    0.9
                } else if slot % 4 == 0 {
                    0.55
                } else {
                    0.35
                };
                self.hit(I::Bodhran, at, slot, 1, 50, level);
            }
            if i + 1 == part.bars.len() {
                self.hit(I::Bodhran, at, slots - 3, 1, 50, 0.7);
                self.hit(I::Bodhran, at, slots - 1, 1, 50, 0.8);
            }
        }
    }

    fn reggae_bar(&mut self, at: u32, part: &Part, i: usize) {
        let song = self.song;
        let bar = &part.bars[i];
        let groove = usize::from(song.groove.min(2));
        let dub = part.role == Role::Break;
        let opening = part.role == Role::Intro && i < 2;
        // The slot, semitones above the root, and slots held. The bass leads.
        const LINES: [&[(u32, i32, u32)]; 3] = [
            &[(0, 0, 3), (4, 7, 2), (10, 0, 2), (12, 3, 2), (14, 5, 2)],
            &[(0, 0, 2), (3, 0, 1), (6, 12, 2), (8, 7, 4), (14, 5, 2)],
            &[(2, 0, 2), (4, 0, 2), (7, 7, 3), (10, 10, 2), (12, 7, 4)],
        ];
        for &(slot, above, length) in LINES[groove] {
            let chord = chord_at(bar, slot);
            let root = chord.root_above(31);
            let note = match above {
                3 => chord.tone_near(root + 4),
                _ => chord.scale_near(root + above),
            };
            let level = if slot == 0 { 1.0 } else { 0.85 };
            self.hit(song.bass, at, slot, length, note, level);
        }
        if !opening {
            for slot in [2, 6, 10, 14] {
                // In the break the guitar only drops by now and then.
                if !dub || (slot == 6 && i.is_multiple_of(2)) {
                    self.strum(song.comp, at, slot, 1, chord_at(bar, slot), 0.85);
                }
            }
        }
        if !dub && part.role != Role::Intro {
            // The organ bubbles along under the guitar.
            for (slot, level) in [(2, 0.45), (3, 0.28), (10, 0.45), (11, 0.28)] {
                self.chord(at, slot, 1, chord_at(bar, slot), level, I::Organ);
            }
        }
        let kicks: &[u32] = match groove {
            0 => &[4, 12],
            1 => &[0, 4, 8, 12],
            _ => &[0, 8, 12],
        };
        for &slot in kicks {
            let level = if slot % 8 == 4 { 0.95 } else { 0.6 };
            self.drum(I::Kick, at, slot, level);
        }
        for slot in [4, 12] {
            self.drum(I::Rim, at, slot, 0.95);
        }
        for slot in (0..16).step_by(2) {
            let level = if slot % 4 == 2 { 0.85 } else { 0.5 };
            self.drum(I::Hat, at, slot, level);
        }
        if i % 4 == 3 {
            self.drum(I::OpenHat, at, 14, 0.6);
            self.drum(I::Hat, at, 15, 0.4);
        }
        if i + 1 == part.bars.len() {
            for (slot, level) in [(13, 0.4), (14, 0.55), (15, 0.75)] {
                self.drum(I::Snare, at, slot, level);
            }
        }
        if (part.letter == 1 || dub) && i.is_multiple_of(4) {
            self.chord(at, 0, 3, chord_at(bar, 0), 0.5, I::Brass);
        }
    }

    fn pop_bar(&mut self, at: u32, part: &Part, i: usize) {
        let song = self.song;
        let bar = &part.bars[i];
        let ballad = song.groove == 2;
        let chorus = part.role == Role::Head && part.letter == 1;
        let bridge = part.role == Role::Break;
        let intro = part.role == Role::Intro;

        // The chords.
        let hits: &[(u32, u32)] = match (chorus, song.groove) {
            (_, 2) => &[(0, 4), (4, 4), (8, 4), (12, 4)],
            (true, 1) => &[(0, 2), (3, 2), (6, 2), (10, 2), (12, 2)],
            (true, _) => &[(0, 3), (3, 3), (6, 4), (10, 2), (12, 4)],
            (false, 1) => &[(2, 2), (6, 2), (10, 2), (14, 2)],
            (false, _) => &[(0, 6), (6, 4), (10, 6)],
        };
        for &(slot, length) in hits {
            let level = if chorus { 0.8 } else { 0.7 };
            self.chord(at, slot, length, chord_at(bar, slot), level, song.comp);
        }
        if chorus || bridge {
            for &(slot, chord) in bar {
                self.chord(at, slot, 16 - slot, chord, 0.75, I::Pad);
            }
        }
        if intro && i < 2 {
            return;
        }
        // The bass.
        if ballad || bridge {
            for slot in [0, 8] {
                let root = chord_at(bar, slot).root_above(31);
                self.hit(song.bass, at, slot, 7, root, 0.85);
            }
        } else {
            for slot in (0..16).step_by(2) {
                if !chorus && matches!(slot, 2 | 10) {
                    continue;
                }
                let chord = chord_at(bar, slot);
                let root = chord.root_above(31);
                let octave = song.groove == 1 && slot % 4 == 2;
                let note = if octave { root + 12 } else { root };
                let level = if slot % 8 == 0 { 0.95 } else { 0.7 };
                self.hit(song.bass, at, slot, 2, note, level);
            }
        }
        // The drums, which stand aside for the bridge.
        if bridge {
            if i >= 6 {
                for slot in (0..16).step_by(if i == 7 { 1 } else { 2 }) {
                    self.drum(I::Snare, at, slot, 0.25 + slot as f32 * 0.03);
                }
            }
            return;
        }
        if song.groove == 1 {
            for slot in [0, 4, 8, 12] {
                self.drum(I::Kick, at, slot, 0.9);
            }
        } else {
            self.drum(I::Kick, at, 0, 0.95);
            self.drum(I::Kick, at, 8, 0.8);
            if chorus {
                self.drum(I::Kick, at, 10, 0.6);
            }
        }
        for slot in [4, 12] {
            let (drum, level) = if ballad && !chorus {
                (I::Rim, 0.7)
            } else {
                (I::Snare, 0.85)
            };
            self.drum(drum, at, slot, level);
            if chorus {
                self.drum(I::Clap, at, slot, 0.7);
            }
        }
        for slot in (0..16).step_by(2) {
            let open = song.groove == 1 && slot % 4 == 2 && chorus;
            let drum = if open { I::OpenHat } else { I::Hat };
            let level = if slot % 4 == 0 { 0.8 } else { 0.55 };
            self.drum(drum, at, slot, level);
        }
        if chorus && i == 0 {
            self.drum(I::Crash, at, 0, 0.8);
        }
        if i + 1 == part.bars.len() && !ballad {
            self.tom_fill(at);
        }
    }

    fn rock_bar(&mut self, at: u32, part: &Part, i: usize) {
        let song = self.song;
        let bar = &part.bars[i];
        let half_time = song.groove == 2;
        let big = part.letter == 1;
        let bare = part.role == Role::Intro && i < 2;

        // Power chords: the root, its fifth and the root again.
        let riff: &[(u32, u32)] = match (big, song.groove) {
            (true, 1) => &[(0, 2), (2, 2), (4, 4), (8, 2), (10, 2), (12, 4)],
            (true, _) => &[(0, 6), (6, 4), (10, 6)],
            (false, 1) => &[
                (0, 1),
                (2, 1),
                (4, 1),
                (6, 2),
                (8, 1),
                (10, 1),
                (12, 2),
                (14, 2),
            ],
            (false, 2) => &[(0, 4), (6, 1), (8, 4), (14, 2)],
            (false, _) => &[
                (0, 2),
                (2, 1),
                (4, 1),
                (6, 2),
                (8, 2),
                (10, 1),
                (12, 1),
                (14, 2),
            ],
        };
        for &(slot, length) in riff {
            let slot_chord = chord_at(bar, slot);
            let root = slot_chord.root_above(40);
            let level = if length >= 2 { 0.9 } else { 0.7 };
            for above in [0, 7, 12] {
                self.hit(I::RockGuitar, at, slot, length, root + above, level);
            }
        }
        if bare {
            return;
        }
        for slot in (0..16).step_by(2) {
            let root = chord_at(bar, slot).root_above(28);
            let level = if slot % 4 == 0 { 0.9 } else { 0.7 };
            self.hit(song.bass, at, slot, 2, root, level);
        }
        let kicks: &[u32] = match song.groove {
            0 => &[0, 8, 10],
            1 => &[0, 3, 8, 10, 11],
            _ => &[0, 2, 10],
        };
        for &slot in kicks {
            self.drum(I::Kick, at, slot, if slot == 0 { 1.0 } else { 0.8 });
        }
        let snares: &[u32] = if half_time { &[8] } else { &[4, 12] };
        for &slot in snares {
            self.drum(I::Snare, at, slot, 1.0);
        }
        for slot in (0..16).step_by(2) {
            let drum = if big { I::Ride } else { I::Hat };
            let level = if slot % 4 == 0 { 0.9 } else { 0.6 };
            self.drum(drum, at, slot, level);
        }
        if i == 0 || (big && i == 4) {
            self.drum(I::Crash, at, 0, 0.9);
        }
        if i + 1 == part.bars.len() {
            self.tom_fill(at);
        }
    }

    fn techno_bar(&mut self, at: u32, part: &Part, i: usize) {
        let song = self.song;
        let bar = &part.bars[i];
        let opening = part.role == Role::Intro;
        let gone = part.role == Role::Break;
        let full = part.role == Role::Head && (part.letter == 1 || part.time > 0);

        // A sixteen step bass line, the same each bar, from the tune's own
        // stream of chance.
        let mut chance = Rng::new(song.seed * 31 + 7);
        let line: Vec<Option<(i32, f32)>> = (0..16)
            .map(|slot| {
                let sounds = slot == 0 || chance.below(100) < 62;
                let above = *chance.pick(&[0, 0, 0, 12, 0, 7, 10, 3]);
                let level = if chance.below(4) == 0 { 1.0 } else { 0.65 };
                sounds.then_some((above, level))
            })
            .collect();
        if !gone && (!opening || i >= 4) {
            for (slot, step) in line.iter().enumerate() {
                let Some((above, level)) = *step else {
                    continue;
                };
                let slot = slot as u32;
                // The kick has the beat to itself.
                if song.bass != I::AcidBass && slot.is_multiple_of(4) {
                    continue;
                }
                let chord = chord_at(bar, slot);
                let root = chord.root_above(31);
                let note = chord.scale_near(root + above);
                self.hit(song.bass, at, slot, 1, note, level);
            }
        }
        if gone || full {
            for &(slot, chord) in bar {
                self.chord(at, slot, 16 - slot, chord, 0.7, I::Pad);
            }
        }
        if full || gone {
            // A figure through the chord, thinner while the drums are away.
            let mut notes = bar[0].1.voicing(66);
            notes.push(notes[0] + 12);
            let step = if gone || song.groove == 2 { 2 } else { 4 };
            for (n, slot) in (0..16).step_by(step).enumerate() {
                let at_note = match song.groove {
                    0 => n % notes.len(),
                    1 => (n * 3) % notes.len(),
                    _ => notes.len() - 1 - n % notes.len(),
                };
                self.hit(I::Arp, at, slot, 1, notes[at_note], 0.6);
            }
        }
        if part.letter == 1 && !gone {
            const STABS: [&[u32]; 3] = [&[3, 11], &[2, 10, 13], &[6, 14]];
            for &slot in STABS[usize::from(song.groove.min(2))] {
                self.chord(at, slot, 2, chord_at(bar, slot), 0.8, song.comp);
            }
        }
        if gone {
            // The roll that brings the drums back.
            if i >= 6 {
                let every = if i == 7 { 1 } else { 2 };
                for slot in (0..16).step_by(every) {
                    let level = 0.2 + (slot as f32 + (i - 6) as f32 * 16.0) * 0.022;
                    self.drum(I::Snare, at, slot, level);
                }
            }
            return;
        }
        for slot in [0, 4, 8, 12] {
            self.drum(I::BigKick, at, slot, 0.95);
        }
        if !opening || i >= 2 {
            for slot in [2, 6, 10, 14] {
                self.drum(I::OpenHat, at, slot, if opening { 0.5 } else { 0.75 });
            }
        }
        if !opening {
            for slot in [4, 12] {
                self.drum(I::Clap, at, slot, 0.8);
            }
        }
        if full {
            for slot in 0..16u32 {
                if slot % 4 != 2 {
                    let level = if slot % 2 == 1 { 0.45 } else { 0.28 };
                    self.drum(I::Hat, at, slot, level);
                }
            }
        }
        if i == 0 && !opening {
            self.drum(I::Crash, at, 0, 0.7);
        }
    }

    fn wave_bar(&mut self, at: u32, part: &Part, i: usize) {
        let song = self.song;
        let bar = &part.bars[i];
        let intro = part.role == Role::Intro;
        let big = part.letter == 1;
        for &(slot, chord) in bar {
            self.chord(at, slot, 16 - slot, chord, 0.85, I::Pad);
        }
        // Sixteenths running through the chord.
        let mut notes = chord_at(bar, 0).voicing(64);
        let octave: Vec<i32> = notes.iter().map(|n| n + 12).collect();
        notes.extend(octave);
        let count = notes.len();
        let step = if song.groove == 2 { 2 } else { 1 };
        for (n, slot) in (0..16).step_by(step).enumerate() {
            let index = match song.groove {
                0 => n % count,
                1 => {
                    let turn = n % (count * 2 - 2);
                    turn.min(count * 2 - 2 - turn)
                }
                _ => (n * 5) % count,
            };
            let level = if slot % 4 == 0 { 0.7 } else { 0.45 };
            self.hit(song.comp, at, slot, 1, notes[index], level);
        }
        if intro && i < 2 {
            return;
        }
        // The bass jumps the octave on every eighth.
        for slot in (0..16).step_by(2) {
            let root = chord_at(bar, slot).root_above(31);
            let high = slot % 4 == 2 && (song.groove != 2 || big);
            let note = if high { root + 12 } else { root };
            let level = if slot % 4 == 0 { 0.9 } else { 0.65 };
            self.hit(song.bass, at, slot, 2, note, level);
        }
        if intro {
            return;
        }
        if song.groove == 1 {
            for slot in [0, 4, 8, 12] {
                self.drum(I::BigKick, at, slot, 0.8);
            }
        } else {
            self.drum(I::BigKick, at, 0, 0.9);
            self.drum(I::BigKick, at, 8, 0.8);
            if i % 2 == 1 {
                self.drum(I::BigKick, at, 10, 0.6);
            }
        }
        for slot in [4, 12] {
            self.drum(I::GatedSnare, at, slot, 0.9);
        }
        for slot in (2..16).step_by(if big { 2 } else { 4 }) {
            self.drum(I::Hat, at, slot, 0.7);
        }
        if big && i == 0 {
            self.drum(I::Crash, at, 0, 0.7);
        }
        if i + 1 == part.bars.len() {
            self.tom_fill(at);
        }
    }

    /// Who has the melody over a part, how it goes, and whether a second
    /// instrument plays it too. None where there is no melody.
    fn voices(&self, part: &Part) -> Option<Voices> {
        let song = self.song;
        let solo = part.role == Role::Solo;
        let lead = if solo { song.answer } else { song.lead };
        if matches!(part.role, Role::Intro | Role::Break) {
            return None;
        }
        let found = match song.mood {
            Mood::Celtic => {
                let style = match song.groove {
                    REEL => &REEL_STYLE,
                    JIG => &JIG_STYLE,
                    _ => &AIR_STYLE,
                };
                match part.time / 2 {
                    0 => (style, song.lead, None),
                    1 => (style, song.answer, None),
                    _ => (style, song.lead, Some((song.answer, -12))),
                }
            }
            Mood::Reggae => (&REGGAE_STYLE, lead, None),
            Mood::Pop => {
                if part.letter == 1 {
                    let twice = (part.time > 1).then_some((song.answer, -12));
                    (&POP_CHORUS, song.lead, twice)
                } else {
                    (&POP_VERSE, song.answer, None)
                }
            }
            Mood::Rock => {
                if solo {
                    (&ROCK_SOLO, song.answer, None)
                } else {
                    (&ROCK_STYLE, song.lead, None)
                }
            }
            Mood::Techno => {
                if part.letter == 0 && part.time == 0 {
                    return None;
                }
                (&TECHNO_STYLE, lead, None)
            }
            _ => (&WAVE_STYLE, lead, None),
        };
        Some(found)
    }

    pub(super) fn style_melody(&mut self, from: u32, part: &Part) {
        let Some((style, by, second)) = self.voices(part) else {
            return;
        };
        let song = self.song;
        let key = Key::parse(song.key).unwrap_or(Key::C_MAJOR).as_chord();
        let solo = part.role == Role::Solo;
        // A section's melody comes from its own stream of chance, so it is
        // the same each time it comes round.
        let stream = song.seed * 97 + part.letter * 13 + u32::from(solo) * 7;
        let mut rng = Rng::new(stream);
        // Four ideas: a rhythm, where it starts and how it moves.
        let ideas: Vec<(Cell, i32, Vec<i32>)> = (0..4)
            .map(|_| {
                let cell = style.cells[rng.below(style.cells.len())];
                let start = rng.below(9) as i32 - 4;
                let steps = cell.iter().map(|_| *rng.pick(style.steps)).collect();
                (cell, start, steps)
            })
            .collect();
        // The second half sits a little higher.
        let middle = (style.low + style.high) / 2 + if part.letter == 1 { 3 } else { -1 };
        for (i, bar) in part.bars.iter().enumerate() {
            let at = from + i as u32;
            let (cell, start, steps) = &ideas[style.order[i % style.order.len()]];
            let mut notes: Vec<(u32, u32, i32)> = Vec::new();
            if i + 1 == part.bars.len() {
                // The phrase comes home.
                let chord = chord_at(bar, 0);
                let home = if part.letter == 1 {
                    chord.root_above(middle - 6)
                } else {
                    chord.tone_near(middle)
                };
                notes.push((0, self.slots * 5 / 8, home));
            } else {
                let opening = chord_at(bar, cell[0].0);
                let mut pitch = opening.tone_near(middle + start);
                for (n, (&(slot, length), &step)) in cell.iter().zip(steps).enumerate() {
                    let chord = chord_at(bar, slot);
                    if n > 0 {
                        let toward = if pitch + step * 2 > style.high {
                            -step.abs()
                        } else if pitch + step * 2 < style.low {
                            step.abs()
                        } else {
                            step
                        };
                        pitch = key.walk(pitch, toward);
                    }
                    // On the beat and on long notes, the tune agrees with
                    // the chord.
                    let beat = if self.slots == 12 && song.groove == JIG {
                        slot % 6 == 0
                    } else {
                        slot % 8 == 0
                    };
                    if beat || length >= 4 {
                        pitch = chord.tone_near(pitch);
                    }
                    notes.push((slot, length, pitch));
                }
            }
            for (slot, length, pitch) in notes {
                let level = if slot % 4 == 0 { 0.92 } else { 0.78 };
                self.hit(by, at, slot, length, pitch, level);
                if let Some((other, shift)) = second {
                    self.hit(other, at, slot, length, pitch + shift, level * 0.7);
                }
            }
        }
    }
}
