//! Desks, a toilet, a basin and other furnishings, drawn with lit edges and a
//! dark outline.

use opendc_render::Rgba;
use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::lab::part;
use crate::paint::{Canvas, Drawing, Surface, rgb, shade};

/// How near a top's edge is picked out, in tiles.
const RIM: f32 = 0.045;

/// A box from `from` to `to` pixels up. Its top is bright with a brighter rim,
/// its left side is lit, its right side is in shade, and the top and bottom
/// rows of the sides are lighter and darker.
fn solid(
    canvas: &mut Canvas,
    axis: Axis,
    a: (f32, f32),
    b: (f32, f32),
    from: i32,
    to: i32,
    color: Rgba,
) {
    let footprint = part(axis, a, b);
    let (u0, u1, v0, v1) = footprint;
    canvas.extrude(footprint, from, to, |surface| {
        Some(match surface {
            Surface::Top { u, v } => {
                let near = (u - u0).min(u1 - u).min(v - v0).min(v1 - v);
                shade(color, if near < RIM { 134 } else { 116 })
            }
            Surface::Side { side, up, .. } => {
                let base = shade(color, if side == Side::Left { 100 } else { 74 });
                if up == to - 1 && to - from > 2 {
                    shade(base, 112)
                } else if up == from && from > 0 {
                    shade(base, 80)
                } else {
                    base
                }
            }
        })
    });
}

/// A thin dark line of a drawer or panel on a side facing the front.
fn front_line(canvas: &mut Canvas, axis: Axis, a: (f32, f32), b: f32, y: i32, color: Rgba) {
    solid(canvas, axis, a, (b, b + 0.02), y, y + 1, color);
}

/// A monitor on a stand: `a` is where it stands along the desk and `b` how far
/// back, and it faces the front.
fn monitor(canvas: &mut Canvas, axis: Axis, a: f32, b: f32, base: i32, screen: Rgba) {
    let frame = rgb(0x262b34);
    solid(
        canvas,
        axis,
        (a + 0.05, a + 0.17),
        (b, b + 0.1),
        base,
        base + 1,
        frame,
    );
    solid(
        canvas,
        axis,
        (a + 0.09, a + 0.13),
        (b + 0.02, b + 0.08),
        base + 1,
        base + 5,
        rgb(0x4a505c),
    );
    solid(
        canvas,
        axis,
        (a - 0.02, a + 0.24),
        (b - 0.02, b + 0.04),
        base + 4,
        base + 17,
        frame,
    );
    // The picture stands a little proud of the frame so it shows from the front.
    solid(
        canvas,
        axis,
        (a, a + 0.22),
        (b + 0.04, b + 0.1),
        base + 6,
        base + 15,
        screen,
    );
    solid(
        canvas,
        axis,
        (a + 0.03, a + 0.18),
        (b + 0.04, b + 0.1),
        base + 8,
        base + 9,
        shade(screen, 135),
    );
    solid(
        canvas,
        axis,
        (a + 0.03, a + 0.12),
        (b + 0.04, b + 0.1),
        base + 11,
        base + 12,
        shade(screen, 135),
    );
}

/// An office chair with a round-ish base, a seat and a back.
fn chair(canvas: &mut Canvas, axis: Axis, a: f32, b: f32, color: Rgba) {
    let metal = rgb(0x3a3f48);
    solid(
        canvas,
        axis,
        (a + 0.02, a + 0.22),
        (b + 0.08, b + 0.18),
        0,
        2,
        metal,
    );
    solid(
        canvas,
        axis,
        (a + 0.07, a + 0.17),
        (b + 0.03, b + 0.23),
        0,
        2,
        metal,
    );
    solid(
        canvas,
        axis,
        (a + 0.09, a + 0.15),
        (b + 0.1, b + 0.16),
        2,
        8,
        rgb(0x5a606c),
    );
    solid(canvas, axis, (a, a + 0.24), (b, b + 0.22), 8, 11, color);
    solid(
        canvas,
        axis,
        (a + 0.01, a + 0.23),
        (b + 0.18, b + 0.22),
        11,
        25,
        shade(color, 92),
    );
    solid(
        canvas,
        axis,
        (a + 0.03, a + 0.21),
        (b + 0.15, b + 0.18),
        14,
        22,
        shade(color, 112),
    );
}

