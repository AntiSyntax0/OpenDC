//! A fixed demonstration lot, standing in until campus construction exists.

use std::collections::BTreeMap;

use opendc_render::iso::{Axis, Edge, MapSize};

use crate::art::UnitKind;

pub const MAP: MapSize = MapSize {
    width: 24,
    height: 24,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Grass,
    Concrete,
    Asphalt,
    Floor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warning,
    Fault,
    Off,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The lowest rack unit used, counting from 0.
    pub bottom: u8,
    pub height: u8,
    pub kind: UnitKind,
    pub status: Status,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Object {
    /// `facing` is the direction of the front: 0 is +x, 1 is +y, 2 is -x and
    /// 3 is -y.
    Rack {
        facing: u8,
        contents: Vec<Installed>,
    },
    Tree(usize),
    Lamp,
}

pub struct Lot {
    objects: BTreeMap<(i32, i32), Object>,
    /// Walls on tile edges. The flag marks a door.
    pub walls: Vec<(Edge, bool)>,
}

const BUILDING_X: std::ops::Range<i32> = 6..18;
const BUILDING_Y: std::ops::Range<i32> = 7..17;
/// The wall that splits off the smaller room.
const PARTITION_X: i32 = 14;

pub fn grass_variant((x, y): (i32, i32)) -> usize {
    ((x * 7 + y * 13 + x * y) % 3) as usize
}

/// Equipment from `(bottom, height, kind)` triples.
fn fill(list: &[(u8, u8, UnitKind)]) -> Vec<Installed> {
    list.iter()
        .map(|&(bottom, height, kind)| Installed {
            bottom,
            height,
            kind,
            status: Status::Ok,
        })
        .collect()
}

/// A few differently filled racks, so there is something to look at.
fn sample_contents(which: usize) -> Vec<Installed> {
    use UnitKind::{Blank, Patch, ServerGpu, ServerLff, ServerNvme, ServerSff, Switch};
    let mut list = vec![(41, 1, Patch), (40, 1, Switch), (39, 1, Blank)];
    match which % 4 {
        // Packed with thin servers.
        0 => list.extend((0..18).map(|i| (2 + 2 * i, 1, ServerSff))),
        // Storage.
        1 => {
            list.extend((0..4).map(|i| (1 + 5 * i, 4, ServerLff)));
            list.extend((0..5).map(|i| (22 + 3 * i, 2, ServerLff)));
        }
        // Accelerators and flash.
        2 => {
            list.extend((0..4).map(|i| (2 + 6 * i, 4, ServerGpu)));
            list.extend((0..4).map(|i| (27 + 3 * i, 2, ServerNvme)));
        }
        // Half empty.
        _ => {
            list.extend((0..5).map(|i| (1 + 3 * i, 2, ServerSff)));
            list.extend([(38, 1, Switch), (24, 1, Blank), (20, 1, ServerNvme)]);
        }
    }
    fill(&list)
}

impl Lot {
    pub fn new() -> Self {
        let mut objects = BTreeMap::new();
        // Two rows back to back around a hot aisle, and one lone rack facing
        // sideways, which makes view rotation easy to check.
        let rows = (8..=12).flat_map(|x| [((x, 10), 3), ((x, 12), 1)]);
        for (which, (tile, facing)) in rows.chain([((16, 14), 0)]).enumerate() {
            let mut contents = sample_contents(which / 2 + which % 2);
            // Show the warning and fault lights somewhere.
            let status = match which {
                3 => Some(Status::Fault),
                6 => Some(Status::Warning),
                8 => Some(Status::Off),
                _ => None,
            };
            if let Some(status) = status {
                for unit in contents
                    .iter_mut()
                    .filter(|u| u.kind.is_server())
                    .step_by(3)
                {
                    unit.status = status;
                }
            }
            objects.insert(tile, Object::Rack { facing, contents });
        }
        let trees = [
            (1, 2),
            (2, 5),
            (1, 11),
            (2, 17),
            (1, 20),
            (5, 2),
            (9, 1),
            (10, 3),
            (15, 2),
            (21, 3),
            (22, 7),
            (21, 12),
            (22, 18),
            (3, 1),
            (17, 1),
            (22, 14),
        ];
        for (i, tile) in trees.into_iter().enumerate() {
            objects.insert(tile, Object::Tree(i % 3 / 2));
        }
        for tile in [(4, 5), (19, 5), (4, 20), (19, 20), (11, 19)] {
            objects.insert(tile, Object::Lamp);
        }

        let mut walls = Vec::new();
        let (x0, x1) = (BUILDING_X.start, BUILDING_X.end);
        let (y0, y1) = (BUILDING_Y.start, BUILDING_Y.end);
        for x in BUILDING_X {
            for y in [y0, y1] {
                let door = y == y1 && x == 9;
                walls.push((
                    Edge {
                        x,
                        y,
                        axis: Axis::X,
                    },
                    door,
                ));
            }
        }
        for y in BUILDING_Y {
            for x in [x0, PARTITION_X, x1] {
                let door = (x == PARTITION_X && y == 11) || (x == x1 && y == 14);
                walls.push((
                    Edge {
                        x,
                        y,
                        axis: Axis::Y,
                    },
                    door,
                ));
            }
        }
        Self { objects, walls }
    }

    pub fn ground(&self, (x, y): (i32, i32)) -> Ground {
        if BUILDING_X.contains(&x) && BUILDING_Y.contains(&y) {
            Ground::Floor
        } else if y == 22 || y == 23 {
            Ground::Asphalt
        } else if ((4..20).contains(&x) && (5..21).contains(&y))
            || ((8..11).contains(&x) && y == 21)
        {
            Ground::Concrete
        } else {
            Ground::Grass
        }
    }

    pub fn object(&self, tile: (i32, i32)) -> Option<&Object> {
        self.objects.get(&tile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendc_render::rack;

    #[test]
    fn equipment_fits_in_its_rack_without_overlapping() {
        for which in 0..4 {
            let mut used = [false; rack::UNITS as usize];
            for unit in sample_contents(which) {
                assert!(unit.kind.heights().contains(&unit.height));
                for u in unit.bottom..unit.bottom + unit.height {
                    assert!(
                        !std::mem::replace(&mut used[usize::from(u)], true),
                        "{which}: {u}"
                    );
                }
            }
        }
    }

    #[test]
    fn objects_do_not_stand_on_the_road_or_off_the_map() {
        let lot = Lot::new();
        for &tile in lot.objects.keys() {
            assert!(MAP.contains(tile));
            assert_ne!(lot.ground(tile), Ground::Asphalt);
        }
    }
}
