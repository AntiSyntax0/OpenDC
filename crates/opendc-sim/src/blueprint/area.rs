//! Areas: a part of a site with its floor, walls, trays, shelving, racks,
//! panels and backup power, read off as a blueprint, and turned, mirrored or
//! repeated before it is put down.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::geom::{Axis, Edge, Tile};
use serde::{Deserialize, Serialize};

use super::{
    Blueprint, BlueprintCable, BlueprintEnd, BlueprintFixture, BlueprintTile, BlueprintWall,
    Socket, Spot, Stand,
};
use crate::GameState;
use crate::plant::{End, Facing, Kind, Place};

/// What of an area is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaParts {
    pub floor: bool,
    /// Walls and doors.
    pub walls: bool,
    pub trays: bool,
    pub shelves: bool,
    /// Racks, with what is in them.
    pub racks: bool,
    pub cables: bool,
    /// Pools and space offered for rent. How the network is set up (cable
    /// groups, spanning tree, pairs and the backup hour) goes with the racks
    /// and cables whatever this says.
    pub settings: bool,
    pub panels: bool,
    /// Backup power.
    pub backup: bool,
}

impl Default for AreaParts {
    fn default() -> Self {
        Self {
            floor: true,
            walls: true,
            trays: true,
            shelves: true,
            racks: true,
            cables: true,
            settings: true,
            panels: true,
            backup: true,
        }
    }
}

/// An area read off a site, and which equipment of the site is where in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct CapturedArea {
    pub(crate) blueprint: Blueprint,
    /// The racks, in the order the blueprint has them.
    pub(crate) racks: Vec<u32>,
    pub(crate) spots: BTreeMap<u32, (u16, Spot)>,
    /// The panels and pieces of backup power, in order.
    pub(crate) fixtures: Vec<u32>,
}

/// A mirrored way of facing: left for right.
pub(crate) fn mirrored_facing(facing: Facing) -> Facing {
    match facing {
        Facing::PosX => Facing::NegX,
        Facing::NegX => Facing::PosX,
        other => other,
    }
}

impl Stand {
    fn change(self, f: impl Fn(Facing) -> Facing) -> Self {
        match self {
            Self::Floor(side) => Self::Floor(f(side)),
            Self::Yard(side) => Self::Yard(f(side)),
            Self::Wall(side) => Self::Wall(f(side)),
        }
    }
}

impl Blueprint {
    /// Whether it is of an area, and not only of racks.
    pub fn is_area(&self) -> bool {
        !(self.floors.is_empty()
            && self.walls.is_empty()
            && self.trays.is_empty()
            && self.shelves.is_empty()
            && self.fixtures.is_empty())
    }

    /// How many tiles wide and deep an area is.
    pub fn extent(&self) -> (i32, i32) {
        let tiles = self
            .floors
            .iter()
            .chain(&self.trays)
            .chain(&self.shelves)
            .map(|t| (t.x, t.y))
            .chain(self.racks.iter().map(|r| (r.x, r.y)))
            .chain(self.fixtures.iter().map(|f| (f.x, f.y)))
            .map(|(x, y)| (x + 1, y + 1));
        // A wall reaches along one tile and only to the line it is on.
        let walls = self.walls.iter().map(|w| match w.axis {
            Axis::X => (w.x + 1, w.y),
            Axis::Y => (w.x, w.y + 1),
        });
        tiles
            .chain(walls)
            .fold((0, 0), |(w, h), (x, y)| (w.max(x), h.max(y)))
    }

    /// Changes where everything in an area is and which way it faces.
    fn rearrange(
        &mut self,
        tile: impl Fn(i32, i32) -> Tile,
        wall: impl Fn(i32, i32, Axis) -> (i32, i32, Axis),
        facing: impl Fn(Facing) -> Facing,
        swaps: bool,
    ) {
        for piece in self
            .floors
            .iter_mut()
            .chain(&mut self.trays)
            .chain(&mut self.shelves)
        {
            (piece.x, piece.y) = tile(piece.x, piece.y);
        }
        // A turn swaps the two ways shelving runs; a mirror does not.
        if swaps {
            for shelf in &mut self.shelves {
                shelf.along_y = !shelf.along_y;
            }
        }
        for piece in &mut self.walls {
            (piece.x, piece.y, piece.axis) = wall(piece.x, piece.y, piece.axis);
        }
        for rack in &mut self.racks {
            (rack.x, rack.y) = tile(rack.x, rack.y);
            rack.facing = facing(rack.facing);
        }
        for fixture in &mut self.fixtures {
            (fixture.x, fixture.y) = tile(fixture.x, fixture.y);
            fixture.stand = fixture.stand.change(&facing);
        }
    }

    /// An area turned a quarter turn, the way one press of the turn key turns
    /// a rack.
    pub fn turn_area(&mut self) {
        let (_, depth) = self.extent();
        self.rearrange(
            |x, y| (depth - 1 - y, x),
            |x, y, axis| match axis {
                Axis::X => (depth - y, x, Axis::Y),
                Axis::Y => (depth - 1 - y, x, Axis::X),
            },
            Facing::next,
            true,
        );
    }

