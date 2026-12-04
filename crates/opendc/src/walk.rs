//! Ways to walk across the site: around walls and through doors.
//!
//! This only decides what the player sees. The simulation does not depend on
//! how anyone gets anywhere.

use std::collections::VecDeque;

use opendc_data::Registry;
use opendc_data::geom::{Axis, Edge, Tile};
use opendc_sim::campus::Campus;

use crate::site_life::Point;

/// How far to each side of a walker's path walls are kept.
const CLEARANCE: f32 = 0.12;
/// The spacing of the points that are tested along a straight line.
const SAMPLE: f32 = 0.04;

/// The walls as they stand, which a walker cannot pass.
#[derive(Clone, Copy)]
pub struct Obstacles<'a> {
    pub registry: &'a Registry,
    pub campus: &'a Campus,
    /// A wall to treat as standing and closed, built or not.
    pub closed: Option<Edge>,
}

impl Obstacles<'_> {
    fn blocks(&self, edge: Edge) -> bool {
        if self.closed == Some(edge) {
            return true;
        }
        let Some(wall) = self.campus.wall(edge) else {
            return false;
        };
        if self.campus.todo(opendc_sim::campus::Piece::Wall(edge)) == 0 {
            return !wall.door;
        }
        // Until the new one is built, whatever it replaces still stands.
        let old = wall.replaces.as_ref();
        old.and_then(|id| self.registry.wall.get(id))
            .is_some_and(|w| !w.spec.door)
    }

    /// Whether a door stands here, which a walker goes through the middle of.
    fn is_door(&self, edge: Edge) -> bool {
        let Some(wall) = self.campus.wall(edge) else {
            return false;
        };
        let stands =
            self.campus.todo(opendc_sim::campus::Piece::Wall(edge)) == 0 || wall.replaces.is_some();
        stands && !self.blocks(edge)
    }

    /// Whether a step to a touching tile, perhaps diagonal, meets no wall.
    fn open_step(&self, (x, y): Tile, (nx, ny): Tile) -> bool {
        if x != nx && y != ny {
            // Past a corner, so none of the walls that meet there may stand.
            return [(nx, y), (x, ny)]
                .into_iter()
                .all(|by| self.open_step((x, y), by) && self.open_step(by, (nx, ny)));
        }
        (x, y) == (nx, ny) || !self.blocks(between((x, y), (nx, ny)))
    }

    fn clear_line(&self, from: Point, to: Point) -> bool {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy);
        if length < SAMPLE {
            return self.open_step(tile_of(from), tile_of(to));
        }
        let steps = (length / SAMPLE).ceil() as u32;
        [-CLEARANCE, 0.0, CLEARANCE].into_iter().all(|aside| {
            let (ax, ay) = (-dy / length * aside, dx / length * aside);
            let at = |i: u32| {
                let f = i as f32 / steps as f32;
                tile_of((from.0 + dx * f + ax, from.1 + dy * f + ay))
            };
            (0..steps).all(|i| self.open_step(at(i), at(i + 1)))
        })
    }

    /// The tiles of a shortest way, ends included.
    fn tiles(&self, from: Tile, to: Tile) -> Option<Vec<Tile>> {
        let (width, height) = (self.campus.width(), self.campus.height());
        let index = |(x, y): Tile| (y * width + x) as usize;
        let mut came_from: Vec<Option<Tile>> = vec![None; (width * height) as usize];
        came_from[index(from)] = Some(from);
        let mut queue = VecDeque::from([from]);
        while let Some(tile) = queue.pop_front() {
            if tile == to {
                let mut way = vec![tile];
                let mut at = tile;
                while at != from {
                    at = came_from[index(at)]?;
                    way.push(at);
                }
                way.reverse();
                return Some(way);
            }
            let (x, y) = tile;
            for next in [(x, y + 1), (x + 1, y), (x, y - 1), (x - 1, y)] {
                if self.campus.contains(next)
                    && came_from[index(next)].is_none()
                    && !self.blocks(between(tile, next))
                {
                    came_from[index(next)] = Some(tile);
                    queue.push_back(next);
                }
            }
        }
        None
    }

    fn inside(&self, point: Point) -> Tile {
        let (x, y) = tile_of(point);
        (
            x.clamp(0, self.campus.width() - 1),
            y.clamp(0, self.campus.height() - 1),
        )
    }

    /// The way from one place to another. Where walls leave none, it goes
    /// straight over them, so that nobody is ever stuck.
    pub fn route(&self, from: Point, to: Point) -> Route {
        match self.find(from, to) {
            Some(route) => route,
            None => Route::new(vec![from, to]),
        }
    }

    /// The way from one place to another, if there is one.
    pub fn find(&self, from: Point, to: Point) -> Option<Route> {
        let tiles = self.tiles(self.inside(from), self.inside(to))?;
        // Points to pass through, and whether each must be kept.
        let mut points = vec![(from, true)];
        for pair in tiles.windows(2) {
            let edge = between(pair[0], pair[1]);
            if self.is_door(edge) {
                // Straight through the middle of the doorway.
                points.push((center(pair[0]), false));
                points.push((door_middle(edge), true));
                points.push((center(pair[1]), false));
            } else {
                points.push((center(pair[1]), false));
            }
        }
        // The last tile's middle is only on the way if the goal is past it.
        if points.len() > 1 {
            points.pop();
        }
        points.push((to, true));

        // Cut corners wherever the straight line is clear.
        let mut kept = vec![from];
        let mut at = 0;
        while at + 1 < points.len() {
            let must = (at + 1..points.len())
                .find(|&i| points[i].1)
                .unwrap_or(points.len() - 1);
            let next = (at + 2..=must)
                .rev()
                .find(|&i| self.clear_line(points[at].0, points[i].0))
                .unwrap_or(at + 1);
            kept.push(points[next].0);
            at = next;
        }
        Some(Route::new(kept))
    }
}

