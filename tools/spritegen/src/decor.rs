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

/// A desk with a screen and a chair pushed in.
pub fn office_desk(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let wood = rgb(0xb89468);
    for (x, y) in [(0.08, 0.2), (0.84, 0.2), (0.08, 0.68), (0.84, 0.68)] {
        block(
            &mut c,
            axis,
            (x, x + 0.08),
            (y, y + 0.08),
            0,
            14,
            rgb(0x4c4036),
        );
    }
    block(&mut c, axis, (0.06, 0.94), (0.16, 0.8), 14, 17, wood);
    block(
        &mut c,
        axis,
        (0.5, 0.78),
        (0.3, 0.38),
        17,
        19,
        rgb(0x2c323c),
    );
    block(
        &mut c,
        axis,
        (0.52, 0.76),
        (0.34, 0.4),
        19,
        29,
        rgb(0x2c323c),
    );
    block(
        &mut c,
        axis,
        (0.54, 0.74),
        (0.3, 0.34),
        21,
        28,
        rgb(0x78c8e8),
    );
    // The chair.
    block(
        &mut c,
        axis,
        (0.2, 0.42),
        (0.72, 0.94),
        8,
        11,
        rgb(0x3c4c6c),
    );
    block(
        &mut c,
        axis,
        (0.2, 0.42),
        (0.9, 0.94),
        11,
        24,
        rgb(0x3c4c6c),
    );
    c.finish()
}

/// A low round-ish table.
pub fn table(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(
        &mut c,
        axis,
        (0.42, 0.58),
        (0.42, 0.58),
        0,
        12,
        rgb(0x6c5a48),
    );
    block(
        &mut c,
        axis,
        (0.12, 0.88),
        (0.12, 0.88),
        12,
        15,
        rgb(0xc8a878),
    );
    block(
        &mut c,
        axis,
        (0.2, 0.34),
        (0.2, 0.34),
        15,
        17,
        rgb(0xf0f0e8),
    );
    block(
        &mut c,
        axis,
        (0.6, 0.74),
        (0.56, 0.7),
        15,
        18,
        rgb(0xb8643c),
    );
    c.finish()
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

/// A toilet against the wall.
pub fn toilet(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let white = rgb(0xf0f0ec);
    block(&mut c, axis, (0.32, 0.68), (0.62, 0.86), 0, 22, white);
    block(&mut c, axis, (0.3, 0.7), (0.2, 0.62), 0, 12, white);
    block(
        &mut c,
        axis,
        (0.34, 0.66),
        (0.24, 0.58),
        12,
        14,
        rgb(0xd0d4d8),
    );
    block(
        &mut c,
        axis,
        (0.3, 0.7),
        (0.64, 0.86),
        22,
        26,
        rgb(0xd0d4d8),
    );
    c.finish()
}

/// A basin on a stand with a tap.
pub fn sink(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let white = rgb(0xf0f0ec);
    block(
        &mut c,
        axis,
        (0.42, 0.58),
        (0.62, 0.78),
        0,
        20,
        rgb(0xd0d4d8),
    );
    block(&mut c, axis, (0.24, 0.76), (0.34, 0.84), 20, 28, white);
    block(&mut c, axis, (0.3, 0.7), (0.4, 0.78), 25, 28, rgb(0x78b8f0));
    block(
        &mut c,
        axis,
        (0.46, 0.54),
        (0.78, 0.84),
        28,
        38,
        rgb(0xc8ccd4),
    );
    block(
        &mut c,
        axis,
        (0.46, 0.54),
        (0.64, 0.84),
        36,
        38,
        rgb(0xc8ccd4),
    );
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

/// A framed poster on a stand.
pub fn poster(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    block(&mut c, axis, (0.3, 0.7), (0.44, 0.5), 0, 4, rgb(0x4c4036));
    block(
        &mut c,
        axis,
        (0.46, 0.54),
        (0.46, 0.5),
        4,
        14,
        rgb(0x4c4036),
    );
    block(
        &mut c,
        axis,
        (0.2, 0.8),
        (0.46, 0.52),
        14,
        40,
        rgb(0xf0e8d0),
    );
    block(
        &mut c,
        axis,
        (0.26, 0.74),
        (0.5, 0.52),
        18,
        36,
        rgb(0x58a0c8),
    );
    block(
        &mut c,
        axis,
        (0.32, 0.68),
        (0.5, 0.52),
        18,
        24,
        rgb(0xe8c838),
    );
    c.finish()
}