    /// An area mirrored, left for right.
    pub fn mirror_area(&mut self) {
        let (width, _) = self.extent();
        self.rearrange(
            |x, y| (width - 1 - x, y),
            |x, y, axis| match axis {
                Axis::X => (width - 1 - x, y, axis),
                Axis::Y => (width - x, y, axis),
            },
            mirrored_facing,
            false,
        );
    }

    /// Several of an area side by side, along x or along y, with a gap of
    /// some tiles between. None if that is more than a blueprint can hold.
    pub fn repeated(&self, count: u8, along_x: bool, gap: u8) -> Option<Blueprint> {
        if !self.is_area() || count == 0 {
            return None;
        }
        let (width, depth) = self.extent();
        let step = if along_x { width } else { depth } + i32::from(gap);
        let mut all = self.clone();
        for copy in 1..count {
            let (dx, dy) = if along_x {
                (step * i32::from(copy), 0)
            } else {
                (0, step * i32::from(copy))
            };
            let racks = u16::try_from(all.racks.len()).ok()?;
            let fixtures = u16::try_from(all.fixtures.len()).ok()?;
            let moved = |t: &BlueprintTile| BlueprintTile {
                x: t.x + dx,
                y: t.y + dy,
                kind: t.kind.clone(),
                along_y: t.along_y,
            };
            all.floors.extend(self.floors.iter().map(moved));
            all.trays.extend(self.trays.iter().map(moved));
            all.shelves.extend(self.shelves.iter().map(moved));
            for wall in &self.walls {
                let wall = BlueprintWall {
                    x: wall.x + dx,
                    y: wall.y + dy,
                    ..wall.clone()
                };
                // Copies that touch share the wall between them.
                let there = |w: &BlueprintWall| (w.x, w.y, w.axis) == (wall.x, wall.y, wall.axis);
                if !all.walls.iter().any(there) {
                    all.walls.push(wall);
                }
            }
            // Each copy's groups have numbers of their own.
            let groups = all.cables.iter().filter_map(|c| c.group).max();
            let groups = groups.map_or(0, |g| g + 1);
            for rack in &self.racks {
                let mut rack = rack.clone();
                rack.x += dx;
                rack.y += dy;
                for unit in &mut rack.units {
                    if let Some(partner) = &mut unit.paired {
                        partner.rack = partner.rack.checked_add(racks)?;
                    }
                }
                all.racks.push(rack);
            }
            for fixture in &self.fixtures {
                let mut fixture = fixture.clone();
                fixture.x += dx;
                fixture.y += dy;
                all.fixtures.push(fixture);
            }
            for cable in &self.cables {
                let mut cable = cable.clone();
                for end in [&mut cable.a, &mut cable.b] {
                    match end {
                        BlueprintEnd::Here { rack, .. } => *rack = rack.checked_add(racks)?,
                        BlueprintEnd::Fixture { fixture, .. } => {
                            *fixture = fixture.checked_add(fixtures)?;
                        }
                        _ => {}
                    }
                }
                if let Some(group) = &mut cable.group {
                    *group = group.checked_add(groups)?;
                }
                all.cables.push(cable);
            }
        }
        all.is_sound().then_some(all)
    }
}

impl GameState {
    /// Reads an area off the site: what of it is wanted, on the tiles chosen
    /// and the walls beside them. Everything is measured from the corner of
    /// the box round the tiles. With nothing but racks it is an ordinary
    /// blueprint of racks. None if there is nothing to take.
    pub fn capture_area(&self, tiles: &BTreeSet<Tile>, parts: AreaParts) -> Option<Blueprint> {
        self.capture_area_with(tiles, parts).map(|c| c.blueprint)
    }