/// A desk with a screen, a keyboard, a drawer unit and a chair pushed in.
pub fn office_desk(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let wood = rgb(0xc09a6a);
    let dark = rgb(0x4c4036);
    // The legs.
    solid(&mut c, axis, (0.62, 0.7), (0.2, 0.28), 0, 14, dark);
    solid(&mut c, axis, (0.82, 0.9), (0.62, 0.7), 0, 14, dark);
    solid(&mut c, axis, (0.62, 0.7), (0.62, 0.7), 0, 14, dark);
    solid(&mut c, axis, (0.82, 0.9), (0.2, 0.28), 0, 14, dark);
    // The drawer unit, with three drawers and handles.
    solid(&mut c, axis, (0.08, 0.38), (0.2, 0.7), 0, 14, rgb(0x8a6c4a));
    for y in [4, 9] {
        front_line(&mut c, axis, (0.1, 0.36), 0.7, y, rgb(0x4c3a28));
    }
    for y in [2, 7, 12] {
        solid(
            &mut c,
            axis,
            (0.2, 0.26),
            (0.7, 0.73),
            y,
            y + 1,
            rgb(0xe8d8a0),
        );
    }
    // The top, with a darker edge under it.
    solid(&mut c, axis, (0.08, 0.92), (0.18, 0.78), 12, 14, dark);
    solid(&mut c, axis, (0.06, 0.94), (0.16, 0.8), 14, 17, wood);
    // Things on it.
    solid(
        &mut c,
        axis,
        (0.44, 0.76),
        (0.54, 0.68),
        17,
        18,
        rgb(0xdadee4),
    );
    solid(
        &mut c,
        axis,
        (0.78, 0.84),
        (0.56, 0.64),
        17,
        18,
        rgb(0x3a3f48),
    );
    solid(
        &mut c,
        axis,
        (0.12, 0.28),
        (0.3, 0.5),
        17,
        18,
        rgb(0xf4f0e4),
    );
    solid(
        &mut c,
        axis,
        (0.14, 0.26),
        (0.34, 0.46),
        18,
        19,
        rgb(0xe4dccb),
    );
    solid(
        &mut c,
        axis,
        (0.3, 0.38),
        (0.58, 0.66),
        17,
        21,
        rgb(0xd25a44),
    );
    monitor(&mut c, axis, 0.5, 0.26, 17, rgb(0x78c8e8));
    chair(&mut c, axis, 0.48, 0.74, rgb(0x3c4c78));
    c.finish_outlined()
}

/// A lab desk of steel and pale laminate, with a laptop and a flask.
pub fn lab_desk(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let steel = rgb(0x6a7686);
    // A steel frame with a shelf near the floor.
    for end in [0.08, 0.86] {
        for side in [0.2, 0.7] {
            solid(
                &mut c,
                axis,
                (end, end + 0.06),
                (side, side + 0.06),
                0,
                14,
                steel,
            );
        }
    }
    solid(
        &mut c,
        axis,
        (0.1, 0.9),
        (0.22, 0.74),
        3,
        4,
        shade(steel, 90),
    );
    solid(
        &mut c,
        axis,
        (0.06, 0.94),
        (0.18, 0.78),
        14,
        16,
        shade(steel, 84),
    );
    solid(
        &mut c,
        axis,
        (0.04, 0.96),
        (0.14, 0.82),
        16,
        18,
        rgb(0xdce4e0),
    );
    // On the shelf: a box of supplies.
    solid(&mut c, axis, (0.2, 0.42), (0.34, 0.6), 4, 9, rgb(0xb88a4c));
    solid(&mut c, axis, (0.22, 0.4), (0.6, 0.62), 5, 8, rgb(0x8c6a38));
    // On the desk: a laptop, a flask and a notebook.
    solid(
        &mut c,
        axis,
        (0.3, 0.56),
        (0.4, 0.64),
        18,
        19,
        rgb(0x2c323c),
    );
    solid(
        &mut c,
        axis,
        (0.3, 0.56),
        (0.3, 0.38),
        19,
        30,
        rgb(0x2c323c),
    );
    solid(
        &mut c,
        axis,
        (0.32, 0.54),
        (0.38, 0.44),
        21,
        28,
        rgb(0x82e0a8),
    );
    solid(
        &mut c,
        axis,
        (0.36, 0.5),
        (0.38, 0.44),
        23,
        24,
        rgb(0xd8fff0),
    );
    solid(
        &mut c,
        axis,
        (0.7, 0.8),
        (0.42, 0.52),
        18,
        22,
        rgb(0xe8f4f8),
    );
    solid(
        &mut c,
        axis,
        (0.73, 0.77),
        (0.45, 0.49),
        22,
        26,
        rgb(0xe8f4f8),
    );
    solid(
        &mut c,
        axis,
        (0.71, 0.79),
        (0.43, 0.51),
        18,
        20,
        rgb(0x78d8a0),
    );
    solid(
        &mut c,
        axis,
        (0.12, 0.26),
        (0.5, 0.7),
        18,
        19,
        rgb(0xd8cc7c),
    );
    // A stool.
    solid(&mut c, axis, (0.54, 0.7), (0.86, 1.0), 0, 2, rgb(0x3a3f48));
    solid(
        &mut c,
        axis,
        (0.59, 0.65),
        (0.91, 0.95),
        2,
        8,
        rgb(0x5a606c),
    );
    solid(
        &mut c,
        axis,
        (0.52, 0.72),
        (0.84, 1.02),
        8,
        11,
        rgb(0x3c8a78),
    );
    c.finish_outlined()
}

