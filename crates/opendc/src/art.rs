//! Placeholder sprites for the foundation milestone, drawn in code. The M1
//! sprite generator will replace these with PNG files in the base mod.

use opendc_render::iso::{TILE_H, TILE_W};
use opendc_render::{Atlas, AtlasBuilder, Image, Rgba, SpriteId};

const fn rgb(hex: u32) -> Rgba {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

pub const BACKGROUND: Rgba = rgb(0x10141c);

const GRASS: [Rgba; 3] = [rgb(0x4a7c30), rgb(0x528634), rgb(0x3f6d2a)];
const CONCRETE: [Rgba; 3] = [rgb(0x8c8c84), rgb(0x94948c), rgb(0x6c6c66)];
const FLOOR: [Rgba; 3] = [rgb(0xb4b8bc), rgb(0xbcc0c4), rgb(0x7c8288)];
const HIGHLIGHT: Rgba = rgb(0xfcfc80);

const RACK_TOP: Rgba = rgb(0x5c6470);
const RACK_LEFT: Rgba = rgb(0x343a44);
const RACK_RIGHT: Rgba = rgb(0x242830);
const RACK_EDGE: Rgba = rgb(0x101216);
const BEZEL: Rgba = rgb(0x6c7684);
const LED_GREEN: Rgba = rgb(0x50f070);
const LED_AMBER: Rgba = rgb(0xf8b030);
const CABLE_BLUE: Rgba = rgb(0x3878e0);
const CABLE_YELLOW: Rgba = rgb(0xe8d040);

/// Height of a rack sprite above its floor tile, in art pixels.
pub const RACK_HEIGHT: i32 = 44;
/// How far a rack is inset from the tile edges, in tiles.
const INSET: f32 = 0.15;

pub struct Sprites {
    pub grass: SpriteId,
    pub concrete: SpriteId,
    pub floor: SpriteId,
    pub highlight: SpriteId,
    /// Indexed by the rack's facing after view rotation.
    pub racks: [SpriteId; 4],
}

/// Tile-local coordinates of a pixel center, for a tile whose top corner is at
/// `(TILE_W / 2, 0)`.
fn tile_uv(x: u32, y: f32) -> (f32, f32) {
    let sx = x as f32 + 0.5 - (TILE_W / 2) as f32;
    opendc_render::iso::unproject((sx, y + 0.5))
}

fn inside(u: f32, v: f32, inset: f32) -> bool {
    (inset..1.0 - inset).contains(&u) && (inset..1.0 - inset).contains(&v)
}

/// A flat diamond tile. `colors` are the two speckle shades and the edge.
fn ground(colors: [Rgba; 3], speckle: u32) -> Image {
    let mut image = Image::new(TILE_W as u32, TILE_H as u32);
    for y in 0..TILE_H as u32 {
        for x in 0..TILE_W as u32 {
            let (u, v) = tile_uv(x, y as f32);
            if !inside(u, v, 0.0) {
                continue;
            }
            let noise = (x * 7 + y * 13 + x * y * 3) % speckle;
            let color = if u < 1.0 / 32.0 || v < 1.0 / 32.0 {
                colors[2]
            } else if noise == 0 {
                colors[1]
            } else {
                colors[0]
            };
            image.put(x, y, color);
        }
    }
    image
}

fn highlight() -> Image {
    let mut image = Image::new(TILE_W as u32, TILE_H as u32);
    for y in 0..TILE_H as u32 {
        for x in 0..TILE_W as u32 {
            let (u, v) = tile_uv(x, y as f32);
            if inside(u, v, 0.0) && !inside(u, v, 0.07) {
                image.put(x, y, HIGHLIGHT);
            }
        }
    }
    image
}

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Front,
    Back,
    Side,
}

