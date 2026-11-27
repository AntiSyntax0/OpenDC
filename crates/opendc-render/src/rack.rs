//! Where things are on a rack sprite. The sprite generator draws with this
//! geometry and the game places status lights with it, so that equipment drawn
//! separately lines up to the pixel. All positions are art pixels relative to
//! the top corner of the rack's floor tile.

use crate::iso::{TILE_H, unproject};

/// Rack units in a full height rack. Each is one art pixel tall.
pub const UNITS: i32 = 42;
/// Rows below the lowest unit.
pub const PLINTH: i32 = 3;
/// Rows above the highest unit.
pub const CAP: i32 = 3;
/// Height of a rack above its floor tile.
pub const HEIGHT: i32 = PLINTH + UNITS + CAP;
/// How far a rack is inset from the tile edges, in tiles.
pub const INSET: f32 = 0.15;
/// Columns of frame at each end of a face.
pub const RAIL: usize = 2;

/// The two sides of a rack that the viewer can see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Faces down and to the left on screen.
    Left,
    /// Faces down and to the right on screen.
    Right,
}

/// Whether the center of the pixel at `(x, y)` is on the rack's footprint.
pub fn on_footprint(x: i32, y: i32) -> bool {
    let (u, v) = unproject((x as f32 + 0.5, y as f32 + 0.5));
    let range = INSET..1.0 - INSET;
    range.contains(&u) && range.contains(&v)
}

/// The columns of one face from left to right: each is the x position and the
/// lowest footprint row in that column.
pub fn face(side: Side) -> Vec<(i32, i32)> {
    let columns = match side {
        Side::Left => -32..0,
        Side::Right => 0..32,
    };
    columns
        .filter_map(|x| {
            let lowest = (0..TILE_H).rev().find(|&y| on_footprint(x, y))?;
            Some((x, lowest))
        })
        .collect()
}

/// Number of columns that equipment can cover, between the rails.
pub fn inner_width(side: Side) -> usize {
    face(side).len() - 2 * RAIL
}

/// The pixel for a column between the rails (0 is leftmost) and a rack unit
/// (0 is lowest).
pub fn unit_pixel(columns: &[(i32, i32)], column: usize, unit: i32) -> (i32, i32) {
    let (x, base) = columns[RAIL + column];
    (x, base - PLINTH - unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_faces_have_matching_widths() {
        assert_eq!(face(Side::Left).len(), face(Side::Right).len());
        assert!(inner_width(Side::Left) >= 16);
    }

    #[test]
    fn faces_slope_like_the_isometric_grid() {
        let left = face(Side::Left);
        assert!(left.first().unwrap().1 < left.last().unwrap().1);
        let right = face(Side::Right);
        assert!(right.first().unwrap().1 > right.last().unwrap().1);
    }
}