/// A reception desk: a panelled counter, a raised ledge and a small screen.
pub fn lobby_desk(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let body = rgb(0x3e4c60);
    let wood = rgb(0xb08a5c);
    let top = rgb(0xece0c4);
    solid(&mut c, axis, (0.06, 0.94), (0.3, 0.88), 0, 14, body);
    // The inset wooden panels on the front, and a plinth.
    for (x0, x1) in [(0.12, 0.46), (0.54, 0.88)] {
        solid(&mut c, axis, (x0, x1), (0.88, 0.91), 3, 12, wood);
        solid(
            &mut c,
            axis,
            (x0 + 0.04, x1 - 0.04),
            (0.91, 0.92),
            5,
            10,
            shade(wood, 118),
        );
    }
    solid(&mut c, axis, (0.08, 0.92), (0.88, 0.9), 0, 2, rgb(0x232b36));
    // The counter, overhanging, and the raised ledge along the visitor's side.
    solid(&mut c, axis, (0.04, 0.96), (0.26, 0.94), 14, 17, top);
    solid(
        &mut c,
        axis,
        (0.04, 0.96),
        (0.8, 0.94),
        17,
        20,
        shade(top, 94),
    );
    // A name plate on the ledge's face.
    solid(
        &mut c,
        axis,
        (0.4, 0.6),
        (0.94, 0.95),
        17,
        19,
        rgb(0xd8b848),
    );
    // A screen, a bell and a pad.
    solid(
        &mut c,
        axis,
        (0.56, 0.8),
        (0.34, 0.5),
        17,
        18,
        rgb(0x2c323c),
    );
    solid(
        &mut c,
        axis,
        (0.64, 0.72),
        (0.38, 0.44),
        18,
        23,
        rgb(0x4a505c),
    );
    solid(
        &mut c,
        axis,
        (0.56, 0.8),
        (0.36, 0.4),
        22,
        32,
        rgb(0x262b34),
    );
    solid(
        &mut c,
        axis,
        (0.58, 0.78),
        (0.4, 0.41),
        24,
        30,
        rgb(0x78c8e8),
    );
    solid(
        &mut c,
        axis,
        (0.16, 0.26),
        (0.5, 0.6),
        17,
        19,
        rgb(0xe0b83c),
    );
    solid(
        &mut c,
        axis,
        (0.18, 0.24),
        (0.52, 0.58),
        19,
        20,
        rgb(0xf4d870),
    );
    solid(
        &mut c,
        axis,
        (0.3, 0.46),
        (0.46, 0.66),
        17,
        18,
        rgb(0xf4f0e4),
    );
    c.finish_outlined()
}

/// A round café table with a cup and a book on it.
pub fn table(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let wood = rgb(0xd0aa78);
    solid(&mut c, axis, (0.3, 0.7), (0.3, 0.7), 0, 2, rgb(0x5a4c40));
    solid(
        &mut c,
        axis,
        (0.44, 0.56),
        (0.44, 0.56),
        2,
        12,
        rgb(0x6c5a48),
    );
    // A top with its corners taken off.
    solid(&mut c, axis, (0.1, 0.9), (0.2, 0.8), 12, 15, wood);
    solid(&mut c, axis, (0.2, 0.8), (0.1, 0.9), 12, 15, wood);
    solid(
        &mut c,
        axis,
        (0.14, 0.86),
        (0.14, 0.86),
        15,
        16,
        shade(wood, 106),
    );
    solid(
        &mut c,
        axis,
        (0.2, 0.42),
        (0.28, 0.46),
        16,
        17,
        rgb(0xb8483c),
    );
    solid(
        &mut c,
        axis,
        (0.22, 0.4),
        (0.3, 0.44),
        17,
        18,
        rgb(0xf0e8d4),
    );
    solid(
        &mut c,
        axis,
        (0.58, 0.74),
        (0.5, 0.66),
        16,
        17,
        rgb(0xe8e8e4),
    );
    solid(
        &mut c,
        axis,
        (0.62, 0.7),
        (0.54, 0.62),
        17,
        20,
        rgb(0xf4f4f0),
    );
    solid(
        &mut c,
        axis,
        (0.63, 0.69),
        (0.55, 0.61),
        19,
        20,
        rgb(0x5a3a28),
    );
    c.finish_outlined()
}

