//! Small pieces that the synthesizer is built from.

use std::f32::consts::TAU;

/// A repeatable stream of chance, so that a tune is the same every time.
#[derive(Clone, Debug)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    pub fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// Less than `bound`, which is not zero.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next_u32() >> 8) as usize % bound
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    /// From -1 to 1.
    pub fn noise(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 8_388_608.0 - 1.0
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }
}

/// The sine of a phase counted in turns.
pub fn sine(phase: f32) -> f32 {
    (phase * TAU).sin()
}

/// Rounds the corner of a jump in a wave, which keeps high notes clean.
fn blep(t: f32, step: f32) -> f32 {
    if t < step {
        let t = t / step;
        2.0 * t - t * t - 1.0
    } else if t > 1.0 - step {
        let t = (t - 1.0) / step;
        t * t + 2.0 * t + 1.0
    } else {
        0.0
    }
}

pub fn saw(phase: f32, step: f32) -> f32 {
    2.0 * phase - 1.0 - blep(phase, step)
}

/// A pulse wave that is high for `width` of each turn.
pub fn pulse(phase: f32, step: f32, width: f32) -> f32 {
    let raw = if phase < width { 1.0 } else { -1.0 };
    raw + blep(phase, step) - blep((phase + 1.0 - width).fract(), step)
}

/// A two-pole filter that gives low, band and high passes. It is the kind
/// that stays steady however its cutoff is swept.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    first: f32,
    second: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Passes {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Filter {
    /// `damping` near 0 rings and near 2 is dull.
    pub fn run(&mut self, input: f32, cutoff: f32, damping: f32, rate: f32) -> Passes {
        let g = (std::f32::consts::PI * (cutoff / rate).clamp(0.0005, 0.45)).tan();
        let a1 = 1.0 / (1.0 + g * (g + damping));
        let a2 = g * a1;
        let rest = input - self.second;
        let band = a1 * self.first + a2 * rest;
        let low = self.second + a2 * self.first + g * a2 * rest;
        self.first = 2.0 * band - self.first;
        self.second = 2.0 * low - self.second;
        Passes {
            low,
            band,
            high: input - damping * band - low,
        }
    }
}

/// Bends loud sounds over gently rather than cutting them off.
pub fn soften(x: f32) -> f32 {
    let x = x.clamp(-1.5, 1.5);
    x - x * x * x * 4.0 / 27.0
}