fn tile_of((x, y): Point) -> Tile {
    (x.floor() as i32, y.floor() as i32)
}

fn center((x, y): Tile) -> Point {
    (x as f32 + 0.5, y as f32 + 0.5)
}

/// The edge between two tiles that share a side.
fn between((x, y): Tile, (nx, ny): Tile) -> Edge {
    if x == nx {
        Edge::new(x, y.max(ny), Axis::X)
    } else {
        Edge::new(x.max(nx), y, Axis::Y)
    }
}

fn door_middle(edge: Edge) -> Point {
    match edge.axis {
        Axis::X => (edge.x as f32 + 0.5, edge.y as f32),
        Axis::Y => (edge.x as f32, edge.y as f32 + 0.5),
    }
}

/// A walk along straight stretches.
#[derive(Clone, Debug)]
pub struct Route {
    points: Vec<Point>,
}

impl Route {
    fn new(points: Vec<Point>) -> Self {
        Self { points }
    }

    #[cfg(test)]
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    fn stretches(&self) -> impl Iterator<Item = (Point, Point, f32)> {
        self.points
            .windows(2)
            .map(|p| (p[0], p[1], (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)))
    }

    /// In tiles.
    pub fn length(&self) -> f32 {
        self.stretches().map(|(_, _, length)| length).sum()
    }

    /// Where a walker is after a fraction of the way.
    pub fn at(&self, fraction: f32) -> Point {
        let mut left = self.length() * fraction.clamp(0.0, 1.0);
        for (a, b, length) in self.stretches() {
            if left <= length && length > 0.0 {
                let f = left / length;
                return (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
            }
            left -= length;
        }
        *self.points.last().expect("a route has both its ends")
    }
}

#[cfg(test)]
mod tests {
    use opendc_data::geom::Rect;
    use opendc_sim::{Command, GameState, NewGame};

    use super::*;
    use crate::mods;

    /// The starting room spans x 19 to 29 and y 29 to 37, with its door at
    /// x 23 on the side toward the street.
    fn room() -> (Registry, GameState) {
        let registry = mods::load_bundled().unwrap().0.registry;
        let options = NewGame {
            start: "base:start/starter_room".parse().unwrap(),
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 100,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 1,
            region: crate::usual_region(),
        };
        let game = GameState::new(&registry, &options).unwrap();
        (registry, game)
    }

    fn obstacles<'a>(registry: &'a Registry, game: &'a GameState) -> Obstacles<'a> {
        Obstacles {
            registry,
            campus: game.campus(),
            closed: None,
        }
    }

    /// Whether any stretch crosses a wall that stands.
    fn crosses_walls(walls: &Obstacles<'_>, route: &Route) -> bool {
        route.stretches().any(|(a, b, length)| {
            let steps = (length / 0.01).ceil().max(1.0) as u32;
            let at = |i: u32| {
                let f = i as f32 / steps as f32;
                tile_of((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f))
            };
            (0..steps).any(|i| !walls.open_step(at(i), at(i + 1)))
        })
    }

    #[test]
    fn the_way_into_a_room_is_through_its_door() {
        let (registry, game) = room();
        let walls = obstacles(&registry, &game);
        for (from, to) in [
            ((27.5, 40.5), (27.5, 33.5)),
            ((27.5, 33.5), (15.2, 30.7)),
            ((20.2, 29.2), (24.5, 27.5)),
        ] {
            let route = walls.find(from, to).unwrap();
            assert!(!crosses_walls(&walls, &route), "{:?}", route.points());
            assert!(route.points().contains(&(23.5, 37.0)));
            assert_eq!((route.at(0.0), route.at(1.0)), (from, to));
        }
    }

    #[test]
    fn open_ground_is_crossed_in_a_straight_line() {
        let (registry, game) = room();
        let route = obstacles(&registry, &game).route((5.2, 40.3), (14.8, 30.1));
        assert_eq!(route.points().len(), 2);
    }

    #[test]
    fn a_closed_room_is_entered_over_the_wall() {
        let (registry, mut game) = room();
        let kind = "base:wall/block".parse().unwrap();
        let command = Command::BuildWalls {
            edges: vec![Edge::new(23, 37, Axis::X)],
            kind,
        };
        game.apply(&registry, &command).unwrap();
        // The door stands until the wall that replaces it is built.
        let before = obstacles(&registry, &game);
        assert!(before.find((23.5, 40.5), (23.5, 33.5)).is_some());
        while game.campus().queue().len() > 0 {
            game.step(&registry);
        }
        let walls = obstacles(&registry, &game);
        assert!(walls.find((23.5, 40.5), (23.5, 33.5)).is_none());
        assert_eq!(walls.route((23.5, 40.5), (23.5, 33.5)).points().len(), 2);
    }

    #[test]
    fn an_unbuilt_wall_is_walked_through() {
        let (registry, mut game) = room();
        let area = Rect::new(19, 33, 10, 1);
        let command = Command::BuildWalls {
            edges: (area.x..area.x + area.width)
                .map(|x| Edge::new(x, 33, Axis::X))
                .collect(),
            kind: "base:wall/block".parse().unwrap(),
        };
        game.apply(&registry, &command).unwrap();
        let walls = obstacles(&registry, &game);
        let route = walls.find((23.5, 35.5), (23.5, 31.5)).unwrap();
        assert_eq!(route.points().len(), 2);
    }
}