/// A toilet: a bowl with a seat, and a cistern behind it with a flush button.
pub fn toilet(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let white = rgb(0xf2f2ee);
    let grey = rgb(0xc8ced6);
    // The bowl on its base, and the seat.
    solid(
        &mut c,
        axis,
        (0.36, 0.64),
        (0.4, 0.62),
        0,
        7,
        shade(white, 92),
    );
    solid(&mut c, axis, (0.28, 0.72), (0.3, 0.86), 7, 16, white);
    solid(&mut c, axis, (0.26, 0.74), (0.28, 0.88), 16, 18, grey);
    solid(
        &mut c,
        axis,
        (0.34, 0.66),
        (0.36, 0.78),
        17,
        18,
        rgb(0x6aa0c8),
    );
    // The cistern against the wall, with a lid and a button.
    solid(&mut c, axis, (0.3, 0.7), (0.1, 0.3), 8, 30, white);
    solid(&mut c, axis, (0.28, 0.72), (0.08, 0.32), 30, 33, grey);
    solid(
        &mut c,
        axis,
        (0.46, 0.54),
        (0.16, 0.24),
        33,
        35,
        rgb(0xb8bcc4),
    );
    c.finish_outlined()
}

/// A pedestal basin with a bright tap.
pub fn sink(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let white = rgb(0xf2f2ee);
    solid(&mut c, axis, (0.4, 0.6), (0.3, 0.46), 0, 18, rgb(0xd4d8dc));
    solid(&mut c, axis, (0.3, 0.7), (0.26, 0.5), 0, 3, rgb(0xc4c8cc));
    solid(&mut c, axis, (0.2, 0.8), (0.12, 0.66), 18, 27, white);
    solid(
        &mut c,
        axis,
        (0.28, 0.72),
        (0.2, 0.58),
        26,
        27,
        rgb(0x78b8f0),
    );
    // The splashback and the tap.
    solid(&mut c, axis, (0.2, 0.8), (0.06, 0.12), 18, 36, white);
    solid(
        &mut c,
        axis,
        (0.46, 0.54),
        (0.12, 0.2),
        27,
        36,
        rgb(0xc8ccd4),
    );
    solid(
        &mut c,
        axis,
        (0.46, 0.54),
        (0.12, 0.34),
        34,
        36,
        rgb(0xc8ccd4),
    );
    solid(
        &mut c,
        axis,
        (0.3, 0.36),
        (0.12, 0.18),
        27,
        31,
        rgb(0x6aa0e0),
    );
    solid(
        &mut c,
        axis,
        (0.64, 0.7),
        (0.12, 0.18),
        27,
        31,
        rgb(0xe06a5a),
    );
    c.finish_outlined()
}

/// A framed poster of a sunset on a standing frame.
pub fn poster(axis: Axis) -> Drawing {
    let mut c = Canvas::new();
    let frame = rgb(0x4c3a2c);
    solid(
        &mut c,
        axis,
        (0.26, 0.74),
        (0.38, 0.62),
        0,
        2,
        rgb(0x3a2e24),
    );
    solid(&mut c, axis, (0.46, 0.54), (0.44, 0.56), 2, 12, frame);
    solid(&mut c, axis, (0.1, 0.9), (0.4, 0.5), 12, 44, frame);
    solid(
        &mut c,
        axis,
        (0.16, 0.84),
        (0.5, 0.56),
        15,
        41,
        rgb(0xf4ecd4),
    );
    // The picture: sky, a sun, hills and water.
    solid(&mut c, axis, (0.2, 0.8), (0.56, 0.6), 18, 38, rgb(0xf0a060));
    solid(&mut c, axis, (0.2, 0.8), (0.56, 0.6), 30, 38, rgb(0x6aa8d8));
    solid(&mut c, axis, (0.4, 0.6), (0.6, 0.64), 27, 33, rgb(0xf8e060));
    solid(&mut c, axis, (0.2, 0.6), (0.6, 0.64), 18, 26, rgb(0x4c8a58));
    solid(&mut c, axis, (0.5, 0.8), (0.6, 0.64), 18, 22, rgb(0x3c6ca8));
    c.finish_outlined()
}
