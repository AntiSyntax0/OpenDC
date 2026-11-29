//! The instruments. Each note is a voice that makes one sample at a time,
//! mostly from two sine waves, one bending the other, as the sound chips of
//! the 16-bit years did.

use crate::dsp::{Filter, Rng, pulse, saw, sine, soften};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Instrument {
    ElectricPiano,
    Vibes,
    Clarinet,
    Brass,
    Flute,
    Organ,
    UprightBass,
    SlapBass,
    SubBass,
    Pad,
    Strings,
    Bell,
    Pluck,
    SynthLead,
    SquareLead,
    Clav,
    Kick,
    Snare,
    Brush,
    Rim,
    Hat,
    OpenHat,
    Ride,
    Shaker,
    Clap,
    Conga,
    Piano,
    Harpsichord,
    Violin,
    Cello,
    Oboe,
    Horn,
    Pizzicato,
    Timpani,
    TinWhistle,
    Fiddle,
    Accordion,
    Drone,
    Guitar,
    Skank,
    ElectricBass,
    RockGuitar,
    LeadGuitar,
    SawLead,
    SawBass,
    AcidBass,
    Stab,
    Arp,
    Bodhran,
    Crash,
    Tom,
    BigKick,
    GatedSnare,
}

/// How an instrument sits in the mix.
pub struct Seat {
    pub level: f32,
    /// -1 is left and 1 is right.
    pub pan: f32,
    pub echo: f32,
}

/// Rise, fall, held level and dying away, in seconds but for the level.
struct Shape(f32, f32, f32, f32);

impl Instrument {
    pub fn seat(self) -> Seat {
        use Instrument as I;
        let (level, pan, echo) = match self {
            I::ElectricPiano => (0.13, -0.25, 0.20),
            I::Vibes => (0.24, 0.20, 0.30),
            I::Clarinet => (0.17, 0.12, 0.22),
            I::Brass => (0.13, 0.30, 0.18),
            I::Flute => (0.20, 0.10, 0.40),
            I::Organ => (0.10, -0.30, 0.15),
            I::UprightBass => (0.40, 0.0, 0.0),
            I::SlapBass => (0.28, 0.0, 0.03),
            I::SubBass => (0.28, 0.0, 0.0),
            I::Pad => (0.065, -0.10, 0.30),
            I::Strings => (0.055, 0.15, 0.30),
            I::Bell => (0.12, 0.35, 0.55),
            I::Pluck => (0.20, -0.35, 0.45),
            I::SynthLead => (0.13, 0.08, 0.28),
            I::SquareLead => (0.10, -0.08, 0.28),
            I::Clav => (0.11, 0.35, 0.10),
            I::Kick => (0.52, 0.0, 0.0),
            I::Snare => (0.24, 0.05, 0.08),
            I::Brush => (0.13, 0.10, 0.10),
            I::Rim => (0.14, 0.20, 0.20),
            I::Hat => (0.075, 0.25, 0.0),
            I::OpenHat => (0.065, 0.25, 0.04),
            I::Ride => (0.060, 0.30, 0.06),
            I::Shaker => (0.055, -0.40, 0.10),
            I::Clap => (0.17, -0.10, 0.15),
            I::Conga => (0.16, -0.30, 0.12),
            I::Piano => (0.17, -0.08, 0.18),
            I::Harpsichord => (0.10, -0.20, 0.14),
            I::Violin => (0.13, 0.22, 0.28),
            I::Cello => (0.17, -0.20, 0.22),
            I::Oboe => (0.12, 0.10, 0.28),
            I::Horn => (0.15, -0.25, 0.30),
            I::Pizzicato => (0.24, -0.15, 0.18),
            I::Timpani => (0.34, 0.15, 0.20),
            I::TinWhistle => (0.13, 0.18, 0.30),
            I::Fiddle => (0.13, -0.18, 0.22),
            I::Accordion => (0.075, 0.28, 0.15),
            I::Drone => (0.055, 0.0, 0.20),
            I::Guitar => (0.15, -0.35, 0.14),
            I::Skank => (0.12, 0.32, 0.20),
            I::ElectricBass => (0.30, 0.0, 0.0),
            I::RockGuitar => (0.085, -0.35, 0.08),
            I::LeadGuitar => (0.11, 0.18, 0.28),
            I::SawLead => (0.11, 0.05, 0.34),
            I::SawBass => (0.22, 0.0, 0.02),
            I::AcidBass => (0.17, 0.0, 0.14),
            I::Stab => (0.085, -0.20, 0.40),
            I::Arp => (0.085, 0.30, 0.38),
            I::Bodhran => (0.30, -0.05, 0.08),
            I::Crash => (0.085, -0.20, 0.18),
            I::Tom => (0.26, 0.10, 0.12),
            I::BigKick => (0.55, 0.0, 0.0),
            I::GatedSnare => (0.25, 0.0, 0.10),
        };
        Seat { level, pan, echo }
    }

