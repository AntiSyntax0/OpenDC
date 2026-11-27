//! A fixed demonstration lot, standing in until campus construction exists.

use opendc_render::Frame;
use opendc_render::iso::{Camera, MapSize, Rotation, TILE_H, TILE_W, project};

use crate::art::{self, Sprites};

pub const MAP: MapSize = MapSize {
    width: 24,
    height: 24,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ground {
    Grass,
    Concrete,
    Floor,
}

fn ground_at((x, y): (i32, i32)) -> Ground {
    if (6..18).contains(&x) && (7..17).contains(&y) {
        Ground::Floor
    } else if (4..20).contains(&x) && (5..21).contains(&y) {
        Ground::Concrete
    } else {
        Ground::Grass
    }
}

/// Facing of the rack on a tile, if any: 0 is +x, 1 is +y, 2 is -x, 3 is -y.
/// The two rows stand back to back around a hot aisle. One lone rack faces
/// sideways, which makes view rotation easy to check.
fn rack_at((x, y): (i32, i32)) -> Option<u8> {
    match (x, y) {
        (8..=14, 10) => Some(3),
        (8..=14, 12) => Some(1),
        (16, 15) => Some(0),
        _ => None,
    }
}

pub fn default_camera(zoom: u32) -> Camera {
    Camera {
        center: (12.0, 12.0),
        rotation: Rotation::default(),
        zoom,
    }
}

/// Builds the draw list for the visible part of the lot.
pub fn build_frame(
    sprites: &Sprites,
    camera: &Camera,
    viewport: (u32, u32),
    hover: Option<(i32, i32)>,
) -> Frame {
    let mut frame = Frame::new(art::BACKGROUND, camera.zoom);
    let (ox, oy) = camera.offset(MAP, viewport);
    let view_w = viewport.0.div_ceil(camera.zoom) as i32;
    let view_h = viewport.1.div_ceil(camera.zoom) as i32;

    // Painter's order: tiles farther from the viewer first.
    let mut tiles: Vec<((i32, i32), (i32, i32))> = (0..MAP.height)
        .flat_map(|y| (0..MAP.width).map(move |x| (x, y)))
        .map(|tile| (MAP.rotate_tile(camera.rotation, tile), tile))
        .collect();
    tiles.sort_by_key(|&((u, v), _)| (u + v, u));

    // Top-left corner of the tile's bounding box on screen.
    let place = |(u, v): (i32, i32)| {
        let (sx, sy) = project((u as f32, v as f32));
        (sx as i32 + ox - TILE_W / 2, sy as i32 + oy)
    };
    let visible = |(x, y): (i32, i32)| {
        x + TILE_W > 0 && x < view_w && y + TILE_H > 0 && y - art::RACK_HEIGHT < view_h
    };

    for &(rotated, tile) in &tiles {
        let (x, y) = place(rotated);
        if visible((x, y)) {
            let sprite = match ground_at(tile) {
                Ground::Grass => sprites.grass,
                Ground::Concrete => sprites.concrete,
                Ground::Floor => sprites.floor,
            };
            frame.draw(sprite, x, y);
        }
    }
    for &(rotated, tile) in &tiles {
        let (x, y) = place(rotated);
        if !visible((x, y)) {
            continue;
        }
        // The marker lies on the floor, so racks in front cover it.
        if hover == Some(tile) {
            frame.draw(sprites.highlight, x, y);
        }
        if let Some(facing) = rack_at(tile) {
            let seen = (facing + camera.rotation.quarter_turns()) % 4;
            frame.draw(sprites.racks[usize::from(seen)], x, y - art::RACK_HEIGHT);
        }
    }
    frame
}
