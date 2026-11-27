//! 2:1 isometric math with four view rotations.
//!
//! World coordinates are measured in tiles: tile `(x, y)` covers
//! `x..x+1` by `y..y+1`. "Art pixels" are unzoomed sprite pixels.

/// Width of a ground tile in art pixels.
pub const TILE_W: i32 = 64;
/// Height of a ground tile in art pixels.
pub const TILE_H: i32 = 32;

const HALF_W: f32 = (TILE_W / 2) as f32;
const HALF_H: f32 = (TILE_H / 2) as f32;

/// A quarter-turn view rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rotation(u8);

impl Rotation {
    pub const fn new(quarter_turns: u8) -> Self {
        Self(quarter_turns % 4)
    }

    pub const fn quarter_turns(self) -> u8 {
        self.0
    }

    pub const fn clockwise(self) -> Self {
        Self::new(self.0 + 1)
    }

    pub const fn counter_clockwise(self) -> Self {
        Self::new(self.0 + 3)
    }
}

/// The line between two tiles, named after the tile on its larger side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub x: i32,
    pub y: i32,
    pub axis: Axis,
}

/// The direction an [`Edge`] runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Axis {
    /// From `(x, y)` to `(x + 1, y)`, between tiles `(x, y - 1)` and `(x, y)`.
    X,
    /// From `(x, y)` to `(x, y + 1)`, between tiles `(x - 1, y)` and `(x, y)`.
    Y,
}

impl Edge {
    /// The tiles on the smaller and larger side.
    pub fn tiles(self) -> [(i32, i32); 2] {
        let before = match self.axis {
            Axis::X => (self.x, self.y - 1),
            Axis::Y => (self.x - 1, self.y),
        };
        [before, (self.x, self.y)]
    }
}

/// Size of a map in tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapSize {
    pub width: i32,
    pub height: i32,
}

impl MapSize {
    pub fn contains(self, tile: (i32, i32)) -> bool {
        (0..self.width).contains(&tile.0) && (0..self.height).contains(&tile.1)
    }

    /// World coordinates to rotated view coordinates.
    pub fn rotate(self, rotation: Rotation, (x, y): (f32, f32)) -> (f32, f32) {
        let (w, h) = (self.width as f32, self.height as f32);
        match rotation.quarter_turns() {
            0 => (x, y),
            1 => (h - y, x),
            2 => (w - x, h - y),
            _ => (y, w - x),
        }
    }

    /// Inverse of [`MapSize::rotate`].
    pub fn unrotate(self, rotation: Rotation, (u, v): (f32, f32)) -> (f32, f32) {
        let (w, h) = (self.width as f32, self.height as f32);
        match rotation.quarter_turns() {
            0 => (u, v),
            1 => (v, h - u),
            2 => (w - u, h - v),
            _ => (w - v, u),
        }
    }

    /// The size of the map as seen at a rotation.
    pub fn rotated(self, rotation: Rotation) -> MapSize {
        if rotation.quarter_turns().is_multiple_of(2) {
            self
        } else {
            MapSize {
                width: self.height,
                height: self.width,
            }
        }
    }

    /// The view-space edge occupied by a world edge.
    pub fn rotate_edge(self, rotation: Rotation, edge: Edge) -> Edge {
        let end = match edge.axis {
            Axis::X => (edge.x + 1, edge.y),
            Axis::Y => (edge.x, edge.y + 1),
        };
        let corner = |(x, y): (i32, i32)| {
            let (u, v) = self.rotate(rotation, (x as f32, y as f32));
            (u.round() as i32, v.round() as i32)
        };
        let (a, b) = (corner((edge.x, edge.y)), corner(end));
        Edge {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            axis: if a.1 == b.1 { Axis::X } else { Axis::Y },
        }
    }

    /// The view-space tile occupied by a world tile.
    pub fn rotate_tile(self, rotation: Rotation, (x, y): (i32, i32)) -> (i32, i32) {
        let (u, v) = self.rotate(rotation, (x as f32 + 0.5, y as f32 + 0.5));
        (u.floor() as i32, v.floor() as i32)
    }
}

/// View coordinates (tiles) to art pixels.
pub fn project((u, v): (f32, f32)) -> (f32, f32) {
    ((u - v) * HALF_W, (u + v) * HALF_H)
}

/// Art pixels to view coordinates (tiles).
pub fn unproject((sx, sy): (f32, f32)) -> (f32, f32) {
    let a = sx / HALF_W;
    let b = sy / HALF_H;
    ((b + a) / 2.0, (b - a) / 2.0)
}

/// What part of the map is on screen.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// World point shown at the middle of the viewport.
    pub center: (f32, f32),
    pub rotation: Rotation,
    /// Integer screen pixels per art pixel.
    pub zoom: u32,
}

impl Camera {
    pub const MIN_ZOOM: u32 = 1;
    pub const MAX_ZOOM: u32 = 8;

    /// Offset added to projected art pixels to get viewport art pixels. It is
    /// whole-numbered so that sprites stay on the pixel grid.
    pub fn offset(&self, map: MapSize, viewport: (u32, u32)) -> (i32, i32) {
        let (cx, cy) = project(map.rotate(self.rotation, self.center));
        let zoom = self.zoom as f32;
        (
            (viewport.0 as f32 / zoom / 2.0 - cx).round() as i32,
            (viewport.1 as f32 / zoom / 2.0 - cy).round() as i32,
        )
    }

