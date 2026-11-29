//! Playing the classical pieces. Their melodies are written out note by note,
//! in [`crate::pieces`], and only what goes under them is made here.

use super::{Note, Score, TAIL, Writer, bars_of, chord_at};
use crate::pieces::{Backing, Pass, Piece};
use crate::songs::Song;
use crate::theory::Chord;

/// A note of a written line: where it starts and how long it lasts, in
/// sixteenths from the start of the line, and what sounds. None is a rest.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Written {
    pub(crate) from: i32,
    pub(crate) length: u32,
    pub(crate) notes: Vec<i32>,
}

/// A note such as `F#5`, where `C4` is middle C.
fn pitch(name: &str) -> Option<i32> {
    let octave = name.chars().last()?.to_digit(10)?;
    let letters = &name[..name.len() - 1];
    let class = i32::from(Chord::parse(letters)?.root);
    Some((octave as i32 + 1) * 12 + class)
}

/// A written line. Each word is a note, notes sounding together joined by
/// `+`, a rest `r` or a tie `-`, then `:` and its length. A `|` ends a bar.
/// Anything before a `/` is a pickup, which sounds ahead of the first bar.
/// Gives the notes and the length of each bar, or none if it cannot be read.
pub(crate) fn read(text: &str) -> Option<(Vec<Written>, Vec<u32>)> {
    let (pickup, body) = text.split_once('/').unwrap_or(("", text));
    let mut line: Vec<Written> = Vec::new();
    let mut at = 0;
    let add = |line: &mut Vec<Written>, at: &mut i32, word: &str| -> Option<u32> {
        let (what, length) = word.split_once(':')?;
        let length: u32 = length.parse().ok()?;
        match what {
            "-" => line.last_mut()?.length += length,
            _ => {
                let notes = if what == "r" {
                    Vec::new()
                } else {
                    what.split('+').map(pitch).collect::<Option<_>>()?
                };
                line.push(Written {
                    from: *at,
                    length,
                    notes,
                });
            }
        }
        *at += length as i32;
        Some(length)
    };
    for word in pickup.split_whitespace() {
        add(&mut line, &mut at, word)?;
    }
    for note in &mut line {
        note.from -= at;
    }
    at = 0;
    let mut bars = Vec::new();
    for bar in body.split('|') {
        let mut length = 0;
        for word in bar.split_whitespace() {
            length += add(&mut line, &mut at, word)?;
        }
        bars.push(length);
    }
    Some((line, bars))
}

/// What goes under the melody for one bar.
fn back(writer: &mut Writer<'_>, pass: &Pass, bars: &[Vec<(u32, Chord)>], at: u32) {
    let slots = writer.slots;
    let bar = &bars[at as usize % bars.len()];
    let beats = slots / 4;
    for &(backing, by, level) in pass.backing {
        match backing {
            Backing::Pads => {
                for (n, &(slot, chord)) in bar.iter().enumerate() {
                    let end = bar.get(n + 1).map_or(slots, |c| c.0);
                    writer.chord(at, slot, end - slot, chord, level, by);
                }
            }
            Backing::Bass => {
                for (n, &(slot, chord)) in bar.iter().enumerate() {
                    let end = bar.get(n + 1).map_or(slots, |c| c.0);
                    let root = chord.root_above(36);
                    writer.hit(by, at, slot, end - slot, root, level);
                }
            }
            // The root, then its fifth, a beat each.
            Backing::Pizzicato => {
                for beat in 0..beats {
                    let slot = beat * 4;
                    let root = chord_at(bar, slot).root_above(35);
                    let note = if beat % 2 == 0 { root } else { root + 7 };
                    writer.hit(by, at, slot, 2, note, level);
                }
            }
            // Chords on the beats after the first.
            Backing::Waltz => {
                for beat in 1..beats {
                    let slot = beat * 4;
                    writer.chord(at, slot, 3, chord_at(bar, slot), level, by);
                }
            }
            // One chord on the second beat, let ring.
            Backing::Sway => {
                writer.chord(at, 4, slots - 4, chord_at(bar, 4), level, by);
            }
            Backing::Beats => {
                for beat in 0..beats {
                    let slot = beat * 4;
                    writer.chord(at, slot, 2, chord_at(bar, slot), level, by);
                }
            }
            // Broken chords in eighths.
            Backing::Rolling => {
                for step in 0..slots / 2 {
                    let slot = step * 2;
                    let chord = chord_at(bar, slot);
                    let low = chord.root_above(48);
                    let mut notes = vec![low];
                    notes.extend(chord.voicing(62));
                    let turn = notes.len() * 2 - 2;
                    let place = step as usize % turn;
                    let note = notes[place.min(turn - place)];
                    writer.hit(by, at, slot, 2, note, level);
                }
            }
            Backing::Drum => {
                let root = chord_at(bar, 0).root_above(36);
                writer.hit(by, at, 0, 4, root, level);
            }
        }
    }
}

