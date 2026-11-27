//! Positions on a site's tile grid.

use serde::{Deserialize, Serialize};

/// A tile by its column and row.
pub type Tile = (i32, i32);

/// A rectangle of tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The smallest rectangle holding both tiles.
    pub fn spanning(a: Tile, b: Tile) -> Self {
        Self::new(
            a.0.min(b.0),
            a.1.min(b.1),
            a.0.abs_diff(b.0) as i32 + 1,
            a.1.abs_diff(b.1) as i32 + 1,
        )
    }

    pub fn contains(self, (x, y): Tile) -> bool {
        let within = |at: i32, from: i32, size: i32| {
            at >= from && i64::from(at) < i64::from(from) + i64::from(size)
        };
        within(x, self.x, self.width) && within(y, self.y, self.height)
    }

    /// Whether this is a non-empty rectangle inside a map of the given size.
    pub fn fits(self, width: i32, height: i32) -> bool {
        let within = |from: i32, size: i32, limit: i32| {
            from >= 0 && size >= 1 && i64::from(from) + i64::from(size) <= i64::from(limit)
        };
        within(self.x, self.width, width) && within(self.y, self.height, height)
    }

    /// Row by row. Only for rectangles that [`Rect::fits`] some map.
    pub fn tiles(self) -> impl Iterator<Item = Tile> {
        (self.y..self.y + self.height)
            .flat_map(move |y| (self.x..self.x + self.width).map(move |x| (x, y)))
    }

    /// The edges around the outside.
    pub fn perimeter(self) -> impl Iterator<Item = Edge> {
        let across = (self.x..self.x + self.width)
            .flat_map(move |x| [self.y, self.y + self.height].map(|y| Edge::new(x, y, Axis::X)));
        let down = (self.y..self.y + self.height)
            .flat_map(move |y| [self.x, self.x + self.width].map(|x| Edge::new(x, y, Axis::Y)));
        across.chain(down)
    }
}

/// The direction an [`Edge`] runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// From `(x, y)` to `(x + 1, y)`, between tiles `(x, y - 1)` and `(x, y)`.
    X,
    /// From `(x, y)` to `(x, y + 1)`, between tiles `(x - 1, y)` and `(x, y)`.
    Y,
}

/// The line between two tiles, named after the tile on its larger side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub x: i32,
    pub y: i32,
    pub axis: Axis,
}

impl Edge {
    pub const fn new(x: i32, y: i32, axis: Axis) -> Self {
        Self { x, y, axis }
    }

    /// The tiles on the smaller and larger side. One may be off the map.
    pub fn tiles(self) -> [Tile; 2] {
        let before = match self.axis {
            Axis::X => (self.x, self.y.saturating_sub(1)),
            Axis::Y => (self.x.saturating_sub(1), self.y),
        };
        [before, (self.x, self.y)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_span_and_contain() {
        let r = Rect::spanning((4, 2), (2, 3));
        assert_eq!(r, Rect::new(2, 2, 3, 2));
        assert_eq!(r.tiles().count(), 6);
        assert!(r.tiles().all(|t| r.contains(t)));
        assert!(!r.contains((5, 2)));
        assert!(r.fits(5, 4));
        assert!(!r.fits(4, 4));
        assert!(!Rect::new(i32::MAX, 0, 2, 1).fits(10, 10));
    }

    #[test]
    fn a_perimeter_surrounds_the_rectangle_once() {
        let r = Rect::new(1, 1, 3, 2);
        let edges: Vec<Edge> = r.perimeter().collect();
        assert_eq!(edges.len(), 10);
        for edge in edges {
            let inside = edge.tiles().iter().filter(|&&t| r.contains(t)).count();
            assert_eq!(inside, 1, "{edge:?}");
        }
    }
}