    /// World point under a position given in physical screen pixels.
    pub fn screen_to_world(
        &self,
        map: MapSize,
        viewport: (u32, u32),
        pos: (f32, f32),
    ) -> (f32, f32) {
        let (ox, oy) = self.offset(map, viewport);
        let zoom = self.zoom as f32;
        let art = (pos.0 / zoom - ox as f32, pos.1 / zoom - oy as f32);
        map.unrotate(self.rotation, unproject(art))
    }

    pub fn tile_at(
        &self,
        map: MapSize,
        viewport: (u32, u32),
        pos: (f32, f32),
    ) -> Option<(i32, i32)> {
        let (x, y) = self.screen_to_world(map, viewport, pos);
        let tile = (x.floor() as i32, y.floor() as i32);
        map.contains(tile).then_some(tile)
    }

    /// Moves the view by a distance in physical screen pixels; dragging the map
    /// right and down uses positive values.
    pub fn drag(&mut self, map: MapSize, (dx, dy): (f32, f32)) {
        let zoom = self.zoom as f32;
        let (cx, cy) = project(map.rotate(self.rotation, self.center));
        let moved = unproject((cx - dx / zoom, cy - dy / zoom));
        let (x, y) = map.unrotate(self.rotation, moved);
        self.center = (
            x.clamp(0.0, map.width as f32),
            y.clamp(0.0, map.height as f32),
        );
    }

    /// Changes zoom while keeping the world point under `anchor` in place.
    pub fn zoom_at(&mut self, map: MapSize, viewport: (u32, u32), anchor: (f32, f32), zoom: u32) {
        let zoom = zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        if zoom == self.zoom {
            return;
        }
        let before = self.screen_to_world(map, viewport, anchor);
        self.zoom = zoom;
        let after = self.screen_to_world(map, viewport, anchor);
        self.center = (
            (self.center.0 + before.0 - after.0).clamp(0.0, map.width as f32),
            (self.center.1 + before.1 - after.1).clamp(0.0, map.height as f32),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: MapSize = MapSize {
        width: 12,
        height: 7,
    };
    const VIEW: (u32, u32) = (801, 600);

    fn rotations() -> impl Iterator<Item = Rotation> {
        (0..4).map(Rotation::new)
    }

    fn close(a: (f32, f32), b: (f32, f32), tolerance: f32) -> bool {
        (a.0 - b.0).abs() <= tolerance && (a.1 - b.1).abs() <= tolerance
    }

    #[test]
    fn rotation_round_trips_and_stays_in_bounds() {
        for rotation in rotations() {
            for x in 0..MAP.width {
                for y in 0..MAP.height {
                    let p = (x as f32 + 0.25, y as f32 + 0.75);
                    let rotated = MAP.rotate(rotation, p);
                    assert!(close(MAP.unrotate(rotation, rotated), p, 1e-4));
                    let (u, v) = MAP.rotate_tile(rotation, (x, y));
                    let (w, h) = if rotation.quarter_turns() % 2 == 0 {
                        (MAP.width, MAP.height)
                    } else {
                        (MAP.height, MAP.width)
                    };
                    assert!((0..w).contains(&u) && (0..h).contains(&v));
                }
            }
        }
    }

    #[test]
    fn rotating_an_edge_keeps_it_between_the_same_tiles() {
        for rotation in rotations() {
            for axis in [Axis::X, Axis::Y] {
                let edge = Edge { x: 3, y: 2, axis };
                let mut expected = edge.tiles().map(|t| MAP.rotate_tile(rotation, t));
                expected.sort_unstable();
                let mut actual = MAP.rotate_edge(rotation, edge).tiles();
                actual.sort_unstable();
                assert_eq!(actual, expected, "{rotation:?} {axis:?}");
            }
        }
    }

    #[test]
    fn projection_round_trips() {
        let p = (3.25, 8.5);
        assert!(close(unproject(project(p)), p, 1e-4));
    }

    #[test]
    fn picking_finds_the_tile_drawn_under_the_cursor() {
        for rotation in rotations() {
            for zoom in 1..=4 {
                let camera = Camera {
                    center: (5.3, 3.1),
                    rotation,
                    zoom,
                };
                let (ox, oy) = camera.offset(MAP, VIEW);
                for tile in [(0, 0), (11, 0), (0, 6), (11, 6), (5, 3)] {
                    let (u, v) = MAP.rotate_tile(rotation, tile);
                    let (sx, sy) = project((u as f32 + 0.5, v as f32 + 0.5));
                    let screen = (
                        (sx + ox as f32) * zoom as f32,
                        (sy + oy as f32) * zoom as f32,
                    );
                    assert_eq!(camera.tile_at(MAP, VIEW, screen), Some(tile));
                }
            }
        }
    }

    #[test]
    fn zoom_keeps_the_anchor_still() {
        let mut camera = Camera {
            center: (6.0, 3.5),
            rotation: Rotation::new(1),
            zoom: 2,
        };
        let anchor = (500.0, 380.0);
        let before = camera.screen_to_world(MAP, VIEW, anchor);
        camera.zoom_at(MAP, VIEW, anchor, 4);
        let after = camera.screen_to_world(MAP, VIEW, anchor);
        // Whole-pixel snapping allows an error of about one art pixel.
        assert!(close(before, after, 0.1), "{before:?} {after:?}");
    }

    #[test]
    fn drag_moves_content_with_the_pointer() {
        for rotation in rotations() {
            let mut camera = Camera {
                center: (6.0, 3.5),
                rotation,
                zoom: 2,
            };
            let grabbed = camera.screen_to_world(MAP, VIEW, (400.0, 300.0));
            camera.drag(MAP, (40.0, 20.0));
            let now = camera.screen_to_world(MAP, VIEW, (440.0, 320.0));
            assert!(close(grabbed, now, 0.1), "{rotation:?}");
        }
    }
}