    pub fn is_drum(self) -> bool {
        use Instrument as I;
        matches!(
            self,
            I::Kick
                | I::Snare
                | I::Brush
                | I::Rim
                | I::Hat
                | I::OpenHat
                | I::Ride
                | I::Shaker
                | I::Clap
                | I::Conga
                | I::Bodhran
                | I::Crash
                | I::Tom
                | I::BigKick
                | I::GatedSnare
        )
    }

    fn shape(self) -> Shape {
        use Instrument as I;
        match self {
            I::ElectricPiano => Shape(0.004, 1.4, 0.15, 0.18),
            I::Vibes => Shape(0.002, 1.8, 0.0, 0.35),
            I::Clarinet => Shape(0.035, 0.15, 0.85, 0.07),
            I::Brass => Shape(0.045, 0.20, 0.75, 0.09),
            I::Flute => Shape(0.09, 0.20, 0.80, 0.20),
            I::Organ => Shape(0.008, 0.10, 0.90, 0.05),
            I::UprightBass => Shape(0.006, 0.70, 0.25, 0.08),
            I::SlapBass => Shape(0.002, 0.45, 0.30, 0.05),
            I::SubBass => Shape(0.05, 0.40, 0.80, 0.35),
            I::Pad => Shape(0.90, 1.0, 0.80, 1.40),
            I::Strings => Shape(0.45, 0.6, 0.80, 0.80),
            I::Bell => Shape(0.002, 2.2, 0.0, 1.0),
            I::Pluck => Shape(0.001, 2.0, 0.0, 0.40),
            I::SynthLead => Shape(0.012, 0.25, 0.65, 0.10),
            I::SquareLead => Shape(0.006, 0.20, 0.60, 0.08),
            I::Clav => Shape(0.001, 0.22, 0.10, 0.04),
            I::Kick => Shape(0.001, 0.22, 0.0, 0.05),
            I::Snare => Shape(0.001, 0.16, 0.0, 0.05),
            I::Brush => Shape(0.018, 0.17, 0.0, 0.05),
            I::Rim => Shape(0.001, 0.05, 0.0, 0.02),
            I::Hat => Shape(0.001, 0.045, 0.0, 0.02),
            I::OpenHat => Shape(0.001, 0.24, 0.0, 0.05),
            I::Ride => Shape(0.001, 0.90, 0.0, 0.30),
            I::Shaker => Shape(0.012, 0.07, 0.0, 0.03),
            I::Clap => Shape(0.001, 0.18, 0.0, 0.05),
            I::Conga => Shape(0.001, 0.20, 0.0, 0.05),
            I::Piano => Shape(0.002, 2.2, 0.0, 0.22),
            I::Harpsichord => Shape(0.001, 1.3, 0.0, 0.09),
            I::Violin => Shape(0.05, 0.25, 0.80, 0.14),
            I::Cello => Shape(0.07, 0.30, 0.80, 0.20),
            I::Oboe => Shape(0.03, 0.15, 0.85, 0.08),
            I::Horn => Shape(0.07, 0.30, 0.75, 0.18),
            I::Pizzicato => Shape(0.001, 0.45, 0.0, 0.08),
            I::Timpani => Shape(0.002, 1.1, 0.0, 0.30),
            I::TinWhistle => Shape(0.025, 0.12, 0.85, 0.06),
            I::Fiddle => Shape(0.022, 0.20, 0.80, 0.08),
            I::Accordion => Shape(0.05, 0.20, 0.85, 0.10),
            I::Drone => Shape(0.35, 0.50, 0.90, 0.60),
            I::Guitar => Shape(0.001, 1.6, 0.0, 0.14),
            I::Skank => Shape(0.001, 0.12, 0.0, 0.03),
            I::ElectricBass => Shape(0.003, 0.80, 0.35, 0.05),
            I::RockGuitar => Shape(0.004, 0.50, 0.60, 0.05),
            I::LeadGuitar => Shape(0.010, 0.50, 0.70, 0.12),
            I::SawLead => Shape(0.015, 0.30, 0.70, 0.18),
            I::SawBass => Shape(0.003, 0.25, 0.45, 0.04),
            I::AcidBass => Shape(0.002, 0.20, 0.35, 0.03),
            I::Stab => Shape(0.002, 0.22, 0.0, 0.08),
            I::Arp => Shape(0.002, 0.20, 0.15, 0.06),
            I::Bodhran => Shape(0.001, 0.18, 0.0, 0.05),
            I::Crash => Shape(0.001, 1.30, 0.0, 0.40),
            I::Tom => Shape(0.001, 0.26, 0.0, 0.06),
            I::BigKick => Shape(0.001, 0.30, 0.0, 0.05),
            I::GatedSnare => Shape(0.001, 0.60, 0.0, 0.02),
        }
    }
}

