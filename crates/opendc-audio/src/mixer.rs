//! The player: which track is on, and how it, the effects and the site's
//! sounds are put together. It knows nothing of sound devices.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use crate::ambience::Ambience;
use crate::compose::{Score, compose};
use crate::dsp::{Filter, Rng, soften};
use crate::files::{Step, Stream};
use crate::instruments::Voice;
use crate::sfx::{self, Sfx};
use crate::songs::SONGS;
use crate::{Ambient, Mood};

/// Seconds of quiet between one track and the next.
const GAP: f32 = 1.5;
/// Seconds over which a track that is skipped dies away.
const FADE: f32 = 0.25;
const MOST_VOICES: usize = 48;
/// The same effect is not begun twice closer together than this.
const EFFECT_APART: f32 = 0.06;
const MOST_EFFECTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// One of [`SONGS`].
    Song(usize),
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Known by this in the settings.
    pub key: String,
    pub title: String,
    pub mood: Mood,
    pub source: Source,
}

impl Track {
    /// The tracks that come with the game.
    pub fn built_in() -> Vec<Self> {
        SONGS
            .iter()
            .enumerate()
            .map(|(i, song)| Self {
                key: song.title.to_owned(),
                title: song.title.to_owned(),
                mood: song.mood,
                source: Source::Song(i),
            })
            .collect()
    }
}

/// What the jukebox is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub track: Option<usize>,
    pub paused: bool,
    /// Seconds into the track.
    pub elapsed: f32,
    /// Seconds it lasts, where that is known.
    pub length: Option<f32>,
}

/// A tune being played by the synthesizer.
struct Tune {
    score: Arc<Score>,
    next: usize,
    voices: Vec<Voice>,
    echo: Echo,
}

/// An echo that goes from side to side, in time with the tune.
struct Echo {
    left: Vec<f32>,
    right: Vec<f32>,
    at: usize,
    dull: [Filter; 2],
}

impl Echo {
    fn new(beat: f32, rate: f32) -> Self {
        let length = ((beat * 0.75 * rate) as usize).max(1);
        Self {
            left: vec![0.0; length],
            right: vec![0.0; length],
            at: 0,
            dull: [Filter::default(); 2],
        }
    }

    fn run(&mut self, send: [f32; 2], rate: f32) -> [f32; 2] {
        let out = [self.left[self.at], self.right[self.at]];
        let back = [
            self.dull[0].run(out[1] * 0.34, 3200.0, 1.4, rate).low,
            self.dull[1].run(out[0] * 0.34, 3200.0, 1.4, rate).low,
        ];
        self.left[self.at] = send[0] + back[0];
        self.right[self.at] = send[1] + back[1];
        self.at = (self.at + 1) % self.left.len();
        out
    }
}

impl Tune {
    fn new(score: Arc<Score>, rate: f32) -> Self {
        let echo = Echo::new(score.beat, rate);
        Self {
            score,
            next: 0,
            voices: Vec::with_capacity(MOST_VOICES),
            echo,
        }
    }

    fn sample(&mut self, time: f32, rate: f32) -> [f32; 2] {
        while let Some(note) = self.score.notes.get(self.next) {
            if note.at > time {
                break;
            }
            if self.voices.len() >= MOST_VOICES {
                self.voices.remove(0);
            }
            self.voices.push(Voice::new(
                note.instrument,
                note.midi,
                note.level,
                note.held,
                self.next as u32 + 1,
                rate,
            ));
            self.next += 1;
        }
        let mut dry = [0.0f32; 2];
        let mut send = [0.0f32; 2];
        self.voices.retain_mut(|voice| {
            let Some(value) = voice.sample() else {
                return false;
            };
            let seat = voice.instrument.seat();
            let value = value * voice.level * seat.level;
            let sides = [
                value * (1.0 - seat.pan).min(1.0),
                value * (1.0 + seat.pan).min(1.0),
            ];
            for side in 0..2 {
                dry[side] += sides[side];
                send[side] += sides[side] * seat.echo;
            }
            true
        });
        let wet = self.echo.run(send, rate);
        [soften(dry[0] + wet[0]), soften(dry[1] + wet[1])]
    }
}

