//! Chord names, and the notes that go with them.

/// A chord, as written in a tune: `Dm9`, `G13`, `Bbmaj7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    /// The pitch class of the root, 0 for C.
    pub root: u8,
    /// Semitones above the root that belong to the chord, lowest first.
    pub tones: &'static [u8],
    /// The notes a melody may pass through over it.
    pub scale: &'static [u8],
}

const MAJOR: &[u8] = &[0, 2, 4, 5, 7, 9, 11];
const LYDIAN: &[u8] = &[0, 2, 4, 6, 7, 9, 11];
const MIXOLYDIAN: &[u8] = &[0, 2, 4, 5, 7, 9, 10];
const DORIAN: &[u8] = &[0, 2, 3, 5, 7, 9, 10];
const PHRYGIAN_MAJOR: &[u8] = &[0, 1, 4, 5, 7, 8, 10];
const LOCRIAN: &[u8] = &[0, 1, 3, 5, 6, 8, 10];
const DIMINISHED: &[u8] = &[0, 2, 3, 5, 6, 8, 9, 11];

type Quality = (&'static str, &'static [u8], &'static [u8]);

const QUALITIES: [Quality; 18] = [
    ("", &[0, 4, 7], MAJOR),
    ("6", &[0, 4, 7, 9], MAJOR),
    ("add9", &[0, 4, 7, 14], MAJOR),
    ("maj7", &[0, 4, 7, 11], MAJOR),
    ("maj9", &[0, 4, 7, 11, 14], MAJOR),
    ("maj7#11", &[0, 4, 7, 11, 18], LYDIAN),
    ("7", &[0, 4, 7, 10], MIXOLYDIAN),
    ("9", &[0, 4, 7, 10, 14], MIXOLYDIAN),
    ("13", &[0, 4, 10, 14, 21], MIXOLYDIAN),
    ("7b9", &[0, 4, 7, 10, 13], PHRYGIAN_MAJOR),
    ("sus4", &[0, 5, 7], MIXOLYDIAN),
    ("7sus4", &[0, 5, 7, 10], MIXOLYDIAN),
    ("m", &[0, 3, 7], DORIAN),
    ("m6", &[0, 3, 7, 9], DORIAN),
    ("m7", &[0, 3, 7, 10], DORIAN),
    ("m9", &[0, 3, 7, 10, 14], DORIAN),
    ("m7b5", &[0, 3, 6, 10], LOCRIAN),
    ("dim7", &[0, 3, 6, 9], DIMINISHED),
];

impl Chord {
    pub fn parse(name: &str) -> Option<Self> {
        let mut chars = name.chars();
        let letter = match chars.next()? {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest = chars.as_str();
        let (root, rest) = if let Some(rest) = rest.strip_prefix('#') {
            ((letter + 1) % 12, rest)
        } else if let Some(rest) = rest.strip_prefix('b') {
            ((letter + 11) % 12, rest)
        } else {
            (letter, rest)
        };
        let &(_, tones, scale) = QUALITIES.iter().find(|q| q.0 == rest)?;
        Some(Self { root, tones, scale })
    }

    fn holds(self, set: &[u8], midi: i32) -> bool {
        let above = (midi - i32::from(self.root)).rem_euclid(12);
        set.iter().any(|&t| i32::from(t % 12) == above)
    }

    fn nearest(self, set: &[u8], midi: i32) -> i32 {
        [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6]
            .into_iter()
            .map(|step| midi + step)
            .find(|&m| self.holds(set, m))
            .unwrap_or(midi)
    }

    /// The note of the chord nearest to `midi`.
    pub fn tone_near(self, midi: i32) -> i32 {
        self.nearest(self.tones, midi)
    }

    /// The note of the chord's scale nearest to `midi`.
    pub fn scale_near(self, midi: i32) -> i32 {
        self.nearest(self.scale, midi)
    }

    /// A note some steps up or down the scale from `midi`.
    pub fn walk(self, midi: i32, steps: i32) -> i32 {
        let mut at = self.scale_near(midi);
        let way = steps.signum();
        for _ in 0..steps.abs() {
            at += way;
            while !self.holds(self.scale, at) {
                at += way;
            }
        }
        at
    }

    /// The root at or above `low`.
    pub fn root_above(self, low: i32) -> i32 {
        low + (i32::from(self.root) - low).rem_euclid(12)
    }

    /// Notes for an accompaniment around `middle`: the ones that give the
    /// chord its color, without the root, which the bass has.
    pub fn voicing(self, middle: i32) -> Vec<i32> {
        let mut upper: Vec<u8> = self.tones.iter().copied().filter(|&t| t != 0).collect();
        if upper.len() < 3 {
            upper.push(0);
        }
        let mut notes: Vec<i32> = upper
            .iter()
            .map(|&t| {
                let class = i32::from((self.root + t % 12) % 12);
                middle - 6 + (class - (middle - 6)).rem_euclid(12)
            })
            .collect();
        notes.sort_unstable();
        notes.dedup();
        notes
    }
}

/// The notes of a tune's key, as written: `A minor`, `D dorian`.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    root: u8,
    scale: &'static [u8],
}

const AEOLIAN: &[u8] = &[0, 2, 3, 5, 7, 8, 10];
const MINOR_FIVE: &[u8] = &[0, 3, 5, 7, 10];
const MAJOR_FIVE: &[u8] = &[0, 2, 4, 7, 9];

const SCALES: [(&str, &[u8]); 6] = [
    ("major", MAJOR),
    ("minor", AEOLIAN),
    ("dorian", DORIAN),
    ("mixolydian", MIXOLYDIAN),
    ("minor five", MINOR_FIVE),
    ("major five", MAJOR_FIVE),
];

impl Key {
    pub const C_MAJOR: Self = Self {
        root: 0,
        scale: MAJOR,
    };

    pub fn parse(text: &str) -> Option<Self> {
        let (root, scale) = text.split_once(' ')?;
        let root = Chord::parse(root)?.root;
        let &(_, scale) = SCALES.iter().find(|s| s.0 == scale)?;
        Some(Self { root, scale })
    }

    /// The key as a chord of all its notes, to walk along.
    pub fn as_chord(self) -> Chord {
        Chord {
            root: self.root,
            tones: self.scale,
            scale: self.scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_are_read() {
        let c = Chord::parse("Bbmaj7").unwrap();
        assert_eq!((c.root, c.tones), (10, &[0, 4, 7, 11][..]));
        assert_eq!(Chord::parse("F#m7b5").unwrap().root, 6);
        assert_eq!(Chord::parse("Cb").unwrap().root, 11);
        assert!(Chord::parse("H7").is_none());
        assert!(Chord::parse("Cwhat").is_none());
    }

    #[test]
    fn a_walk_stays_in_the_scale() {
        let d = Chord::parse("Dm7").unwrap();
        assert_eq!(d.walk(62, 2), 65);
        assert_eq!(d.walk(62, -1), 60);
        assert_eq!(d.tone_near(64), 65);
        assert!(d.voicing(62).iter().all(|&n| (56..68).contains(&n)));
    }
}
