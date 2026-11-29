//! The effects, made the 8-bit way: square and triangle waves and noise,
//! loudness in sixteen steps, and everything rounded to 256 levels at a low
//! sample rate.

use crate::dsp::Rng;

/// The rate the old sound chip of the effects runs at.
const CHIP_RATE: f32 = 22_050.0;

/// Which switch of the settings an effect hangs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Interface,
    Building,
    Alerts,
    /// Tickets coming in, and work and clients on offer.
    Requests,
    /// The sounds of the site itself, which go on for as long as their cause.
    World,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sfx {
    Click,
    Open,
    Close,
    Refused,
    Place,
    Remove,
    Plug,
    Buy,
    Money,
    Done,
    PowerFail,
    PowerBack,
    Trip,
    Failure,
    Warning,
    Ticket,
    Offer,
}

#[derive(Clone, Copy)]
enum Wave {
    /// A pulse, with the share of the time it is high.
    Pulse(f32),
    Triangle,
    /// Noise that changes at the pitch given.
    Noise,
}

/// One tone: when it starts and how long it lasts in seconds, the pitch it
/// goes from and to, and how loud it starts and ends, out of 15.
struct Tone(f32, f32, Wave, f32, f32, u8, u8);

impl Sfx {
    pub const ALL: [Self; 17] = [
        Self::Click,
        Self::Open,
        Self::Close,
        Self::Refused,
        Self::Place,
        Self::Remove,
        Self::Plug,
        Self::Buy,
        Self::Money,
        Self::Done,
        Self::PowerFail,
        Self::PowerBack,
        Self::Trip,
        Self::Failure,
        Self::Warning,
        Self::Ticket,
        Self::Offer,
    ];

    pub fn category(self) -> Category {
        match self {
            Self::Click | Self::Open | Self::Close | Self::Refused => Category::Interface,
            Self::Place | Self::Remove | Self::Plug | Self::Buy | Self::Money | Self::Done => {
                Category::Building
            }
            Self::PowerFail | Self::PowerBack | Self::Trip | Self::Failure | Self::Warning => {
                Category::Alerts
            }
            Self::Ticket | Self::Offer => Category::Requests,
        }
    }

    fn tones(self) -> &'static [Tone] {
        use Wave::{Noise, Pulse, Triangle};
        const HALF: Wave = Pulse(0.5);
        const THIN: Wave = Pulse(0.125);
        const QUARTER: Wave = Pulse(0.25);
        match self {
            Self::Click => &[Tone(0.0, 0.025, QUARTER, 1320.0, 1320.0, 9, 3)],
            Self::Open => &[
                Tone(0.0, 0.035, QUARTER, 520.0, 520.0, 8, 6),
                Tone(0.035, 0.05, QUARTER, 780.0, 780.0, 8, 2),
            ],
            Self::Close => &[
                Tone(0.0, 0.035, QUARTER, 780.0, 780.0, 8, 6),
                Tone(0.035, 0.05, QUARTER, 520.0, 520.0, 8, 2),
            ],
            Self::Refused => &[
                Tone(0.0, 0.09, HALF, 196.0, 196.0, 9, 9),
                Tone(0.11, 0.14, HALF, 147.0, 147.0, 9, 4),
            ],
            Self::Place => &[
                Tone(0.0, 0.05, Noise, 2400.0, 900.0, 10, 2),
                Tone(0.0, 0.11, Triangle, 220.0, 70.0, 15, 4),
            ],
            Self::Remove => &[
                Tone(0.0, 0.16, Noise, 600.0, 3200.0, 7, 1),
                Tone(0.0, 0.16, Triangle, 110.0, 330.0, 11, 2),
            ],
            Self::Plug => &[
                Tone(0.0, 0.018, Noise, 8000.0, 8000.0, 11, 3),
                Tone(0.045, 0.03, Noise, 5000.0, 5000.0, 13, 2),
                Tone(0.045, 0.04, THIN, 1900.0, 1900.0, 6, 1),
            ],
            Self::Buy => &[
                Tone(0.0, 0.06, QUARTER, 988.0, 988.0, 9, 8),
                Tone(0.06, 0.22, QUARTER, 1319.0, 1319.0, 9, 1),
            ],
            Self::Money => &[
                Tone(0.0, 0.05, THIN, 1568.0, 1568.0, 8, 6),
                Tone(0.05, 0.05, THIN, 2093.0, 2093.0, 8, 5),
                Tone(0.10, 0.18, THIN, 3136.0, 3136.0, 7, 1),
            ],
            Self::Done => &[
                Tone(0.0, 0.08, HALF, 523.0, 523.0, 7, 6),
                Tone(0.08, 0.08, HALF, 659.0, 659.0, 7, 6),
                Tone(0.16, 0.18, HALF, 784.0, 784.0, 7, 1),
            ],
            Self::PowerFail => &[
                Tone(0.0, 0.75, HALF, 440.0, 55.0, 11, 5),
                Tone(0.0, 0.5, Noise, 1200.0, 100.0, 7, 1),
                Tone(0.75, 0.2, Triangle, 55.0, 40.0, 13, 2),
            ],
            Self::PowerBack => &[
                Tone(0.0, 0.45, HALF, 82.0, 523.0, 6, 9),
                Tone(0.45, 0.2, QUARTER, 784.0, 784.0, 9, 2),
            ],
            Self::Trip => &[
                Tone(0.0, 0.03, Noise, 11000.0, 11000.0, 15, 8),
                Tone(0.03, 0.22, Triangle, 150.0, 45.0, 15, 2),
            ],
            Self::Failure => &[
                Tone(0.0, 0.12, QUARTER, 880.0, 880.0, 11, 10),
                Tone(0.14, 0.12, QUARTER, 622.0, 622.0, 11, 10),
                Tone(0.28, 0.24, QUARTER, 440.0, 440.0, 11, 2),
            ],
            Self::Warning => &[
                Tone(0.0, 0.09, HALF, 740.0, 740.0, 9, 9),
                Tone(0.13, 0.12, HALF, 740.0, 740.0, 9, 2),
            ],
            Self::Ticket => &[
                Tone(0.0, 0.07, THIN, 1175.0, 1175.0, 9, 7),
                Tone(0.08, 0.14, THIN, 1480.0, 1480.0, 9, 1),
            ],
            Self::Offer => &[
                Tone(0.0, 0.07, QUARTER, 659.0, 659.0, 8, 7),
                Tone(0.07, 0.07, QUARTER, 880.0, 880.0, 8, 7),
                Tone(0.14, 0.07, QUARTER, 1109.0, 1109.0, 8, 7),
                Tone(0.21, 0.22, QUARTER, 1319.0, 1319.0, 9, 1),
            ],
        }
    }
}