enum Playing {
    Tune(Box<Tune>),
    File(Stream),
}

struct Deck {
    playing: Playing,
    /// Samples played.
    samples: u64,
}

struct Effect {
    samples: Arc<Vec<f32>>,
    at: usize,
    /// How loud this kind of effect is, from the mixer.
    gain: f32,
}

pub struct Mixer {
    rate: f32,
    tracks: Vec<Track>,
    /// Keys of the tracks that are left out.
    off: BTreeSet<String>,
    moods_off: BTreeSet<Mood>,
    shuffle: bool,
    paused: bool,
    current: Option<usize>,
    deck: Option<Deck>,
    /// The track that is dying away, and how much of it is left.
    leaving: Option<(Deck, f32)>,
    /// What was played before, for going back.
    history: Vec<usize>,
    /// Samples of quiet still to come.
    quiet: u64,
    rng: Rng,
    music: f32,
    effects: f32,
    /// How far the music is shut away behind a door, from 0 to 1, and how far
    /// it is heading.
    muffle: f32,
    muffle_goal: f32,
    /// What the muffling filter remembers, by side.
    low: [f32; 2],
    /// How loud each kind of effect is, from 0 to 1, by `Category`.
    mix: [f32; 5],
    banks: Vec<Arc<Vec<f32>>>,
    sounding: Vec<Effect>,
    /// When each effect was last begun, in samples.
    began: Vec<Option<u64>>,
    clock: u64,
    ambience: Ambience,
}

/// What a volume from 0 to 100 does to the samples. Quieter steps are finer,
/// as ears are.
fn gain(volume: u8) -> f32 {
    let part = f32::from(volume.min(100)) / 100.0;
    part * part.sqrt()
}

impl Mixer {
    /// `seed` stirs the shuffle.
    pub fn new(rate: f32, tracks: Vec<Track>, seed: u32) -> Self {
        let banks = Sfx::ALL
            .into_iter()
            .map(|e| Arc::new(sfx::render(e, rate)))
            .collect();
        Self {
            rate,
            tracks,
            off: BTreeSet::new(),
            moods_off: BTreeSet::new(),
            shuffle: true,
            paused: false,
            current: None,
            deck: None,
            leaving: None,
            history: Vec::new(),
            quiet: (rate * 0.5) as u64,
            rng: Rng::new(seed),
            music: 0.0,
            effects: 0.0,
            muffle: 0.0,
            muffle_goal: 0.0,
            low: [0.0; 2],
            mix: [1.0; 5],
            banks,
            sounding: Vec::with_capacity(MOST_EFFECTS),
            began: vec![None; Sfx::ALL.len()],
            clock: 0,
            ambience: Ambience::new(rate),
        }
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Shuts the music away behind a door, or opens it. The change is
    /// gradual.
    pub fn set_muffled(&mut self, muffled: bool) {
        self.muffle_goal = if muffled { 1.0 } else { 0.0 };
    }

    /// Volumes from 0 to 100.
    pub fn set_volumes(&mut self, music: u8, effects: u8) {
        self.music = gain(music);
        self.effects = gain(effects);
    }

    /// How loud each kind of effect is, as a percent, in the order of
    /// `Category`.
    pub fn set_mix(&mut self, percent: [u8; 5]) {
        self.mix = percent.map(|p| f32::from(p.min(100)) / 100.0);
    }

    /// What is left out, and whether tracks come in a shuffled order. A track
    /// that is playing and is now left out makes way for another.
    pub fn choose(&mut self, off: BTreeSet<String>, moods_off: BTreeSet<Mood>, shuffle: bool) {
        let before = self.current.is_some_and(|i| self.is_wanted(i));
        self.off = off;
        self.moods_off = moods_off;
        self.shuffle = shuffle;
        if before && !self.current.is_some_and(|i| self.is_wanted(i)) {
            self.skip();
        }
    }

    /// Whether a track comes round by itself.
    pub fn is_wanted(&self, track: usize) -> bool {
        self.tracks
            .get(track)
            .is_some_and(|t| !self.off.contains(&t.key) && !self.moods_off.contains(&t.mood))
    }

    fn following(&mut self) -> Option<usize> {
        let wanted: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| self.is_wanted(i))
            .collect();
        if wanted.is_empty() {
            return None;
        }
        if self.shuffle {
            // Not one of those just heard, while there are others.
            let recent = (wanted.len() / 2).max(1);
            // This one first, then back through what came before.
            let mut just = BTreeSet::new();
            let heard = self.history.iter().rev().copied();
            for i in self.current.into_iter().chain(heard) {
                if just.len() < recent && wanted.contains(&i) {
                    just.insert(i);
                }
            }
            let fresh: Vec<usize> = wanted
                .iter()
                .copied()
                .filter(|i| !just.contains(i))
                .collect();
            let from = if fresh.is_empty() { &wanted } else { &fresh };
            return Some(from[self.rng.below(from.len())]);
        }
        let after = self.current.map_or(0, |c| c + 1);
        let next = wanted.iter().copied().find(|&i| i >= after);
        next.or(wanted.first().copied())
    }

