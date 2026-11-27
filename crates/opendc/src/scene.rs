//! Drawing a lot: ground, walls, racks and scenery.

use opendc_render::iso::{Axis, Camera, Edge, MapSize, Rotation, TILE_H, TILE_W, project};
use opendc_render::rack::{self, Side};
use opendc_render::{Frame, Rgba, WHITE, modulate};

use crate::art::{self, Sprites, WallLook};
use crate::daylight::Light;
use crate::demo::{self, Ground, Installed, Object, Status};

pub const MAP: MapSize = demo::MAP;

/// Pixels that anything on a tile may reach above it or beside it.
const REACH_UP: i32 = 72;
const REACH_SIDE: i32 = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WallMode {
    /// Walls that would hide the inside of a room are cut down.
    #[default]
    Cutaway,
    Full,
    Hidden,
}

impl WallMode {
    pub fn next(self) -> Self {
        match self {
            Self::Cutaway => Self::Full,
            Self::Full => Self::Hidden,
            Self::Hidden => Self::Cutaway,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Cutaway => "cutaway",
            Self::Full => "full",
            Self::Hidden => "hidden",
        }
    }
}

/// How the lot is being looked at.
#[derive(Clone, Copy)]
pub struct View {
    pub walls: WallMode,
    pub light: Light,
    /// Drives blinking lights. It is real time, not game time.
    pub animation_ms: u64,
    pub hover: Option<(i32, i32)>,
}

pub fn default_camera(zoom: u32) -> Camera {
    Camera {
        center: (12.0, 12.0),
        rotation: Rotation::default(),
        zoom,
    }
}

/// Whether to draw a wall low, given the edge as the viewer sees it. The
/// viewer is on the side with larger coordinates, so a wall is in the way when
/// the tile behind it is indoors.
fn cut_down(mode: WallMode, behind_is_indoors: bool) -> bool {
    mode == WallMode::Cutaway && behind_is_indoors
}

const GREEN: Rgba = [96, 255, 96, 255];
const AMBER: Rgba = [255, 184, 40, 255];
const RED: Rgba = [255, 64, 48, 255];
const BLUE: Rgba = [96, 190, 255, 255];

/// A repeatable pseudo-random number.
fn scramble(a: u64, b: u64) -> u64 {
    let mut n = a
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(b.wrapping_mul(0xbf58_476d_1ce4_e5b9));
    n ^= n >> 31;
    n = n.wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ (n >> 29)
}

/// The lights of one piece of equipment as `(column, color)`, in its middle
/// rack unit.
fn lights(unit: &Installed, rear: bool, width: usize, seed: u64, ms: u64) -> Vec<(usize, Rgba)> {
    if unit.status == Status::Off {
        return Vec::new();
    }
    // Each light flickers on its own schedule.
    let busy = |light: u64| !scramble(seed + light, ms / 130).is_multiple_of(3);
    let slow_blink = (ms / 450).is_multiple_of(2);
    let mut out = Vec::new();
    if unit.kind.is_server() {
        match unit.status {
            Status::Fault if slow_blink => out.push((1, RED)),
            Status::Fault => {}
            Status::Warning => out.push((1, AMBER)),
            _ => out.push((1, GREEN)),
        }
        if unit.status != Status::Fault && busy(0) {
            out.push((2, BLUE));
        }
        if rear {
            // One light on each power supply.
            out.extend([(width - 7, GREEN), (width - 3, GREEN)]);
        }
    } else if unit.kind == art::UnitKind::Switch {
        let (first, step) = if rear { (4, 4) } else { (3, 2) };
        for (port, column) in (first..width - 1).step_by(step).enumerate() {
            if busy(port as u64 + 1) {
                let color = match unit.status {
                    Status::Fault => RED,
                    Status::Warning if port % 3 == 0 => AMBER,
                    _ => GREEN,
                };
                out.push((column, color));
            }
        }
    }
    out
}

struct Painter<'a> {
    sprites: &'a Sprites,
    view: View,
    frame: Frame,
}

