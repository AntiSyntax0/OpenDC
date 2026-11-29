//! Making a tune's arrangement out of its chords: who plays what and when.

use crate::Mood;
use crate::dsp::Rng;
use crate::instruments::Instrument as I;
use crate::songs::Song;
use crate::theory::Chord;

mod classical;
mod styles;

/// A note to be played, with its times in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub(crate) at: f32,
    pub(crate) held: f32,
    pub(crate) midi: f32,
    pub(crate) level: f32,
    pub(crate) instrument: I,
}

/// A whole tune, in the order its notes start.
#[derive(Debug, PartialEq)]
pub struct Score {
    pub(crate) notes: Vec<Note>,
    pub seconds: f32,
    /// The length of a beat, which the echo keeps time with.
    pub(crate) beat: f32,
}

/// Sixteenths to a bar.
const SLOTS: u32 = 16;
/// Time after the last note for it and its echo to die away.
const TAIL: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Intro,
    /// The tune as written.
    Head,
    Solo,
    /// Only drums and bass.
    Break,
}

/// A bar's chords, each from the slot it starts at.
type Bar = Vec<(u32, Chord)>;

fn bars(text: &str) -> Vec<Bar> {
    bars_of(text, SLOTS)
}

fn bars_of(text: &str, slots: u32) -> Vec<Bar> {
    text.split('|')
        .map(|bar| {
            let names: Vec<&str> = bar.split_whitespace().collect();
            let share = slots / names.len().max(1) as u32;
            names
                .iter()
                .enumerate()
                .filter_map(|(i, name)| Some((i as u32 * share, Chord::parse(name)?)))
                .collect()
        })
        .collect()
}

fn chord_at(bar: &Bar, slot: u32) -> Chord {
    let found = bar.iter().rev().find(|c| c.0 <= slot);
    found.unwrap_or(&bar[0]).1
}

/// Where a section begins, and what is in it.
struct Part {
    bars: Vec<Bar>,
    /// The chord after the last bar.
    after: Chord,
    role: Role,
    /// 0 for the first section and 1 for the second.
    letter: u32,
    /// How many parts of this role and letter came before.
    time: u32,
}