    fn put_on(&mut self, track: usize) {
        let Some(chosen) = self.tracks.get(track) else {
            return;
        };
        let playing = match &chosen.source {
            Source::Song(i) => {
                let Some(song) = SONGS.get(*i) else {
                    return;
                };
                Playing::Tune(Box::new(Tune::new(Arc::new(compose(song)), self.rate)))
            }
            Source::File(path) => Playing::File(Stream::open(path)),
        };
        if let Some(old) = self.deck.take() {
            self.leaving = Some((old, 1.0));
        }
        self.deck = Some(Deck {
            playing,
            samples: 0,
        });
        self.current = Some(track);
        self.quiet = 0;
    }

    fn remember(&mut self) {
        if let Some(current) = self.current {
            self.history.push(current);
            if self.history.len() > 64 {
                self.history.remove(0);
            }
        }
    }

    /// Plays a track now, whether or not it is one that comes round.
    pub fn play(&mut self, track: usize) {
        self.remember();
        self.paused = false;
        self.put_on(track);
    }

    pub fn skip(&mut self) {
        match self.following() {
            Some(next) => {
                self.remember();
                self.put_on(next);
            }
            None => {
                if let Some(old) = self.deck.take() {
                    self.leaving = Some((old, 1.0));
                }
                self.current = None;
            }
        }
    }

    /// Back to the track before, or to the start of this one.
    pub fn back(&mut self) {
        let begun = self
            .deck
            .as_ref()
            .is_some_and(|d| d.samples as f32 > self.rate * 4.0);
        let track = if begun {
            self.current
        } else {
            self.history.pop().or(self.current)
        };
        if let Some(track) = track {
            self.put_on(track);
        }
    }

    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn now(&self) -> Now {
        let deck = self.deck.as_ref();
        Now {
            track: self.current.filter(|_| deck.is_some()),
            paused: self.paused,
            elapsed: deck.map_or(0.0, |d| d.samples as f32 / self.rate),
            length: deck.and_then(|d| match &d.playing {
                Playing::Tune(tune) => Some(tune.score.seconds),
                Playing::File(_) => None,
            }),
        }
    }

    pub fn effect(&mut self, effect: Sfx) {
        let index = effect as usize;
        let apart = (self.rate * EFFECT_APART) as u64;
        if self.began[index].is_some_and(|then| self.clock - then < apart) || self.effects == 0.0 {
            return;
        }
        self.began[index] = Some(self.clock);
        if self.sounding.len() >= MOST_EFFECTS {
            self.sounding.remove(0);
        }
        self.sounding.push(Effect {
            samples: self.banks[index].clone(),
            at: 0,
            gain: self.mix[effect.category() as usize],
        });
    }