/// Color of a rack face. `across` runs 0..1 along the face and `down` counts
/// pixels from its top edge.
fn face_color(face: Face, base: Rgba, across: f32, down: i32) -> Rgba {
    if !(0.06..0.94).contains(&across) || !(2..RACK_HEIGHT - 2).contains(&down) {
        return RACK_EDGE;
    }
    let slot = down / 4;
    let line = down % 4;
    match face {
        Face::Side => base,
        // Server bezels with status lights.
        Face::Front if line == 0 => RACK_EDGE,
        Face::Front if line == 2 && (0.14..0.20).contains(&across) => {
            if slot % 5 == 3 {
                LED_AMBER
            } else {
                LED_GREEN
            }
        }
        Face::Front if line == 2 && (0.30..0.84).contains(&across) => BEZEL,
        Face::Front => base,
        // Cable runs.
        Face::Back if (0.18..0.26).contains(&across) => CABLE_BLUE,
        Face::Back if (0.72..0.80).contains(&across) => CABLE_YELLOW,
        Face::Back if line == 1 && (0.34..0.64).contains(&across) => BEZEL,
        Face::Back => base,
    }
}

/// A rack whose front points in view direction `facing`: 0 is down-right, 1 is
/// down-left, and 2 and 3 are hidden.
fn rack(facing: u8) -> Image {
    let face = |direction: u8| {
        if facing == direction {
            Face::Front
        } else if facing == (direction + 2) % 4 {
            Face::Back
        } else {
            Face::Side
        }
    };
    let (right, left) = (face(0), face(1));
    let mut image = Image::new(TILE_W as u32, (TILE_H + RACK_HEIGHT) as u32);
    for x in 0..TILE_W as u32 {
        for y in 0..(TILE_H + RACK_HEIGHT) as u32 {
            // The top is the footprint diamond raised by the rack height.
            let (u, v) = tile_uv(x, y as f32);
            if inside(u, v, INSET) {
                let rim = !inside(u, v, INSET + 0.04);
                image.put(x, y, if rim { RACK_EDGE } else { RACK_TOP });
                continue;
            }
            // Otherwise find the highest point of a side face on this pixel:
            // the footprint pixel `down` rows further up the column.
            for down in 1..=RACK_HEIGHT {
                let base_y = y as f32 - down as f32;
                let (u, v) = tile_uv(x, base_y);
                if !inside(u, v, INSET) {
                    continue;
                }
                let span = 1.0 - 2.0 * INSET;
                let color = if (x as i32) < TILE_W / 2 {
                    face_color(left, RACK_LEFT, (u - INSET) / span, down - 1)
                } else {
                    face_color(right, RACK_RIGHT, (v - INSET) / span, down - 1)
                };
                image.put(x, y, color);
                break;
            }
        }
    }
    image
}

pub fn build() -> anyhow::Result<(Atlas, Sprites)> {
    let mut atlas = AtlasBuilder::default();
    let sprites = Sprites {
        grass: atlas.add(ground(GRASS, 11)),
        concrete: atlas.add(ground(CONCRETE, 17)),
        floor: atlas.add(ground(FLOOR, 29)),
        highlight: atlas.add(highlight()),
        racks: std::array::from_fn(|facing| atlas.add(rack(facing as u8))),
    };
    Ok((atlas.build(512)?, sprites))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_tiles_tessellate_without_gaps_or_overlap() {
        let tile = ground(GRASS, 11);
        // Neighbors on the isometric lattice are offset by half a tile.
        let origins = [(0, 0), (32, 16), (-32, 16), (0, 32)];
        for y in 16..48 {
            for x in 16..48 {
                let covering = origins
                    .iter()
                    .filter(|&&(ox, oy)| {
                        let (lx, ly) = (x - ox, y - oy);
                        (0..TILE_W).contains(&lx)
                            && (0..TILE_H).contains(&ly)
                            && tile.get(lx as u32, ly as u32)[3] != 0
                    })
                    .count();
                assert_eq!(covering, 1, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn every_visible_rack_facing_looks_different() {
        let images: Vec<_> = (0..4).map(rack).collect();
        for a in 0..4 {
            for b in a + 1..4 {
                assert_ne!(images[a], images[b], "{a} and {b}");
            }
        }
    }

    #[test]
    fn all_sprites_fit_the_atlas() {
        assert!(build().is_ok());
    }
}