/// The whole of a piece.
pub(super) fn arrange(piece: &'static Piece, seed: u32) -> Score {
    // The writer wants a song, for the swing of its kind, which these have
    // none of, and for its stream of chance.
    let plain = Song {
        seed,
        ..Song::of(piece)
    };
    let mut writer = Writer::new(&plain);
    writer.slots = piece.bar;
    let mut seconds = 0.0;
    let mut notes: Vec<Note> = Vec::new();
    for (n, pass) in piece.passes.iter().enumerate() {
        writer.beat = 60.0 / f32::from(pass.bpm);
        let sixteenth = writer.beat / 4.0;
        let chords = bars_of(pass.chords, piece.bar);
        // Room before the first bar for what leads into it.
        if n == 0 {
            seconds += piece.bar as f32 * sixteenth;
        }
        for at in 0..chords.len() as u32 {
            back(&mut writer, pass, &chords, at);
        }
        for &(text, by, shift, level) in pass.lines {
            let Some((line, _)) = read(text) else {
                continue;
            };
            for written in line {
                let from = written.from as f32 * sixteenth;
                let held = written.length as f32 * sixteenth * 0.94;
                let strong = written.from.rem_euclid(piece.bar as i32) == 0;
                let level = if strong { level } else { level * 0.86 };
                for &note in &written.notes {
                    writer.play(by, from, held, note + shift, level);
                }
            }
        }
        for mut note in writer.notes.drain(..) {
            note.at += seconds;
            notes.push(note);
        }
        seconds += (chords.len() as u32 * piece.bar) as f32 * sixteenth;
    }
    // The last chord, held.
    let (name, held_by, top_by) = piece.ending;
    writer.beat = 60.0 / f32::from(piece.passes[piece.passes.len() - 1].bpm);
    if let Some(chord) = Chord::parse(name) {
        let held = 5.0 * writer.beat;
        for note in chord.voicing(62) {
            writer.play(held_by, 0.0, held, note, 0.8);
        }
        writer.play(held_by, 0.0, held, chord.root_above(36), 0.85);
        writer.play(top_by, 0.0, held, chord.root_above(70), 0.8);
        for mut note in writer.notes.drain(..) {
            note.at += seconds;
            notes.push(note);
        }
        seconds += held;
    }
    for note in &mut notes {
        note.level *= piece.loud;
    }
    notes.sort_by(|a, b| a.at.total_cmp(&b.at));
    Score {
        notes,
        seconds: seconds + TAIL,
        beat: 60.0 / f32::from(piece.passes[0].bpm),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SONGS;

    /// A wrong length would put everything after it out of step.
    #[test]
    fn every_written_bar_is_as_long_as_its_time_says() {
        let mut pieces = 0;
        for piece in SONGS.iter().filter_map(|s| s.piece) {
            pieces += 1;
            for (n, pass) in piece.passes.iter().enumerate() {
                let chords = bars_of(pass.chords, piece.bar);
                let written = pass.chords.split(['|', ' ']).filter(|s| !s.is_empty());
                let read_chords: usize = chords.iter().map(Vec::len).sum();
                assert_eq!(written.count(), read_chords, "{} pass {n}", piece.title);
                for &(text, ..) in pass.lines {
                    let (_, bars) = read(text).unwrap_or_else(|| panic!("{text}"));
                    assert_eq!(
                        bars,
                        vec![piece.bar; chords.len()],
                        "{} pass {n}: {text}",
                        piece.title
                    );
                }
            }
            assert!(Chord::parse(piece.ending.0).is_some(), "{}", piece.title);
        }
        assert_eq!(pieces, 10);
    }

    #[test]
    fn notes_ties_and_pickups_are_read() {
        let (line, bars) = read("E5:2 / C4+E4:6 -:2 | r:4 F#5:4").unwrap();
        assert_eq!(bars, [8, 8]);
        assert_eq!((line[0].from, &line[0].notes[..]), (-2, &[76][..]));
        assert_eq!((line[1].length, &line[1].notes[..]), (8, &[60, 64][..]));
        assert!(line[2].notes.is_empty());
        assert_eq!((line[3].from, &line[3].notes[..]), (12, &[78][..]));
        assert!(read("H4:2").is_none());
    }
}