    pub fn ambient(&mut self, wanted: Ambient) {
        self.ambience.set(wanted);
    }

    /// One sample of a deck, or none once it is over.
    fn deck_sample(deck: &mut Deck, rate: f32) -> Option<[f32; 2]> {
        let time = deck.samples as f32 / rate;
        let out = match &mut deck.playing {
            Playing::Tune(tune) => {
                if time > tune.score.seconds {
                    return None;
                }
                tune.sample(time, rate)
            }
            Playing::File(stream) => match stream.next(rate) {
                Step::Sample(sample) => sample,
                Step::Waiting => return Some([0.0; 2]),
                Step::Over => return None,
            },
        };
        deck.samples += 1;
        Some(out)
    }

    fn music_sample(&mut self) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        if let Some((deck, left)) = &mut self.leaving {
            *left -= 1.0 / (FADE * self.rate);
            match Self::deck_sample(deck, self.rate) {
                Some(sample) if *left > 0.0 => {
                    out = [sample[0] * *left, sample[1] * *left];
                }
                _ => self.leaving = None,
            }
        }
        if self.paused {
            return out;
        }
        if let Some(deck) = &mut self.deck {
            match Self::deck_sample(deck, self.rate) {
                Some(sample) => return [out[0] + sample[0], out[1] + sample[1]],
                None => {
                    self.deck = None;
                    self.quiet = (GAP * self.rate) as u64;
                }
            }
        } else if self.quiet > 0 {
            self.quiet -= 1;
        } else {
            // Looked for only now and then, as there may be none wanted.
            self.skip();
            if self.deck.is_none() {
                self.quiet = (0.5 * self.rate) as u64;
            }
        }
        out
    }

    /// Fills a buffer of frames with `channels` samples each.
    /// The music as it sounds with the door shut: quieter, and without its
    /// high notes.
    fn muffled(&mut self, music: [f32; 2]) -> [f32; 2] {
        // About a third of a second to close or open it.
        let step = 1.0 / (0.35 * self.rate);
        if self.muffle < self.muffle_goal {
            self.muffle = (self.muffle + step).min(self.muffle_goal);
        } else if self.muffle > self.muffle_goal {
            self.muffle = (self.muffle - step).max(self.muffle_goal);
        }
        if self.muffle == 0.0 {
            self.low = music;
            return music;
        }
        // A one-pole filter, from open down to a few hundred hertz.
        let pass = 1.0 - self.muffle * 0.96;
        let level = 1.0 - self.muffle * 0.55;
        let mut out = [0.0; 2];
        for (i, sample) in music.into_iter().enumerate() {
            self.low[i] += (sample - self.low[i]) * pass;
            out[i] = self.low[i] * level;
        }
        out
    }

    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_mut(channels.max(1)) {
            self.clock += 1;
            // A turned down track still goes on, so that it is where it
            // should be when turned up.
            let music = self.music_sample();
            let music = self.muffled(music);
            let mut extra = self.ambience.sample() * self.mix[4];
            self.sounding.retain_mut(|effect| {
                let Some(&sample) = effect.samples.get(effect.at) else {
                    return false;
                };
                effect.at += 1;
                extra += sample * 0.6 * effect.gain;
                true
            });
            let side = |i: usize| soften(music[i] * self.music + extra * self.effects);
            let (left, right) = (side(0), side(1));
            if let [only] = frame {
                *only = (left + right) * 0.5;
                continue;
            }
            for (i, sample) in frame.iter_mut().enumerate() {
                *sample = match i {
                    0 => left,
                    1 => right,
                    _ => 0.0,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 8_000.0;

    fn mixer() -> Mixer {
        let mut mixer = Mixer::new(RATE, Track::built_in(), 7);
        mixer.set_volumes(40, 40);
        mixer
    }

    fn run(mixer: &mut Mixer, seconds: f32) -> Vec<f32> {
        let mut out = vec![0.0; (seconds * RATE) as usize * 2];
        mixer.fill(&mut out, 2);
        out
    }

    fn loudest(samples: &[f32]) -> f32 {
        assert!(samples.iter().all(|s| s.is_finite()));
        samples.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    #[test]
    fn it_starts_by_itself_and_goes_on_to_the_next() {
        let mut mixer = mixer();
        mixer.choose(BTreeSet::new(), BTreeSet::new(), false);
        assert_eq!(mixer.now().track, None);
        assert!(loudest(&run(&mut mixer, 6.0)) > 0.005);
        let now = mixer.now();
        assert_eq!(now.track, Some(0));
        run(&mut mixer, now.length.unwrap() + GAP);
        assert_eq!(mixer.now().track, Some(1));
        // Well into a track, back means to its start; again, the one before.
        mixer.back();
        assert_eq!(mixer.now().track, Some(1));
        assert_eq!(mixer.now().elapsed, 0.0);
        mixer.back();
        assert_eq!(mixer.now().track, Some(0));
    }

    #[test]
    fn only_what_is_wanted_comes_round() {
        let mut mixer = mixer();
        let moods = Mood::ALL.into_iter().filter(|&m| m != Mood::Ambient);
        let moods: BTreeSet<Mood> = moods.collect();
        let off = BTreeSet::from(["Humming Halls".to_owned()]);
        mixer.choose(off, moods, true);
        for _ in 0..40 {
            mixer.skip();
            let track = &mixer.tracks()[mixer.now().track.unwrap()];
            assert_eq!(track.mood, Mood::Ambient);
            assert_ne!(track.title, "Humming Halls");
        }
        mixer.choose(BTreeSet::new(), Mood::ALL.into_iter().collect(), true);
        assert_eq!(mixer.now().track, None);
        run(&mut mixer, 2.0);
        assert_eq!(mixer.now().track, None);
        // One asked for by name is played even so.
        mixer.play(3);
        assert_eq!(mixer.now().track, Some(3));
    }

    #[test]
    fn volumes_and_pause_are_heeded() {
        let mut mixer = mixer();
        mixer.set_volumes(0, 0);
        mixer.effect(Sfx::Trip);
        assert_eq!(loudest(&run(&mut mixer, 3.0)), 0.0);
        mixer.set_volumes(0, 60);
        mixer.effect(Sfx::Trip);
        assert!(loudest(&run(&mut mixer, 0.3)) > 0.05);
        mixer.set_volumes(60, 0);
        mixer.pause(true);
        run(&mut mixer, 1.0);
        assert_eq!(loudest(&run(&mut mixer, 1.0)), 0.0);
    }

    #[test]
    fn the_site_is_heard_only_while_something_makes_a_sound() {
        let mut mixer = mixer();
        mixer.set_volumes(0, 60);
        mixer.ambient(Ambient {
            generator: 1.0,
            fans: 1.0,
            engines: 1.0,
            work: 1.0,
        });
        assert!(loudest(&run(&mut mixer, 2.0)) > 0.05);
        mixer.ambient(Ambient::default());
        run(&mut mixer, 2.0);
        assert_eq!(loudest(&run(&mut mixer, 0.5)), 0.0);
    }

    #[test]
    fn a_file_is_played_and_a_broken_one_is_passed_over() {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
        let track = |name: &str| Track {
            key: name.to_owned(),
            title: name.to_owned(),
            mood: Mood::Added,
            source: Source::File(folder.join(name)),
        };
        let mut mixer = Mixer::new(RATE, vec![track("none.ogg"), track("beep.ogg")], 1);
        mixer.set_volumes(100, 0);
        mixer.choose(BTreeSet::new(), BTreeSet::new(), false);
        let mut heard = 0.0f32;
        // The reading thread needs real time as well as played time.
        for _ in 0..200 {
            heard = heard.max(loudest(&run(&mut mixer, 0.1)));
            if heard > 0.1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(heard > 0.1, "{heard}");
    }
}
