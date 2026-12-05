//! Furnishings for lounges, break rooms, restrooms and offices.

use opendc_render::iso::Axis;

use crate::lab::{part, slab};
use opendc_render::Rgba;

use crate::paint::{Canvas, Drawing, rgb};

fn block(
    canvas: &mut Canvas,
    axis: Axis,
    a: (f32, f32),
    b: (f32, f32),
    from: i32,
    to: i32,
    color: Rgba,
) {
    slab(canvas, part(axis, a, b), from, to, color);
}

/// A tall machine with a lit window of snacks and drinks.
pub fn vending_machine(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.12, 0.88), (0.2, 0.8), 0, 46, rgb(0xc83c34));
    block(&mut c, axis, (0.16, 0.6), (0.7, 0.8), 14, 42, rgb(0xe8f0f8));
    for row in 0..4 {
        let at = 17 + row * 6;
        block(
            &mut c,
            axis,
            (0.2, 0.56),
            (0.74, 0.8),
            at,
            at + 2,
            rgb(0xe8a838),
        );
    }
    block(
        &mut c,
        axis,
        (0.66, 0.82),
        (0.74, 0.8),
        24,
        34,
        rgb(0x2c323c),
    );
    block(&mut c, axis, (0.2, 0.8), (0.74, 0.8), 3, 9, rgb(0x20242c));
    c.finish()
}

/// A counter with a coffee machine and a pot.
pub fn coffee_machine(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.1, 0.9), (0.2, 0.8), 0, 16, rgb(0x8c7458));
    block(
        &mut c,
        axis,
        (0.08, 0.92),
        (0.18, 0.82),
        16,
        18,
        rgb(0xd8c8a8),
    );
    block(&mut c, axis, (0.18, 0.5), (0.3, 0.7), 18, 34, rgb(0x2c323c));
    block(
        &mut c,
        axis,
        (0.24, 0.44),
        (0.5, 0.66),
        18,
        24,
        rgb(0x686e78),
    );
    block(
        &mut c,
        axis,
        (0.6, 0.76),
        (0.4, 0.58),
        18,
        28,
        rgb(0x20242c),
    );
    block(
        &mut c,
        axis,
        (0.62, 0.74),
        (0.42, 0.56),
        18,
        24,
        rgb(0x6c3c20),
    );
    c.finish()
}

/// A stand with a big water bottle upside down on it.
pub fn water_cooler(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.3, 0.7), (0.3, 0.7), 0, 26, rgb(0xd8dce4));
    block(
        &mut c,
        axis,
        (0.36, 0.64),
        (0.34, 0.4),
        12,
        16,
        rgb(0x3c78d8),
    );
    block(
        &mut c,
        axis,
        (0.34, 0.66),
        (0.34, 0.66),
        26,
        44,
        rgb(0x78b8f0),
    );
    block(&mut c, axis, (0.4, 0.6), (0.4, 0.6), 44, 48, rgb(0x78b8f0));
    c.finish()
}

/// A tall metal locker with vents.
pub fn locker(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.1, 0.9), (0.28, 0.72), 0, 44, rgb(0x5c7c9c));
    for door in [(0.12, 0.48), (0.52, 0.88)] {
        block(&mut c, axis, door, (0.7, 0.72), 3, 41, rgb(0x6c8cac));
        block(
            &mut c,
            axis,
            (door.0 + 0.06, door.1 - 0.06),
            (0.7, 0.72),
            34,
            38,
            rgb(0x2c3c4c),
        );
    }
    c.finish()
}

/// A rug, flat on the floor.
pub fn rug(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.04, 0.96), (0.1, 0.9), 0, 1, rgb(0x8c3c4c));
    block(&mut c, axis, (0.1, 0.9), (0.16, 0.84), 1, 2, rgb(0xd8b868));
    block(
        &mut c,
        axis,
        (0.18, 0.82),
        (0.24, 0.76),
        2,
        3,
        rgb(0x8c3c4c),
    );
    c.finish()
}

/// A screen on a low cabinet.
pub fn tv(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.12, 0.88), (0.3, 0.7), 0, 12, rgb(0x6c5a48));
    block(
        &mut c,
        axis,
        (0.44, 0.56),
        (0.44, 0.56),
        12,
        15,
        rgb(0x20242c),
    );
    block(
        &mut c,
        axis,
        (0.14, 0.86),
        (0.46, 0.54),
        15,
        38,
        rgb(0x20242c),
    );
    block(
        &mut c,
        axis,
        (0.18, 0.82),
        (0.52, 0.54),
        18,
        35,
        rgb(0x3c78a8),
    );
    c.finish()
}