impl Painter<'_> {
    fn lit(&mut self, sprite: art::Placed, at: (i32, i32)) {
        sprite.draw(&mut self.frame, at, self.view.light.ambient);
    }

    /// `facing` is the rack's front in view space.
    fn rack(&mut self, at: (i32, i32), facing: u8, contents: &[Installed], seed: u64) {
        self.lit(self.sprites.racks[usize::from(facing)], at);
        // The one visible face that has equipment on it.
        let (side, rear) = match facing {
            0 => (Side::Right, false),
            1 => (Side::Left, false),
            2 => (Side::Right, true),
            _ => (Side::Left, true),
        };
        let columns = rack::face(side);
        let width = rack::inner_width(side);
        // Equipment is dimmed less than its surroundings, as if lit by indoor
        // lighting.
        let ambient = self.view.light.ambient;
        let softened: Rgba = std::array::from_fn(|i| ((u16::from(ambient[i]) + 255) / 2) as u8);
        for unit in contents {
            let (x, y) = at;
            let raised = (x, y - i32::from(unit.bottom));
            self.sprites.unit(unit.kind, rear, unit.height, side).draw(
                &mut self.frame,
                raised,
                softened,
            );
            let middle = i32::from(unit.bottom) + i32::from(unit.height - 1) / 2;
            let seed = scramble(seed, u64::from(unit.bottom));
            for (column, color) in lights(unit, rear, width, seed, self.view.animation_ms) {
                let (dx, dy) = rack::unit_pixel(&columns, column, middle);
                // Lights glow, so the time of day does not dim them.
                self.sprites
                    .led
                    .draw(&mut self.frame, (x + dx, y + dy), color);
            }
        }
    }

    fn wall(&mut self, at: (i32, i32), look: WallLook) {
        self.lit(self.sprites.wall(look), at);
    }
}

