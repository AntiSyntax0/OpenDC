//! A gentle tint that follows the time of day.

use opendc_render::{Rgba, WHITE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Light {
    /// Multiplied into everything that does not glow.
    pub ambient: Rgba,
    /// How strongly the outdoor lamps shine, 0 to 255.
    pub lamps: u8,
}

pub const NOON: Light = Light {
    ambient: WHITE,
    lamps: 0,
};

const NIGHT: [u8; 4] = [150, 162, 204, 255];
const SUNRISE: [u8; 4] = [244, 222, 208, 40];
const DAY: [u8; 4] = [255, 255, 255, 0];
const SUNSET: [u8; 4] = [252, 214, 188, 96];

/// `(minute, [red, green, blue, lamps])`, blended in between.
const KEYS: [(u32, [u8; 4]); 8] = [
    (0, NIGHT),
    (5 * 60, NIGHT),
    (7 * 60, SUNRISE),
    (8 * 60 + 30, DAY),
    (17 * 60, DAY),
    (19 * 60, SUNSET),
    (21 * 60, NIGHT),
    (24 * 60, NIGHT),
];

pub fn at(minute_of_day: u32) -> Light {
    let minute = minute_of_day % (24 * 60);
    let next = KEYS
        .iter()
        .position(|&(m, _)| m > minute)
        .expect("the last key is midnight");
    let ((from, a), (to, b)) = (KEYS[next - 1], KEYS[next]);
    let mix = |i: usize| {
        let (a, b) = (u32::from(a[i]), u32::from(b[i]));
        let t = minute - from;
        ((a * (to - from - t) + b * t) / (to - from)) as u8
    };
    Light {
        ambient: [mix(0), mix(1), mix(2), 255],
        lamps: mix(3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_is_untinted_and_night_stays_readable() {
        assert_eq!(at(12 * 60), NOON);
        let night = at(0);
        assert_eq!(night.lamps, 255);
        assert!(night.ambient[..3].iter().all(|&c| c >= 128));
    }

    #[test]
    fn the_light_never_jumps() {
        for minute in 0..24 * 60 {
            let (a, b) = (at(minute), at(minute + 1));
            for i in 0..3 {
                assert!(a.ambient[i].abs_diff(b.ambient[i]) <= 2, "{minute}");
            }
            assert!(a.lamps.abs_diff(b.lamps) <= 3, "{minute}");
        }
    }
}
