//! Office furniture: a reception desk, a potted plant and a sofa.

use opendc_render::iso::Axis;

use crate::lab::{part, slab};
use crate::paint::{Canvas, Drawing, rgb};

/// A reception desk with a counter at the front and a small screen on it.
pub fn lobby_desk(axis: Axis) -> Drawing {
    let mut canvas = Canvas::new();
    let body = rgb(0x6a7a8c);
    let top = rgb(0xd8c8a8);
    slab(
        &mut canvas,
        part(axis, (0.06, 0.94), (0.3, 0.9)),
        0,
        15,
        body,
    );
    // The raised counter along the visitor's side.
    slab(
        &mut canvas,
        part(axis, (0.04, 0.96), (0.7, 0.94)),
        15,
        18,
        top,
    );
    // The working surface behind it.
    slab(
        &mut canvas,
        part(axis, (0.06, 0.94), (0.28, 0.7)),
        15,
        17,
        top,
    );
    // A small screen on a stand, and a pad of paper.
    slab(
        &mut canvas,
        part(axis, (0.6, 0.78), (0.4, 0.56)),
        17,
        19,
        rgb(0x2c323c),
    );
    slab(
        &mut canvas,
        part(axis, (0.64, 0.74), (0.44, 0.52)),
        19,
        26,
        rgb(0x2c323c),
    );
    slab(
        &mut canvas,
        part(axis, (0.66, 0.72), (0.4, 0.56)),
        21,
        25,
        rgb(0x78c8e8),
    );
    slab(
        &mut canvas,
        part(axis, (0.2, 0.34), (0.38, 0.54)),
        17,
        18,
        rgb(0xf0f0e8),
    );
    canvas.finish()
}

/// A plant in a round-ish pot, with leaves in two shades of green.
pub fn plant_pot(axis: Axis) -> Drawing {
    let mut canvas = Canvas::new();
    slab(
        &mut canvas,
        part(axis, (0.3, 0.7), (0.3, 0.7)),
        0,
        10,
        rgb(0xb8643c),
    );
    slab(
        &mut canvas,
        part(axis, (0.26, 0.74), (0.26, 0.74)),
        9,
        12,
        rgb(0xc87850),
    );
    slab(
        &mut canvas,
        part(axis, (0.44, 0.56), (0.44, 0.56)),
        12,
        22,
        rgb(0x5c4430),
    );
    let dark = rgb(0x2e7a3c);
    let light = rgb(0x58b04c);
    slab(
        &mut canvas,
        part(axis, (0.2, 0.8), (0.34, 0.66)),
        20,
        26,
        dark,
    );
    slab(
        &mut canvas,
        part(axis, (0.34, 0.66), (0.2, 0.8)),
        24,
        30,
        light,
    );
    slab(
        &mut canvas,
        part(axis, (0.3, 0.7), (0.3, 0.7)),
        30,
        38,
        dark,
    );
    slab(
        &mut canvas,
        part(axis, (0.4, 0.6), (0.4, 0.6)),
        38,
        44,
        light,
    );
    canvas.finish()
}

/// A two-seat sofa with a back and arms.
pub fn lounge_sofa(axis: Axis) -> Drawing {
    let mut canvas = Canvas::new();
    let cloth = rgb(0x8c4a5c);
    let cushion = rgb(0xa8667a);
    let foot = rgb(0x3c2e28);
    for end in [0.1, 0.84] {
        for side in [0.2, 0.74] {
            slab(
                &mut canvas,
                part(axis, (end, end + 0.06), (side, side + 0.06)),
                0,
                4,
                foot,
            );
        }
    }
    slab(
        &mut canvas,
        part(axis, (0.06, 0.94), (0.16, 0.8)),
        4,
        9,
        cloth,
    );
    // Back, at the far side, and the two arms.
    slab(
        &mut canvas,
        part(axis, (0.06, 0.94), (0.16, 0.3)),
        9,
        26,
        cloth,
    );
    for arm in [(0.06, 0.18), (0.82, 0.94)] {
        slab(&mut canvas, part(axis, arm, (0.3, 0.8)), 9, 17, cloth);
    }
    // Two seat cushions.
    for seat in [(0.2, 0.49), (0.51, 0.8)] {
        slab(&mut canvas, part(axis, seat, (0.3, 0.8)), 9, 13, cushion);
    }
    canvas.finish()
}
