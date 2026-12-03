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

/// A desk with a screen at one end, and a chair pulled up to it.
pub fn desk(axis: Axis) -> Drawing {
    let mut canvas = Canvas::new();
    let wood = rgb(0xb89060);
    let leg = rgb(0x4c5666);
    for end in [0.08, 0.84] {
        for side in [0.22, 0.7] {
            slab(
                &mut canvas,
                part(axis, (end, end + 0.06), (side, side + 0.06)),
                0,
                13,
                leg,
            );
        }
    }
    slab(
        &mut canvas,
        part(axis, (0.06, 0.94), (0.2, 0.78)),
        13,
        16,
        wood,
    );
    // The screen, and its stand.
    slab(
        &mut canvas,
        part(axis, (0.62, 0.7), (0.4, 0.5)),
        16,
        19,
        rgb(0x2c323c),
    );
    slab(
        &mut canvas,
        part(axis, (0.6, 0.72), (0.3, 0.62)),
        19,
        28,
        rgb(0x2c323c),
    );
    slab(
        &mut canvas,
        part(axis, (0.64, 0.7), (0.34, 0.58)),
        21,
        26,
        rgb(0x78c8e8),
    );
    // A keyboard and a mug.
    slab(
        &mut canvas,
        part(axis, (0.34, 0.5), (0.34, 0.58)),
        16,
        17,
        rgb(0xd8dce2),
    );
    slab(
        &mut canvas,
        part(axis, (0.12, 0.18), (0.62, 0.7)),
        16,
        19,
        rgb(0xd86048),
    );
    // The chair's seat and back, in front of the desk.
    slab(
        &mut canvas,
        part(axis, (0.3, 0.52), (0.82, 1.0)),
        8,
        10,
        rgb(0x3c6aa8),
    );
    slab(
        &mut canvas,
        part(axis, (0.3, 0.52), (0.96, 1.0)),
        10,
        20,
        rgb(0x3c6aa8),
    );
    canvas.finish()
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