pub struct Voice {
    pub instrument: Instrument,
    pub level: f32,
    frequency: f32,
    rate: f32,
    /// Samples made so far.
    age: u32,
    /// Seconds that the note is held.
    held: f32,
    carrier: f32,
    other: f32,
    third: f32,
    filter: Filter,
    rng: Rng,
    /// The loop of a plucked string.
    string: Vec<f32>,
    at: usize,
    envelope: f32,
    released_from: Option<f32>,
}

impl Voice {
    pub fn new(
        instrument: Instrument,
        midi: f32,
        level: f32,
        held: f32,
        seed: u32,
        rate: f32,
    ) -> Self {
        let frequency = 440.0 * ((midi - 69.0) / 12.0).exp2();
        let mut rng = Rng::new(seed);
        let strung = matches!(
            instrument,
            Instrument::Pluck | Instrument::Guitar | Instrument::Pizzicato
        );
        let string = if strung {
            let length = (rate / frequency).round().clamp(2.0, 4096.0) as usize;
            let mut last = 0.0;
            (0..length)
                .map(|_| {
                    // A little dulled, for a softer string.
                    last = (last + rng.noise()) * 0.5;
                    last * 1.6
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            instrument,
            level,
            frequency,
            rate,
            age: 0,
            held,
            carrier: 0.0,
            other: 0.0,
            third: 0.25,
            filter: Filter::default(),
            rng,
            string,
            at: 0,
            envelope: 0.0,
            released_from: None,
        }
    }

    /// The loudness at `t` seconds, or none once the note has died away.
    fn loudness(&mut self, t: f32) -> Option<f32> {
        let Shape(rise, fall, held_level, release) = self.instrument.shape();
        if t < self.held || self.instrument.is_drum() {
            self.envelope = if t < rise {
                t / rise
            } else {
                // Falls towards the held level, mostly within `fall`.
                held_level + (1.0 - held_level) * (-(t - rise) * 4.0 / fall).exp()
            };
            let over = self.instrument.is_drum() && t > rise + fall + release;
            return (!over).then_some(self.envelope);
        }
        let from = *self.released_from.get_or_insert(self.envelope);
        let since = t - self.held;
        (since < release).then(|| {
            let left = 1.0 - since / release;
            from * left * left
        })
    }

    /// The next sample, or none when the voice is done.
    pub fn sample(&mut self) -> Option<f32> {
        use Instrument as I;
        let t = self.age as f32 / self.rate;
        self.age += 1;
        let envelope = self.loudness(t)?;
        if envelope < 0.000_2 && t > 0.1 && self.released_from.is_none() {
            return None;
        }
        let f = self.frequency;
        // A slow waver, which comes in after the start of a note.
        let vibrato = |depth: f32, speed: f32| {
            let grown = ((t - 0.18) * 3.0).clamp(0.0, 1.0);
            1.0 + sine(t * speed) * depth * grown
        };
        let bend = match self.instrument {
            I::Clarinet => vibrato(0.004, 5.2),
            I::Brass => vibrato(0.005, 5.6),
            I::Flute => vibrato(0.007, 4.8),
            I::SynthLead => vibrato(0.006, 5.8),
            I::SquareLead => vibrato(0.004, 6.1),
            I::Violin => vibrato(0.007, 5.6),
            I::Cello => vibrato(0.006, 5.0),
            I::Oboe => vibrato(0.004, 5.4),
            I::Horn => vibrato(0.003, 4.8),
            I::TinWhistle => vibrato(0.005, 5.0),
            I::Fiddle => vibrato(0.004, 6.0),
            I::LeadGuitar => vibrato(0.008, 5.3),
            I::SawLead => vibrato(0.005, 5.2),
            _ => 1.0,
        };
        let step = f * bend / self.rate;
        let turn = |phase: &mut f32, by: f32| {
            *phase = (*phase + by).fract();
            *phase
        };
        let fm = |carrier: f32, modulator: f32, depth: f32| {
            sine(carrier + sine(modulator) * depth / std::f32::consts::TAU)
        };
        let rate = self.rate;
        let value = match self.instrument {
            I::ElectricPiano => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                let tine = turn(&mut self.third, step * 7.0);
                let body = fm(c, m, 0.35 + 1.3 * (-t * 3.5).exp());
                body + sine(tine) * 0.12 * (-t * 18.0).exp()
            }
            I::Vibes => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step * 4.0);
                let shimmer = 1.0 + sine(t * 5.0) * 0.18;
                fm(c, m, 0.15 + 0.9 * (-t * 7.0).exp()) * shimmer * 0.85
            }
            I::Clarinet => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step * 2.0);
                fm(c, m, 0.8 + 0.4 * envelope) * 0.85
            }
            I::Brass => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                // Opens up as it is blown.
                let depth = 2.4 * (t * 16.0).min(1.0) - 0.8 * (t * 2.0).min(1.0);
                fm(c, m, depth)
            }
            I::Flute => {
                let c = turn(&mut self.carrier, step);
                let second = turn(&mut self.other, step * 2.0);
                let breath = self.filter.run(self.rng.noise(), f * 2.0, 0.25, rate).band;
                sine(c) * 0.88 + sine(second) * 0.10 + breath * 0.05
            }
            I::Organ => {
                let c = turn(&mut self.carrier, step);
                let a = turn(&mut self.other, step * 2.003);
                let b = turn(&mut self.third, step * 2.997);
                (sine(c) + sine(a) * 0.55 + sine(b) * 0.28) / 1.6
            }
            I::UprightBass => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                fm(c, m, 0.25 + 1.5 * (-t * 12.0).exp())
            }
            I::SlapBass => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                let buzz = turn(&mut self.third, step);
                let slap = fm(c, m, 0.5 + 3.5 * (-t * 16.0).exp());
                let wood = self
                    .filter
                    .run(
                        pulse(buzz, step, 0.4),
                        220.0 + 1800.0 * (-t * 14.0).exp(),
                        1.0,
                        rate,
                    )
                    .low;
                slap * 0.7 + wood * 0.4
            }
            I::SubBass => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step * 2.0);
                sine(c) + sine(m) * 0.12
            }
            I::Pad | I::Strings => {
                let a = turn(&mut self.carrier, step * 1.004);
                let b = turn(&mut self.other, step * 0.996);
                let raw = (saw(a, step) + saw(b, step)) * 0.5;
                let open = if self.instrument == I::Pad {
                    700.0 + 500.0 * (0.5 + 0.5 * sine(t * 0.13 + self.frequency * 0.001))
                } else {
                    2200.0
                };
                self.filter.run(raw, open, 1.4, rate).low
            }
            I::Bell => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step * 3.5);
                fm(c, m, 0.3 + 1.8 * (-t * 2.5).exp()) * 0.8
            }
            I::Pluck | I::Guitar | I::Pizzicato => {
                let length = self.string.len();
                let here = self.string[self.at];
                let next = self.string[(self.at + 1) % length];
                self.string[self.at] = (here + next) * 0.498;
                self.at = (self.at + 1) % length;
                here
            }
            I::SynthLead => {
                let c = turn(&mut self.carrier, step);
                let width = 0.5 + 0.22 * sine(t * 0.9);
                let raw = pulse(c, step, width);
                self.filter
                    .run(raw, 1200.0 + 2600.0 * (-t * 5.0).exp(), 0.8, rate)
                    .low
                    * 0.8
            }
            I::SquareLead => {
                let c = turn(&mut self.carrier, step);
                self.filter.run(pulse(c, step, 0.5), 3200.0, 1.3, rate).low * 0.75
            }
            I::Clav => {
                let c = turn(&mut self.carrier, step);
                let raw = pulse(c, step, 0.18);
                self.filter
                    .run(raw, 800.0 + 3600.0 * (-t * 22.0).exp(), 0.7, rate)
                    .low
            }
            I::Kick => {
                let sweep = 46.0 + 100.0 * (-t * 38.0).exp();
                let c = turn(&mut self.carrier, sweep / rate);
                sine(c) + self.rng.noise() * 0.15 * (-t * 300.0).exp()
            }
            I::Snare => {
                let c = turn(&mut self.carrier, 190.0 / rate);
                let hiss = self.filter.run(self.rng.noise(), 1700.0, 1.2, rate).high;
                sine(c) * 0.55 * (-t * 28.0).exp() + hiss * 0.6
            }
            I::Brush => self.filter.run(self.rng.noise(), 2800.0, 1.3, rate).band * 1.2,
            I::Rim => {
                let c = turn(&mut self.carrier, 1750.0 / rate);
                sine(c) * 0.7 + self.rng.noise() * 0.3
            }
            I::Hat | I::OpenHat => {
                let hiss = self.filter.run(self.rng.noise(), 7500.0, 1.4, rate).high;
                hiss * 0.8
            }
            I::Ride => {
                let a = turn(&mut self.carrier, 3150.0 / rate);
                let b = turn(&mut self.other, 4710.0 / rate);
                let c = turn(&mut self.third, 5930.0 / rate);
                let ping = fm(a, b, 2.0) * 0.5 + sine(c) * 0.25;
                let wash = self.filter.run(self.rng.noise(), 6500.0, 1.4, rate).high;
                ping * (0.35 + 0.65 * (-t * 12.0).exp()) + wash * 0.35
            }
            I::Shaker => self.filter.run(self.rng.noise(), 6000.0, 1.0, rate).high,
            I::Clap => {
                // Three hands a hair apart, then the room.
                let burst = if t < 0.03 {
                    (-(t % 0.01) * 400.0).exp()
                } else {
                    1.0
                };
                self.filter.run(self.rng.noise(), 1300.0, 0.7, rate).band * burst * 1.3
            }
            I::Conga => {
                let c = turn(
                    &mut self.carrier,
                    f * (1.0 + 0.25 * (-t * 45.0).exp()) / rate,
                );
                sine(c) + self.rng.noise() * 0.12 * (-t * 120.0).exp()
            }
            I::Piano => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                // A second string a hair out of tune, an octave up.
                let high = turn(&mut self.third, step * 2.002);
                let bright = 0.2 + 1.4 * (-t * 5.0).exp();
                fm(c, m, bright) * 0.85 + sine(high) * 0.18 * (-t * 3.0).exp()
            }
            I::Harpsichord => {
                let c = turn(&mut self.carrier, step);
                let high = turn(&mut self.other, step * 2.0);
                let raw = pulse(c, step, 0.12) + pulse(high, step * 2.0, 0.2) * 0.4;
                self.filter
                    .run(raw, 1400.0 + 4200.0 * (-t * 6.0).exp(), 1.0, rate)
                    .low
                    * 0.8
            }
            I::Violin | I::Fiddle | I::Cello => {
                let a = turn(&mut self.carrier, step);
                let b = turn(&mut self.other, step * 1.002);
                let raw = (saw(a, step) + saw(b, step) * 0.6) * 0.6;
                let open = match self.instrument {
                    I::Cello => 1500.0,
                    I::Fiddle => 3800.0,
                    _ => 2900.0,
                };
                self.filter.run(raw, open, 1.1, rate).low
            }
            I::Oboe => {
                let c = turn(&mut self.carrier, step);
                let raw = pulse(c, step, 0.22);
                self.filter.run(raw, 1900.0, 0.8, rate).low * 0.8
            }
            I::Horn => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                fm(c, m, 0.5 + 0.9 * (t * 6.0).min(1.0))
            }
            I::Timpani => {
                let c = turn(
                    &mut self.carrier,
                    f * (1.0 + 0.04 * (-t * 20.0).exp()) / rate,
                );
                let over = turn(&mut self.other, step * 1.5);
                let skin = self.rng.noise() * 0.2 * (-t * 60.0).exp();
                sine(c) + sine(over) * 0.3 * (-t * 5.0).exp() + skin
            }
            I::TinWhistle => {
                let c = turn(&mut self.carrier, step);
                let second = turn(&mut self.other, step * 2.0);
                let breath = self.filter.run(self.rng.noise(), f * 3.0, 0.3, rate).band;
                sine(c) * 0.80 + sine(second) * 0.17 + breath * 0.06
            }
            I::Accordion => {
                // Two reeds that beat against each other.
                let a = turn(&mut self.carrier, step * 1.006);
                let b = turn(&mut self.other, step * 0.994);
                let raw = (pulse(a, step, 0.32) + pulse(b, step, 0.40)) * 0.5;
                self.filter.run(raw, 2300.0, 1.3, rate).low
            }
            I::Drone => {
                let a = turn(&mut self.carrier, step);
                let b = turn(&mut self.other, step * 1.501);
                let raw = (saw(a, step) + saw(b, step * 1.501) * 0.6) * 0.6;
                self.filter.run(raw, 900.0, 0.9, rate).low
            }
            I::Skank => {
                let c = turn(&mut self.carrier, step);
                let raw = pulse(c, step, 0.3);
                self.filter.run(raw, 2400.0, 0.7, rate).band * 1.3
            }
            I::ElectricBass => {
                let c = turn(&mut self.carrier, step);
                let m = turn(&mut self.other, step);
                fm(c, m, 0.6 + 1.2 * (-t * 9.0).exp())
            }
            I::RockGuitar | I::LeadGuitar => {
                let a = turn(&mut self.carrier, step * 1.003);
                let b = turn(&mut self.other, step * 0.997);
                // Pushed hard, as through an amplifier turned up.
                let drive = if self.instrument == I::RockGuitar {
                    3.2
                } else {
                    2.4
                };
                let raw = soften((saw(a, step) + pulse(b, step, 0.45) * 0.6) * drive);
                let open = if self.instrument == I::RockGuitar {
                    2300.0
                } else {
                    3000.0
                };
                self.filter.run(raw, open, 1.2, rate).low * 0.9
            }
            I::SawLead => {
                let a = turn(&mut self.carrier, step * 1.006);
                let b = turn(&mut self.other, step * 0.994);
                let raw = (saw(a, step) + saw(b, step)) * 0.5;
                self.filter
                    .run(raw, 1800.0 + 2400.0 * (-t * 3.0).exp(), 1.0, rate)
                    .low
            }
            I::SawBass => {
                let a = turn(&mut self.carrier, step);
                let b = turn(&mut self.other, step * 0.5);
                let raw = saw(a, step) * 0.7 + pulse(b, step * 0.5, 0.5) * 0.35;
                self.filter
                    .run(raw, 300.0 + 1500.0 * (-t * 12.0).exp(), 1.0, rate)
                    .low
            }
            I::AcidBass => {
                let c = turn(&mut self.carrier, step);
                // A filter that rings, and opens further for a louder note.
                let reach = 3200.0 * self.level * self.level;
                let open = 220.0 + reach * (-t * 13.0).exp();
                self.filter.run(saw(c, step), open, 0.25, rate).low * 0.55
            }
            I::Stab => {
                let a = turn(&mut self.carrier, step * 1.008);
                let b = turn(&mut self.other, step * 0.992);
                let raw = (saw(a, step) + saw(b, step)) * 0.5;
                self.filter
                    .run(raw, 700.0 + 3500.0 * (-t * 14.0).exp(), 0.7, rate)
                    .low
            }
            I::Arp => {
                let c = turn(&mut self.carrier, step);
                let raw = pulse(c, step, 0.28);
                self.filter
                    .run(raw, 1000.0 + 3000.0 * (-t * 16.0).exp(), 0.9, rate)
                    .low
                    * 0.9
            }
            I::Bodhran => {
                let c = turn(
                    &mut self.carrier,
                    f * (0.4 + 0.2 * (-t * 30.0).exp()) / rate,
                );
                let tap = self.filter.run(self.rng.noise(), 900.0, 1.2, rate).low;
                sine(c) * 0.8 + tap * 0.5 * (-t * 40.0).exp()
            }
            I::Crash => {
                let a = turn(&mut self.carrier, 3600.0 / rate);
                let b = turn(&mut self.other, 5270.0 / rate);
                let wash = self.filter.run(self.rng.noise(), 5200.0, 1.4, rate).high;
                fm(a, b, 3.0) * 0.25 + wash * 0.7
            }
            I::Tom => {
                let sweep = f * 0.6 * (1.0 + 0.5 * (-t * 25.0).exp());
                let c = turn(&mut self.carrier, sweep / rate);
                sine(c) + self.rng.noise() * 0.15 * (-t * 80.0).exp()
            }
            I::BigKick => {
                let sweep = 48.0 + 150.0 * (-t * 45.0).exp();
                let c = turn(&mut self.carrier, sweep / rate);
                soften(sine(c) * 1.5) + self.rng.noise() * 0.2 * (-t * 350.0).exp()
            }
            I::GatedSnare => {
                let c = turn(&mut self.carrier, 185.0 / rate);
                let hiss = self.filter.run(self.rng.noise(), 1500.0, 1.3, rate).high;
                // A big room that is shut off all at once.
                let room = if t < 0.24 { 0.55 - t } else { 0.0 };
                sine(c) * 0.5 * (-t * 22.0).exp() + hiss * (room + 0.5 * (-t * 25.0).exp())
            }
        };
        Some(value * envelope)
    }
}
