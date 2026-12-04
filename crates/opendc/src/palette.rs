//! The colors a player can give to rooms, racks, cables and trays. The game
//! stores only the number; this says what each looks like.

use opendc_render::Rgba;
use opendc_sim::style::PALETTE_SIZE;

/// Sixteen colors that read well on the site and on the interface.
const COLORS: [[u8; 3]; PALETTE_SIZE as usize] = [
    [0xc8, 0x3c, 0x34],
    [0xe0, 0x82, 0x28],
    [0xe8, 0xc8, 0x38],
    [0x8c, 0xc8, 0x38],
    [0x2c, 0x9c, 0x4c],
    [0x28, 0xa8, 0x9c],
    [0x48, 0xa0, 0xe0],
    [0x30, 0x58, 0xb8],
    [0x6c, 0x48, 0xc0],
    [0xb8, 0x58, 0xc0],
    [0xe0, 0x68, 0x98],
    [0x80, 0x50, 0x2c],
    [0xf4, 0xf0, 0xe4],
    [0xb4, 0xb8, 0xc0],
    [0x6c, 0x70, 0x7c],
    [0x28, 0x2a, 0x30],
];

/// The color with this number, or the last one for a number too big.
pub fn color(index: u8) -> Rgba {
    let [r, g, b] = COLORS[usize::from(index.min(PALETTE_SIZE - 1))];
    [r, g, b, 255]
}

/// The color softened toward white, for tinting art that is already colored:
/// walls, floors and trays.
pub fn soft(index: u8) -> Rgba {
    let [r, g, b, _] = color(index);
    let mix = |c: u8| ((u16::from(c) * 45 + 255 * 55) / 100) as u8;
    [mix(r), mix(g), mix(b), 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_color_in_the_palette_differs() {
        for a in 0..PALETTE_SIZE {
            for b in (a + 1)..PALETTE_SIZE {
                assert_ne!(color(a), color(b), "{a} and {b}");
            }
        }
    }
}