/// An effect as samples at `rate`, from -1 to 1.
pub fn render(effect: Sfx, rate: f32) -> Vec<f32> {
    let tones = effect.tones();
    let length = tones.iter().map(|t| t.0 + t.1).fold(0.0, f32::max);
    let steps = (length * CHIP_RATE) as usize;
    let mut chip = vec![0.0f32; steps];
    for &Tone(start, length, wave, from, to, loud, soft) in tones {
        let mut rng = Rng::new(effect as u32 + 5);
        let mut phase = 0.0f32;
        let mut hiss = 1.0;
        let first = (start * CHIP_RATE) as usize;
        let count = (length * CHIP_RATE) as usize;
        for n in 0..count {
            let along = n as f32 / count as f32;
            let pitch = from + (to - from) * along;
            let before = phase;
            phase = (phase + pitch / CHIP_RATE).fract();
            let value = match wave {
                Wave::Pulse(width) => {
                    if phase < width {
                        1.0
                    } else {
                        -1.0
                    }
                }
                // In sixteen steps, as the old chips made it.
                Wave::Triangle => ((4.0 * (phase - 0.5).abs() - 1.0) * 7.5).round() / 7.5,
                Wave::Noise => {
                    if phase < before {
                        hiss = if rng.next_u32() & 0x100 == 0 {
                            1.0
                        } else {
                            -1.0
                        };
                    }
                    hiss
                }
            };
            let level = (f32::from(loud) + (f32::from(soft) - f32::from(loud)) * along).round();
            // A blip of fading at each end stops clicks.
            let edge = (n.min(count - n) as f32 / 40.0).min(1.0);
            if let Some(out) = chip.get_mut(first + n) {
                *out += value * level / 15.0 * edge * 0.5;
            }
        }
    }
    let total = (length * rate) as usize;
    (0..total)
        .map(|i| {
            let at = (i as f32 / rate * CHIP_RATE) as usize;
            let value = chip.get(at).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
            (value * 127.0).round() / 127.0
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_is_short_and_heard() {
        for effect in Sfx::ALL {
            let samples = render(effect, 48_000.0);
            let seconds = samples.len() as f32 / 48_000.0;
            assert!((0.02..1.2).contains(&seconds), "{effect:?}: {seconds}");
            let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!((0.15..=1.0).contains(&peak), "{effect:?}: {peak}");
        }
    }
}