/// Builds the draw list for the visible part of the lot.
pub fn build_frame(
    sprites: &Sprites,
    lot: &demo::Lot,
    camera: &Camera,
    viewport: (u32, u32),
    view: View,
) -> Frame {
    let background = modulate(art::BACKGROUND, view.light.ambient);
    let mut painter = Painter {
        sprites,
        view,
        frame: Frame::new(background, camera.zoom),
    };
    let rotation = camera.rotation;
    let (ox, oy) = camera.offset(MAP, viewport);
    let view_w = viewport.0.div_ceil(camera.zoom) as i32;
    let view_h = viewport.1.div_ceil(camera.zoom) as i32;
    let size = MAP.rotated(rotation);

    // Screen position of a view-space tile's top corner.
    let place = |(u, v): (i32, i32)| {
        let (sx, sy) = project((u as f32, v as f32));
        (sx as i32 + ox, sy as i32 + oy)
    };
    let visible = |(x, y): (i32, i32)| {
        let reach = TILE_W / 2 + REACH_SIDE;
        x + reach > 0 && x - reach < view_w && y + TILE_H + REACH_UP > 0 && y - REACH_UP < view_h
    };

    // Everything indexed by view-space position, for painter's order.
    let tiles = (0..MAP.height).flat_map(|y| (0..MAP.width).map(move |x| (x, y)));
    let mut seen: Vec<((i32, i32), (i32, i32))> = tiles
        .map(|tile| (MAP.rotate_tile(rotation, tile), tile))
        .collect();
    seen.sort_unstable();
    let tile_at = |(u, v): (i32, i32)| {
        let index = seen.binary_search_by_key(&(u, v), |&(r, _)| r).ok()?;
        Some(seen[index].1)
    };
    let mut walls: Vec<(Edge, bool)> = lot
        .walls
        .iter()
        .map(|&(edge, door)| (MAP.rotate_edge(rotation, edge), door))
        .collect();
    walls.sort_unstable();

    // Far tiles first. There is one extra row and column for the walls along
    // the near edges of the map.
    let mut order: Vec<(i32, i32)> = (0..=size.height)
        .flat_map(|v| (0..=size.width).map(move |u| (u, v)))
        .collect();
    order.sort_by_key(|&(u, v)| (u + v, u));

    // The ground and the light on it lie under everything else.
    for &spot in &order {
        let at = place(spot);
        if let Some(tile) = tile_at(spot)
            && visible(at)
        {
            let sprite = match lot.ground(tile) {
                Ground::Grass => sprites.grass[demo::grass_variant(tile)],
                Ground::Concrete => sprites.concrete,
                Ground::Asphalt => sprites.asphalt,
                Ground::Floor => sprites.floor,
            };
            painter.lit(sprite, at);
        }
    }
    if view.light.lamps > 0 {
        for &spot in &order {
            let at = place(spot);
            let lamp = tile_at(spot).is_some_and(|t| lot.object(t) == Some(&Object::Lamp));
            if lamp && visible(at) {
                sprites
                    .lamp_glow
                    .draw(&mut painter.frame, at, [255, 255, 255, view.light.lamps]);
            }
        }
    }

    for &spot in &order {
        let at = place(spot);
        if !visible(at) {
            continue;
        }
        // The walls along this tile's two far edges.
        if view.walls != WallMode::Hidden {
            for axis in [Axis::X, Axis::Y] {
                let edge = Edge {
                    x: spot.0,
                    y: spot.1,
                    axis,
                };
                let Ok(index) = walls.binary_search_by_key(&edge, |&(seen, _)| seen) else {
                    continue;
                };
                let (_, door) = walls[index];
                let behind =
                    tile_at(edge.tiles()[0]).is_some_and(|t| lot.ground(t) == Ground::Floor);
                let low = cut_down(view.walls, behind);
                painter.wall(at, WallLook { axis, low, door });
            }
        }
        let Some(tile) = tile_at(spot) else {
            continue;
        };
        // The marker lies on the floor, so things in front cover it.
        if view.hover == Some(tile) {
            sprites.highlight.draw(&mut painter.frame, at, WHITE);
        }
        match lot.object(tile) {
            Some(Object::Rack { facing, contents }) => {
                let facing = (facing + rotation.quarter_turns()) % 4;
                let seed = scramble(tile.0 as u64, tile.1 as u64);
                painter.rack(at, facing, contents, seed);
            }
            Some(&Object::Tree(kind)) => painter.lit(sprites.trees[kind], at),
            Some(Object::Lamp) => {
                painter.lit(sprites.lamp_post, at);
                if view.light.lamps > 0 {
                    sprites.lamp_light.draw(
                        &mut painter.frame,
                        at,
                        [255, 255, 255, view.light.lamps],
                    );
                }
            }
            None => {}
        }
    }
    painter.frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::UnitKind;

    #[test]
    fn only_the_cutaway_mode_lowers_walls_that_are_in_the_way() {
        assert!(cut_down(WallMode::Cutaway, true));
        assert!(!cut_down(WallMode::Cutaway, false));
        assert!(!cut_down(WallMode::Full, true));
    }

    #[test]
    fn the_wall_key_cycles_through_every_mode() {
        let mode = WallMode::default();
        assert_eq!(mode.next().next().next(), mode);
        assert_ne!(mode.next(), mode.next().next());
    }

    #[test]
    fn lights_show_the_state_and_stay_on_the_equipment() {
        let width = rack::inner_width(Side::Left);
        let unit = |kind, status| Installed {
            bottom: 0,
            height: 1,
            kind,
            status,
        };
        for kind in UnitKind::ALL {
            for rear in [false, true] {
                for ms in (0..3000).step_by(70) {
                    let on = lights(&unit(kind, Status::Ok), rear, width, 7, ms);
                    assert!(on.iter().all(|&(c, color)| c < width && color != RED));
                    assert!(lights(&unit(kind, Status::Off), rear, width, 7, ms).is_empty());
                }
            }
        }
        let fault = unit(UnitKind::ServerSff, Status::Fault);
        assert_eq!(lights(&fault, false, width, 7, 0), [(1, RED)]);
        assert!(lights(&fault, false, width, 7, 500).is_empty());
    }
}
