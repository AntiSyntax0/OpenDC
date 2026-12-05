//! The desks and benches of a lab.

use opendc_render::Rgba;
use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::paint::{Canvas, Drawing, Surface, rgb, shade};

/// A box from `from` to `to` pixels up, lit from the left.
pub(crate) fn slab(
    canvas: &mut Canvas,
    footprint: (f32, f32, f32, f32),
    from: i32,
    to: i32,
    color: Rgba,
) {
    canvas.extrude(footprint, from, to, |surface| {
        Some(match surface {
            Surface::Top { .. } => shade(color, 118),
            Surface::Side { side, .. } => shade(color, if side == Side::Left { 100 } else { 76 }),
        })
    });
}

/// A footprint running `a0` to `a1` along the way the furniture runs, and
/// `b0` to `b1` across it.
pub(crate) fn part(axis: Axis, a: (f32, f32), b: (f32, f32)) -> (f32, f32, f32, f32) {
    if axis == Axis::X {
        (a.0, a.1, b.0, b.1)
    } else {
        (b.0, b.1, a.0, a.1)
    }
}

/// A long bench with instruments on it and a shelf of tools above.
pub fn bench(axis: Axis) -> Drawing {
    let mut canvas = Canvas::new();
    let steel = rgb(0x8c96a4);
    let dark = rgb(0x4c5666);
    for end in [0.06, 0.88] {
        slab(
            &mut canvas,
            part(axis, (end, end + 0.06), (0.24, 0.76)),
            0,
            14,
            dark,
        );
    }
    slab(
        &mut canvas,
        part(axis, (0.04, 0.96), (0.2, 0.8)),
        14,
        17,
        rgb(0xe4e8ee),
    );
    // Instruments: a scope, a power supply and a tray of parts.
    slab(
        &mut canvas,
        part(axis, (0.1, 0.34), (0.3, 0.7)),
        17,
        24,
        rgb(0x5c7c9c),
    );
    slab(
        &mut canvas,
        part(axis, (0.14, 0.3), (0.34, 0.42)),
        24,
        27,
        rgb(0x78c8e8),
    );
    slab(
        &mut canvas,
        part(axis, (0.42, 0.6), (0.3, 0.7)),
        17,
        21,
        steel,
    );
    slab(
        &mut canvas,
        part(axis, (0.44, 0.48), (0.34, 0.4)),
        21,
        22,
        rgb(0xd8b028),
    );
    slab(
        &mut canvas,
        part(axis, (0.68, 0.9), (0.34, 0.66)),
        17,
        19,
        rgb(0xb88c58),
    );
    // The shelf above, on two posts at the back.
    for end in [0.08, 0.9] {
        slab(
            &mut canvas,
            part(axis, (end, end + 0.04), (0.7, 0.76)),
            17,
            40,
            dark,
        );
    }
    slab(
        &mut canvas,
        part(axis, (0.06, 0.94), (0.66, 0.78)),
        38,
        40,
        steel,
    );
    for (at, color) in [(0.14, 0xc8a070), (0.4, 0x5c7c9c), (0.7, 0xd86048)] {
        slab(
            &mut canvas,
            part(axis, (at, at + 0.14), (0.68, 0.76)),
            40,
            46,
            rgb(color),
        );
    }
    canvas.finish()
}