fn form(song: &Song) -> Vec<Part> {
    if !matches!(song.mood, Mood::Jazz | Mood::Ambient | Mood::Funk) {
        return styles::form(song);
    }
    use Role::{Break, Head, Intro, Solo};
    let (a, b) = (bars(song.a), bars(song.b));
    let plan: &[(Role, u32)] = match song.mood {
        Mood::Jazz => &[
            (Intro, 0),
            (Head, 0),
            (Head, 0),
            (Head, 1),
            (Head, 0),
            (Solo, 0),
            (Solo, 0),
            (Solo, 1),
            (Head, 0),
        ],
        Mood::Ambient | Mood::Added => &[
            (Intro, 0),
            (Head, 0),
            (Head, 0),
            (Head, 1),
            (Head, 0),
            (Solo, 1),
            (Head, 0),
        ],
        // The other kinds have been seen to above.
        _ => &[
            (Intro, 0),
            (Head, 0),
            (Head, 0),
            (Head, 1),
            (Head, 0),
            (Break, 0),
            (Solo, 0),
            (Head, 1),
            (Head, 0),
        ],
    };
    let mut parts: Vec<Part> = Vec::new();
    for &(role, letter) in plan {
        let section = if letter == 0 { &a } else { &b };
        let chosen = match role {
            // The last half of the first section leads in.
            Intro => section[section.len() - 4..].to_vec(),
            Break => section[..4].to_vec(),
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

struct Writer<'a> {
    song: &'a Song,
    beat: f32,
    notes: Vec<Note>,
    rng: Rng,
    /// The bass note before, so that the line moves smoothly.
    bass_was: i32,
    /// Sixteenths to a bar.
    slots: u32,
}

impl<'a> Writer<'a> {
    fn new(song: &'a Song) -> Self {
        Self {
            song,
            beat: 60.0 / f32::from(song.bpm.max(1)),
            notes: Vec::new(),
            rng: Rng::new(song.seed),
            bass_was: 40,
            slots: styles::slots(song),
        }
    }

    /// When a slot of a bar sounds, with the lilt of the kind of music.
    fn time(&self, bar: u32, slot: u32) -> f32 {
        let sixteenth = bar * self.slots + slot;
        let beat = sixteenth / 4;
        let within = sixteenth % 4;
        let place = match self.song.mood {
            // Eighths swing, the second one late.
            Mood::Jazz => [0.0, 0.34, 0.64, 0.82][within as usize],
            // Sixteenths lean a little.
            Mood::Funk => [0.0, 0.27, 0.5, 0.77][within as usize],
            // The lazy sway of reggae, and a lighter lilt for the dances.
            Mood::Reggae => [0.0, 0.29, 0.5, 0.79][within as usize],
            Mood::Celtic => [0.0, 0.25, 0.53, 0.77][within as usize],
            _ => within as f32 / 4.0,
        };
        (beat as f32 + place) * self.beat
    }

    fn play(&mut self, instrument: I, at: f32, held: f32, midi: i32, level: f32) {
        // Nobody plays like a machine.
        let level = level * (0.9 + 0.2 * self.rng.unit());
        let late = if instrument.is_drum() {
            0.0
        } else {
            self.rng.unit() * 0.008
        };
        self.notes.push(Note {
            at: at + late,
            held,
            midi: midi as f32,
            level,
            instrument,
        });
    }

    /// A note from a slot of a bar, lasting some slots.
    fn hit(&mut self, instrument: I, bar: u32, slot: u32, length: u32, midi: i32, level: f32) {
        let from = self.time(bar, slot);
        let held = length as f32 * self.beat / 4.0 * 0.92;
        self.play(instrument, from, held, midi, level);
    }

    fn drum(&mut self, instrument: I, bar: u32, slot: u32, level: f32) {
        self.hit(instrument, bar, slot, 1, 60, level);
    }

    fn chord(&mut self, bar: u32, slot: u32, length: u32, chord: Chord, level: f32, by: I) {
        for note in chord.voicing(62) {
            self.hit(by, bar, slot, length, note, level);
        }
    }

    /// The root of a chord in the bass, close to the note before.
    fn bass_root(&mut self, chord: Chord) -> i32 {
        let low = chord.root_above(31);
        let high = low + 12;
        let near = if (high - self.bass_was).abs() < (low - self.bass_was).abs() && high <= 48 {
            high
        } else {
            low
        };
        self.bass_was = near;
        near
    }

    fn jazz_bar(&mut self, at: u32, part: &Part, i: usize) {
        let bar = &part.bars[i];
        let next = part.bars.get(i + 1).map_or(part.after, |b| b[0].1);
        let song = self.song;
        let walking = part.role == Role::Solo || part.letter == 1 || part.time > 0;
        if walking {
            for beat in 0..4 {
                let slot = beat * 4;
                let here = chord_at(bar, slot);
                let coming = if beat < 3 {
                    chord_at(bar, slot + 4)
                } else {
                    next
                };
                let note = if bar.iter().any(|c| c.0 == slot) {
                    self.bass_root(here)
                } else if coming != here {
                    // Into the next chord from a half step away.
                    let goal = coming.root_above(31);
                    let from = if self.rng.below(2) == 0 { 1 } else { -1 };
                    goal + from
                } else {
                    let step = if self.bass_was > 43 { -1 } else { 1 };
                    let leap = 1 + self.rng.below(2) as i32;
                    here.walk(self.bass_was, step * leap)
                };
                self.bass_was = note;
                self.hit(song.bass, at, slot, 4, note, 0.9);
            }
        } else {
            let here = chord_at(bar, 0);
            let root = self.bass_root(here);
            self.hit(song.bass, at, 0, 7, root, 0.95);
            let half = chord_at(bar, 8);
            let second = if half == here {
                here.tone_near(root + 7)
            } else {
                self.bass_root(half)
            };
            self.hit(song.bass, at, 8, 7, second, 0.8);
        }

        const COMPS: [&[(u32, u32)]; 5] = [
            &[(0, 3), (6, 2)],
            &[(2, 2), (10, 3)],
            &[(6, 2), (14, 2)],
            &[(0, 6), (10, 2)],
            &[(4, 2), (14, 3)],
        ];
        let pattern = *self.rng.pick(&COMPS[..]);
        let soft = if part.role == Role::Solo { 0.7 } else { 0.8 };
        for &(slot, length) in pattern {
            // The last push of a bar already belongs to the next one.
            let chord = if slot == 14 {
                next
            } else {
                chord_at(bar, slot)
            };
            self.chord(at, slot, length, chord, soft, song.comp);
        }

        let brushes = song.groove == 2;
        if brushes {
            for slot in [0, 4, 8, 12] {
                self.drum(I::Brush, at, slot, if slot % 8 == 4 { 0.9 } else { 0.5 });
            }
            self.drum(I::Brush, at, 14, 0.3);
        } else {
            for (slot, level) in [(0, 0.8), (4, 1.0), (6, 0.5), (8, 0.8), (12, 1.0), (14, 0.5)] {
                self.drum(I::Ride, at, slot, level);
            }
            if self.rng.below(3) == 0 {
                let slot = *self.rng.pick(&[6, 10, 14]);
                let which = if song.groove == 3 { I::Snare } else { I::Rim };
                self.drum(which, at, slot, 0.35);
            }
        }
        for slot in [4, 12] {
            self.drum(I::Hat, at, slot, 0.7);
        }
        self.drum(I::Kick, at, 0, 0.28);
        if i + 1 == part.bars.len() {
            for (slot, level) in [(10, 0.35), (12, 0.45), (14, 0.6)] {
                self.drum(if brushes { I::Brush } else { I::Snare }, at, slot, level);
            }
        }
    }

    fn ambient_bar(&mut self, at: u32, part: &Part, i: usize) {
        let bar = &part.bars[i];
        let song = self.song;
        let opening = part.role == Role::Intro && i < 2;
        for (n, &(slot, chord)) in bar.iter().enumerate() {
            let end = bar.get(n + 1).map_or(SLOTS, |c| c.0);
            let length = end - slot;
            self.chord(at, slot, length, chord, 0.9, I::Pad);
            self.hit(I::Strings, at, slot, length, chord.root_above(48), 0.7);
            if part.role != Role::Intro {
                let root = chord.root_above(31);
                self.hit(song.bass, at, slot, length, root, 0.75);
            }
        }
        if !opening {
            let step = if song.groove == 3 { 3 } else { 2 };
            let mut n = 0;
            let mut slot = 0;
            while slot < SLOTS {
                let chord = chord_at(bar, slot);
                let notes: Vec<i32> = chord
                    .voicing(66)
                    .into_iter()
                    .flat_map(|note| [note, note + 12])
                    .collect();
                let mut ordered = notes.clone();
                ordered.sort_unstable();
                let count = ordered.len();
                let index = match song.groove {
                    // Up, up and down, here and there, or in broken steps.
                    0 => n % count,
                    1 => {
                        let turn = n % (count * 2 - 2);
                        turn.min(count * 2 - 2 - turn)
                    }
                    2 => (n * 3) % count,
                    _ => self.rng.below(count),
                };
                if self.rng.below(8) != 0 {
                    let level = if slot % 8 == 0 { 0.55 } else { 0.38 };
                    self.hit(song.comp, at, slot, step, ordered[index], level);
                }
                n += 1;
                slot += step;
            }
        }
        if part.role == Role::Intro {
            return;
        }
        match song.groove {
            1 => {
                for slot in (2..SLOTS).step_by(4) {
                    self.drum(I::Shaker, at, slot, 0.7);
                }
            }
            2 => {
                self.drum(I::Kick, at, 0, 0.3);
                self.drum(I::Rim, at, 8, 0.35);
            }
            3 if at.is_multiple_of(4) => self.drum(I::Ride, at, 0, 0.5),
            _ => {}
        }
    }

    fn funk_bar(&mut self, at: u32, part: &Part, i: usize) {
        let bar = &part.bars[i];
        let song = self.song;
        let groove = usize::from(song.groove.min(2));
        // Drums alone for the first two bars.
        let bare = part.role == Role::Intro && i < 2;
        if !bare {
            // The slot, semitones above the root, and slots held.
            const LINES: [&[(u32, i32, u32)]; 3] = [
                &[
                    (0, 0, 2),
                    (3, 12, 1),
                    (6, 0, 1),
                    (8, 10, 2),
                    (11, 7, 1),
                    (14, 10, 2),
                ],
                &[
                    (0, 0, 3),
                    (4, 12, 1),
                    (7, 0, 1),
                    (10, 3, 2),
                    (12, 5, 2),
                    (14, 7, 1),
                ],
                &[
                    (0, 0, 1),
                    (2, 0, 1),
                    (3, 12, 1),
                    (6, 10, 2),
                    (8, 0, 2),
                    (13, 5, 1),
                    (14, 7, 2),
                ],
            ];
            for &(slot, above, length) in LINES[groove] {
                let chord = chord_at(bar, slot);
                let root = chord.root_above(31);
                let note = chord.scale_near(root + above);
                let level = if slot == 0 { 1.0 } else { 0.8 };
                self.hit(song.bass, at, slot, length, note, level);
            }
        }
        if !bare && part.role != Role::Break {
            const STABS: [&[u32]; 3] = [&[2, 5, 10, 13], &[3, 6, 11, 14], &[2, 7, 10, 15]];
            if song.comp == I::Organ {
                for &(slot, chord) in bar {
                    self.chord(at, slot, SLOTS - slot, chord, 0.5, song.comp);
                }
            } else {
                for &slot in STABS[groove] {
                    self.chord(at, slot, 1, chord_at(bar, slot), 0.7, song.comp);
                }
            }
            if part.letter == 1 && i % 2 == 1 {
                self.chord(at, 14, 2, chord_at(bar, 14), 0.55, I::Brass);
            }
        }
        const KICKS: [&[u32]; 3] = [&[0, 7, 10], &[0, 3, 8, 11], &[0, 6, 8, 14]];
        for &slot in KICKS[groove] {
            self.drum(I::Kick, at, slot, if slot == 0 { 1.0 } else { 0.75 });
        }
        for slot in [4, 12] {
            self.drum(I::Snare, at, slot, 0.95);
            if part.letter == 1 {
                self.drum(I::Clap, at, slot, 0.65);
            }
        }
        if self.rng.below(2) == 0 {
            let slot = *self.rng.pick(&[7, 9, 15]);
            self.drum(I::Snare, at, slot, 0.2);
        }
        let step = if groove == 1 { 1 } else { 2 };
        for slot in (0..SLOTS).step_by(step) {
            if slot == 14 && i % 2 == 1 {
                self.drum(I::OpenHat, at, slot, 0.8);
            } else {
                let level = if slot % 4 == 0 { 0.9 } else { 0.5 };
                self.drum(I::Hat, at, slot, level);
            }
        }
        if groove == 2 {
            for (slot, note) in [(3, 62), (10, 57), (11, 57)] {
                self.hit(I::Conga, at, slot, 1, note, 0.55);
            }
        }
        if i + 1 == part.bars.len() {
            for (slot, level) in [(13, 0.35), (14, 0.5), (15, 0.7)] {
                self.drum(I::Snare, at, slot, level);
            }
        }
    }

    /// The tune over a part, or a solo. A section's tune comes from its own
    /// stream of chance, so it is the same each time it comes round.
    fn melody(&mut self, from: u32, part: &Part) {
        /// Rhythms for a bar, as the slot and length of each note.
        type Cell = &'static [(u32, u32)];
        const JAZZ: [Cell; 5] = [
            &[(0, 4), (4, 2), (6, 2), (8, 6)],
            &[(2, 2), (4, 2), (6, 2), (8, 2), (10, 6)],
            &[(0, 6), (6, 2), (8, 8)],
            &[(2, 4), (6, 4), (10, 2), (12, 4)],
            &[(0, 2), (2, 2), (4, 4), (10, 2), (12, 4)],
        ];
        const JAZZ_SOLO: [Cell; 5] = [
            &[(0, 2), (2, 2), (4, 2), (6, 2), (8, 2), (10, 2), (12, 4)],
            &[(2, 2), (4, 2), (6, 2), (8, 2), (10, 2), (12, 2), (14, 2)],
            &[(0, 4), (6, 2), (8, 2), (10, 2), (12, 4)],
            &[(4, 2), (6, 2), (8, 2), (10, 6)],
            &[(0, 2), (2, 2), (4, 6), (12, 2), (14, 2)],
        ];
        const AMBIENT: [Cell; 5] = [
            &[(0, 14)],
            &[(0, 8), (8, 8)],
            &[(4, 12)],
            &[(0, 6), (6, 10)],
            &[(2, 6), (8, 4), (12, 4)],
        ];
        const FUNK: [Cell; 5] = [
            &[(0, 3), (3, 3), (6, 2), (10, 4)],
            &[(2, 2), (4, 1), (5, 3), (10, 2), (12, 4)],
            &[(0, 2), (3, 1), (4, 4), (11, 1), (12, 3)],
            &[(6, 2), (8, 3), (11, 3), (14, 2)],
            &[(0, 4), (7, 1), (8, 6)],
        ];
        let song = self.song;
        let solo = part.role == Role::Solo;
        let (cells, low, high): (&[Cell; 5], i32, i32) = match (song.mood, solo) {
            (Mood::Jazz, false) => (&JAZZ, 65, 82),
            (Mood::Jazz, true) => (&JAZZ_SOLO, 64, 85),
            (Mood::Funk, _) => (&FUNK, 64, 82),
            _ => (&AMBIENT, 69, 84),
        };
        let stream = song.seed * 97 + part.letter * 13 + u32::from(solo) * (7 + part.time);
        let mut rng = Rng::new(stream);
        // Four rhythms with a shape each, used as: a b a c a b d and an end.
        let motifs: Vec<(Cell, Vec<i32>)> = (0..4)
            .map(|_| {
                let cell = cells[rng.below(cells.len())];
                let steps = cell
                    .iter()
                    .map(|_| *rng.pick(&[-2, -1, -1, 1, 1, 2, 3, -3, 1, -1]))
                    .collect();
                (cell, steps)
            })
            .collect();
        const ORDER: [usize; 7] = [0, 1, 0, 2, 0, 1, 3];
        let by = if solo { song.answer } else { song.lead };
        let mut pitch = (low + high) / 2;
        for (i, bar) in part.bars.iter().enumerate() {
            let at = from + i as u32;
            if i + 1 == part.bars.len() {
                // The phrase comes to rest, and leaves room to breathe.
                let chord = chord_at(bar, 0);
                pitch = chord.tone_near(pitch);
                self.hit(by, at, 0, 10, pitch, 0.85);
                continue;
            }
            // The tune rests now and then, more so where it is calm.
            let rests = song.mood == Mood::Ambient && i % 4 == 2;
            if rests {
                continue;
            }
            let (cell, steps) = &motifs[ORDER[i % ORDER.len()]];
            for (&(slot, length), &step) in cell.iter().zip(steps) {
                let chord = chord_at(bar, slot);
                let toward = if pitch + step * 2 > high {
                    -step.abs()
                } else if pitch + step * 2 < low {
                    step.abs()
                } else {
                    step
                };
                pitch = chord.walk(pitch, toward);
                // On the beat and on long notes, the tune agrees with the
                // chord.
                if slot % 4 == 0 || length >= 6 {
                    pitch = chord.tone_near(pitch);
                }
                let level = if slot % 4 == 0 { 0.92 } else { 0.78 };
                self.hit(by, at, slot, length, pitch, level);
            }
        }
    }

    /// Two bars back at the top, then the home chord held.
    fn ending(&mut self, from: u32) -> f32 {
        let song = self.song;
        let home = bars(song.a)[0][0].1;
        let part = Part {
            bars: bars_of(song.a, self.slots)[..2].to_vec(),
            after: home,
            role: Role::Head,
            letter: 0,
            time: 1,
        };
        for i in 0..2 {
            self.backing(from + i as u32, &part, i);
        }
        let at = from + 2;
        let held = self.slots as f32 / 2.0 * self.beat;
        let start = self.time(at, 0);
        for note in home.voicing(62) {
            let by = if song.mood == Mood::Ambient {
                I::Pad
            } else {
                song.comp
            };
            self.play(by, start, held, note, 0.85);
        }
        let root = home.root_above(31);
        self.play(song.bass, start, held, root, 0.9);
        let top = home.tone_near(76);
        self.play(song.lead, start, held, top, 0.8);
        match song.mood {
            Mood::Rock | Mood::Pop | Mood::Synthwave | Mood::Techno => {
                self.drum(I::Kick, at, 0, 1.0);
                self.drum(I::Crash, at, 0, 0.8);
            }
            Mood::Reggae => self.drum(I::Rim, at, 0, 1.0),
            Mood::Jazz => self.drum(I::Ride, at, 0, 1.0),
            Mood::Funk => {
                self.drum(I::Kick, at, 0, 1.0);
                self.drum(I::OpenHat, at, 0, 1.0);
            }
            _ => {}
        }
        start + held
    }

    fn backing(&mut self, at: u32, part: &Part, i: usize) {
        match self.song.mood {
            Mood::Jazz => self.jazz_bar(at, part, i),
            Mood::Funk => self.funk_bar(at, part, i),
            Mood::Ambient | Mood::Added | Mood::Classical => self.ambient_bar(at, part, i),
            _ => self.style_bar(at, part, i),
        }
    }
}

/// The arrangement of a tune.
pub fn compose(song: &Song) -> Score {
    if let Some(piece) = song.piece {
        return classical::arrange(piece, song.seed);
    }
    let beat = 60.0 / f32::from(song.bpm);
    let styled = !matches!(song.mood, Mood::Jazz | Mood::Ambient | Mood::Funk);
    let mut writer = Writer::new(song);
    let mut at = 0;
    for part in form(song) {
        for i in 0..part.bars.len() {
            writer.backing(at + i as u32, &part, i);
        }
        if matches!(part.role, Role::Head | Role::Solo) {
            if styled {
                writer.style_melody(at, &part);
            } else {
                writer.melody(at, &part);
            }
        }
        at += part.bars.len() as u32;
    }
    let end = writer.ending(at);
    let mut notes = writer.notes;
    notes.sort_by(|a, b| a.at.total_cmp(&b.at));
    Score {
        notes,
        seconds: end + TAIL,
        beat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SONGS;
    use crate::theory::Key;

    /// The first eighteen tunes were liked as they were, so nothing done for
    /// the ones that came after may change a note of them.
    #[test]
    fn the_first_eighteen_tunes_sound_as_they_did() {
        const FIRST: [&str; 18] = [
            "First Rack Blues",
            "Cold Aisle Strut",
            "Uplink at Dawn",
            "Invoice Paid",
            "Night Shift Waltz in Four",
            "Patch Panel Shuffle",
            "Humming Halls",
            "Fiber Light",
            "Quiet Uptime",
            "Snow on the Chillers",
            "Overnight Backup",
            "Green Lights",
            "Load Test",
            "Breaker Panel Boogie",
            "Overclocked",
            "Same Day Delivery",
            "Redundant Pair",
            "Ship It Friday",
        ];
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for title in FIRST {
            let song = SONGS.iter().find(|s| s.title == title).unwrap();
            for n in &compose(song).notes {
                for value in [
                    n.at.to_bits(),
                    n.held.to_bits(),
                    n.midi.to_bits(),
                    n.level.to_bits(),
                    n.instrument as u32,
                ] {
                    hash = (hash ^ u64::from(value)).wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        assert_eq!(hash, 0x68b9_5dfb_887a_eb3f, "{hash:#x}");
    }

    #[test]
    fn every_chord_of_every_tune_is_read() {
        for song in SONGS.iter().filter(|s| s.piece.is_none()) {
            for text in [song.a, song.b] {
                let bars = bars_of(text, styles::slots(song));
                assert_eq!(bars.len(), 8, "{}", song.title);
                let written = text.split(['|', ' ']).filter(|s| !s.is_empty()).count();
                let read: usize = bars.iter().map(Vec::len).sum();
                assert_eq!(read, written, "{}: {text}", song.title);
            }
            let keyed = !matches!(song.mood, Mood::Jazz | Mood::Ambient | Mood::Funk);
            assert_eq!(Key::parse(song.key).is_some(), keyed, "{}", song.title);
        }
    }

    #[test]
    fn tunes_are_two_to_four_minutes_and_always_the_same() {
        let wrong: Vec<(&str, f32)> = SONGS
            .iter()
            .map(|s| (s.title, compose(s).seconds))
            .filter(|(_, seconds)| !(100.0..240.0).contains(seconds))
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
        for song in &SONGS {
            let score = compose(song);
            assert_eq!(score, compose(song), "{}", song.title);
            assert!(score.notes.is_sorted_by(|a, b| a.at <= b.at));
            let out = score
                .notes
                .iter()
                .find(|n| !(24.0..101.0).contains(&n.midi));
            assert_eq!(out, None, "{}", song.title);
        }
    }

    #[test]
    fn there_are_ten_of_each_kind_and_no_two_alike() {
        for mood in Mood::ALL {
            let wanted = if mood == Mood::Added { 0 } else { 10 };
            let found = SONGS.iter().filter(|s| s.mood == mood).count();
            assert_eq!(found, wanted, "{}", mood.name());
        }
        for (i, a) in SONGS.iter().enumerate() {
            for b in &SONGS[i + 1..] {
                assert_ne!(a.title, b.title);
                if a.piece.is_none() && b.piece.is_none() {
                    assert_ne!((a.a, a.b), (b.a, b.b), "{} and {}", a.title, b.title);
                }
                assert!(compose(a).notes != compose(b).notes);
            }
        }
    }
}