    pub(crate) fn capture_area_with(
        &self,
        tiles: &BTreeSet<Tile>,
        parts: AreaParts,
    ) -> Option<CapturedArea> {
        let anchor = (
            tiles.iter().map(|t| t.0).min()?,
            tiles.iter().map(|t| t.1).min()?,
        );
        let at = |(x, y): Tile| (x - anchor.0, y - anchor.1);
        let (campus, plant) = (self.campus(), self.plant());
        let standing: Vec<u32> = plant
            .gear()
            .filter(|(_, g)| {
                matches!((&g.kind, g.place), (Kind::Rack(_), Place::Floor { tile, .. })
                    if parts.racks && tiles.contains(&tile))
            })
            .map(|(id, _)| id)
            .collect();
        let mut taken = CapturedArea::default();
        if let Some((blueprint, racks, spots)) = self.capture_with_spots(&standing) {
            taken.blueprint.racks = blueprint.racks;
            taken.blueprint.backup_hour = blueprint.backup_hour;
            taken.racks = racks;
            taken.spots = spots;
        }
        let blueprint = &mut taken.blueprint;
        for &tile in tiles {
            let (x, y) = at(tile);
            let piece = |kind: &opendc_data::Id| BlueprintTile {
                x,
                y,
                kind: kind.clone(),
                along_y: false,
            };
            if parts.floor
                && let Some(floor) = campus.floor(tile)
            {
                blueprint.floors.push(piece(&floor.kind));
            }
            if parts.shelves
                && let Some(shelf) = campus.shelf(tile)
            {
                blueprint.shelves.push(BlueprintTile {
                    along_y: shelf.along_y,
                    ..piece(&shelf.kind)
                });
            }
        }
        if parts.trays {
            for (slot, tray) in campus.trays() {
                if tiles.contains(&slot.tile) {
                    let (x, y) = at(slot.tile);
                    blueprint.trays.push(BlueprintTile {
                        x,
                        y,
                        kind: tray.kind.clone(),
                        along_y: false,
                    });
                }
            }
        }
        if parts.walls {
            for (edge, wall) in campus.walls() {
                if edge.tiles().iter().any(|t| tiles.contains(t)) {
                    let (x, y) = at((edge.x, edge.y));
                    blueprint.walls.push(BlueprintWall {
                        x,
                        y,
                        axis: edge.axis,
                        kind: wall.kind.clone(),
                    });
                }
            }
        }
        for (id, gear) in plant.gear() {
            let found = match (&gear.kind, gear.place) {
                (Kind::Panel(part), Place::Wall { tile, side }) if parts.panels => {
                    Some((tile, part, Stand::Wall(side)))
                }
                (Kind::Unit(part), Place::Floor { tile, facing }) if parts.backup => {
                    Some((tile, part, Stand::Floor(facing)))
                }
                (Kind::Unit(part), Place::Yard { tile, facing }) if parts.backup => {
                    Some((tile, part, Stand::Yard(facing)))
                }
                _ => None,
            };
            if let Some((tile, part, stand)) = found
                && tiles.contains(&tile)
            {
                let (x, y) = at(tile);
                blueprint.fixtures.push(BlueprintFixture {
                    x,
                    y,
                    part: part.clone(),
                    stand,
                });
                taken.fixtures.push(id);
            }
        }
        let area = blueprint.is_area();
        if area {
            // Where the racks are within the area.
            let first = taken.racks.first().and_then(|&r| plant.tile_of(r));
            if let Some(first) = first {
                let (dx, dy) = at(first);
                for rack in &mut blueprint.racks {
                    rack.x += dx;
                    rack.y += dy;
                }
            }
        }
        if !area && blueprint.racks.is_empty() {
            return None;
        }
        if !parts.settings {
            for rack in &mut blueprint.racks {
                rack.rented = false;
                for unit in &mut rack.units {
                    unit.pool = None;
                }
            }
        }
        if parts.cables {
            let mut groups = super::Groups::default();
            for (_, link) in plant.links() {
                let ends = [link.a, link.b].map(|end| self.area_end(&taken, end));
                let [Some(a), Some(b)] = ends else {
                    continue;
                };
                if a.is_outside() && b.is_outside() {
                    continue;
                }
                taken.blueprint.cables.push(BlueprintCable {
                    a,
                    b,
                    cable: link.cable.clone(),
                    modules: link.modules.clone(),
                    breaker: link.breaker.clone(),
                    group: groups.number(link.group),
                });
            }
            groups.drop_lone(&mut taken.blueprint.cables);
        }
        Some(taken)
    }

    /// An end of a cable as the blueprint of an area would have it.
    fn area_end(&self, taken: &CapturedArea, end: End) -> Option<BlueprintEnd> {
        let fixed = |gear: u32| {
            let at = taken.fixtures.iter().position(|&f| f == gear)?;
            u16::try_from(at).ok()
        };
        let on = |gear: u32, socket: Socket| {
            fixed(gear).map(|fixture| BlueprintEnd::Fixture { fixture, socket })
        };
        let part = |gear: u32| self.plant().item(gear)?.kind.part().cloned();
        match end {
            End::Breaker { panel, slot } => on(panel, Socket::Breaker(slot))
                .or_else(|| Some(BlueprintEnd::Panel { part: part(panel)? })),
            End::PowerOut { gear } => on(gear, Socket::PowerOut)
                .or_else(|| Some(BlueprintEnd::Source { part: part(gear)? })),
            End::PowerIn { gear, input } => on(gear, Socket::PowerIn(input)).or_else(|| {
                Some(BlueprintEnd::Feeds {
                    part: part(gear)?,
                    input,
                })
            }),
            End::Utility { .. } => Some(BlueprintEnd::Utility),
            other => self.blueprint_end(&taken.spots, other),
        }
    }
}

/// The wall of a blueprint as a line of the site, with the area's corner at a
/// tile.
pub(crate) fn wall_edge(wall: &BlueprintWall, (x, y): Tile) -> Edge {
    Edge::new(
        x.saturating_add(wall.x),
        y.saturating_add(wall.y),
        wall.axis,
    )
}
