//! The sounds of the site, which go on for as long as what makes them: engines,
//! fans and people at work. Made the 8-bit way, like the effects.

use crate::dsp::{Filter, Rng, sine};

/// How loud each of the site's sounds should be, from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ambient {
    /// A generator running.
    pub generator: f32,
    /// The fans of servers close by.
    pub fans: f32,
    /// A truck or a digger on the move.
    pub engines: f32,
    /// People building.
    pub work: f32,
}

pub(crate) struct Ambience {
    rate: f32,
    wanted: Ambient,
    now: Ambient,
    rng: Rng,
    filter: Filter,
    engine: f32,
    truck: f32,
    hum: f32,
    clock: f32,
    /// Seconds until the next knock of a hammer, and since the last.
    knock_in: f32,
    since_knock: f32,
}

impl Ambience {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            wanted: Ambient::default(),
            now: Ambient::default(),
            rng: Rng::new(4021),
            filter: Filter::default(),
            engine: 0.0,
            truck: 0.0,
            hum: 0.0,
            clock: 0.0,
            knock_in: 0.5,
            since_knock: 1.0,
        }
    }

    pub fn set(&mut self, wanted: Ambient) {
        self.wanted = wanted;
    }

    pub fn sample(&mut self) -> f32 {
        let rate = self.rate;
        // Comes and goes over about a third of a second.
        let ease = 1.0 / (0.12 * rate);
        let toward = |now: &mut f32, wanted: f32| {
            *now += (wanted.clamp(0.0, 1.0) - *now) * ease;
            if *now < 0.000_5 {
                *now = 0.0;
            }
        };
        let wanted = self.wanted;
        toward(&mut self.now.generator, wanted.generator);
        toward(&mut self.now.fans, wanted.fans);
        toward(&mut self.now.engines, wanted.engines);
        toward(&mut self.now.work, wanted.work);
        if self.now == Ambient::default() && wanted == Ambient::default() {
            return 0.0;
        }
        self.clock = (self.clock + 1.0 / rate) % 1000.0;
        let mut out = 0.0;
        let step = |phase: &mut f32, pitch: f32| {
            *phase = (*phase + pitch / rate).fract();
            ((4.0 * (*phase - 0.5).abs() - 1.0) * 7.5).round() / 7.5
        };
        if self.now.generator > 0.0 {
            let drone = step(&mut self.engine, 50.0);
            // Four strokes: a thump twelve times a second.
            let beat = (self.clock * 25.0).fract();
            let thump = (-beat * 6.0).exp();
            let grit = self.rng.noise() * 0.25 * thump;
            out += (drone * (0.45 + 0.35 * thump) + grit) * 0.30 * self.now.generator;
        }
        if self.now.engines > 0.0 {
            let drone = step(&mut self.truck, 68.0 + 6.0 * sine(self.clock * 0.7));
            let throb = 0.65 + 0.35 * sine(self.clock * 13.0);
            out += drone * throb * 0.17 * self.now.engines;
        }
        if self.now.fans > 0.0 {
            let air = self.filter.run(self.rng.noise(), 900.0, 1.6, rate).low;
            self.hum = (self.hum + 117.0 / rate).fract();
            let whine = sine(self.hum) * 0.05 + sine(self.hum * 8.0) * 0.012;
            out += (air * 0.35 + whine) * 0.28 * self.now.fans;
        }
        if self.now.work > 0.0 {
            self.knock_in -= 1.0 / rate;
            if self.knock_in <= 0.0 {
                self.since_knock = 0.0;
                // Mostly a steady swing, with a pause now and then.
                self.knock_in = if self.rng.below(6) == 0 {
                    0.9 + self.rng.unit()
                } else {
                    0.28 + self.rng.unit() * 0.08
                };
            }
            self.since_knock += 1.0 / rate;
            if self.since_knock < 0.08 {
                let ring = sine(self.since_knock * 820.0).signum();
                let fall = (-self.since_knock * 70.0).exp();
                out += (ring * 0.5 + self.rng.noise() * 0.5) * fall * 0.22 * self.now.work;
            }
        }
        (out * 127.0).round() / 127.0
    }
}
