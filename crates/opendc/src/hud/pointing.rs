//! Clicking on things in the world, and what is lit up there for the windows.

use opendc_data::defs::{TrayCarries, TrayMount};
use opendc_data::geom::Tile;
use opendc_sim::campus::TraySlot;
use opendc_sim::plant::{End, Kind, Place};

use super::rack::cabling;
use super::{Action, Hud, Screen, World};
use crate::scene::Mark;
use crate::tools::nearest_edge;

/// How high above the floor, in art pixels, the sprites of these things reach.
const OVERHEAD: f32 = 47.0;
/// A rack is its units, its plinth and its cap.
const RACK_EXTRA: u8 = 6;
/// How tall the units of the power chain are drawn, about.
const UNIT_HEIGHT: u8 = 24;
/// How tall a utility box is drawn, about.
const BOX_HEIGHT: u8 = 20;
const PANEL: std::ops::RangeInclusive<u8> = 8..=36;
const HUNG: std::ops::RangeInclusive<u8> = 12..=42;

const SHOWN: [u8; 4] = [250, 220, 70, 255];
const VIA: [u8; 4] = [80, 210, 255, 255];

impl Hud {
    /// A click on the world with no tool in hand. `at` is the point of the
    /// floor under the pointer, and `down` is how far across the map one art
    /// pixel down the screen reaches. Things that stand or hang above the floor
    /// are drawn over the floor behind them, so they are looked for that way.
    pub fn world_click(
        &mut self,
        world: &World<'_>,
        at: (f32, f32),
        down: (f32, f32),
    ) -> Vec<Action> {
        // The floor under something drawn this far above it.
        let below = |height: f32| (at.0 + down.0 * height, at.1 + down.1 * height);
        if !self.trays_hidden
            && let Some(tile) = overhead_tray(world, below(OVERHEAD))
            && self.show_next_cable(world, tile)
        {
            return Vec::new();
        }
        if let Some(rack) = rack_under(world, below) {
            self.shown_link = None;
            self.show_rack(rack);
            return vec![Action::Open(Screen::Rack)];
        }
        if let Some(unit) = unit_under(world, below) {
            self.shown_link = None;
            if matches!(world.game.plant().item(unit), Some(g) if matches!(g.kind, Kind::Cooler(_)))
            {
                self.cooling.show_unit(unit);
                return vec![Action::Open(Screen::Cooling)];
            }
            self.power.show_unit(unit);
            return vec![Action::Open(Screen::Power)];
        }
        if let Some(hookup) = box_under(world, below) {
            self.shown_link = None;
            self.utilities.select(hookup);
            return vec![Action::Open(Screen::Utilities)];
        }
        if let Some(cooler) = hung_under(world, at, below) {
            self.shown_link = None;
            self.cooling.show_unit(cooler);
            return vec![Action::Open(Screen::Cooling)];
        }
        if panel_under(world, at, below) {
            self.shown_link = None;
            return vec![Action::Open(Screen::Power)];
        }
        if !self.trays_hidden && self.show_next_cable(world, tile_at(at)) {
            return Vec::new();
        }
        self.shown_link = None;
        // A bare floor is a room.
        let tile = tile_at(at);
        if world.game.campus().floor(tile).is_some() {
            self.rooms.show(tile);
            return vec![Action::Open(Screen::Room)];
        }
        Vec::new()
    }

    /// The rack drawn at a point, found as [`Hud::world_click`] finds it.
    pub fn rack_at(world: &World<'_>, at: (f32, f32), down: (f32, f32)) -> Option<u32> {
        rack_under(world, |height| {
            (at.0 + down.0 * height, at.1 + down.1 * height)
        })
    }

    /// On a tray, each click lights up the next cable running through it, and
    /// after the last one none. Returns whether any cable runs through.
    fn show_next_cable(&mut self, world: &World<'_>, tile: Tile) -> bool {
        let through: Vec<u32> = world
            .game
            .plant()
            .links()
            .filter(|(_, l)| l.route.contains(&tile))
            .map(|(number, _)| number)
            .collect();
        if through.is_empty() {
            return false;
        }
        let next = match self
            .shown_link
            .and_then(|shown| through.iter().position(|&l| l == shown))
        {
            Some(i) => through.get(i + 1),
            None => through.first(),
        };
        self.shown_link = next.copied();
        true
    }

    /// Sets the rack window up as the command line asks.
    pub fn preset_rack(&mut self, rack: u32, front: bool, unit: Option<u8>, ports: &[End]) {
        self.show_rack(rack);
        self.racks.front = front;
        if let Some(unit) = unit {
            self.racks.selection = super::rack::Selection::Unit(unit);
        }
        self.racks.first = ports.first().copied();
        self.racks.second = ports.get(1).copied();
    }

    /// Adds a tile that the cable being planned must run through, or takes it
    /// away again.
    pub fn toggle_via(&mut self, tile: Tile) {
        let via = &mut self.racks.via;
        match via.iter().position(|&t| t == tile) {
            Some(i) => {
                via.remove(i);
            }
            None if via.len() < opendc_sim::plant::MAX_VIA => via.push(tile),
            None => {}
        }
    }

    /// The tiles to light up for the cable being looked at or planned.
    pub fn route_marks(&self, world: &World<'_>, choosing_way: bool) -> Vec<Mark> {
        let plant = world.game.plant();
        let mut marks = Vec::new();
        if choosing_way && let (Some(a), Some(b)) = (self.racks.first, self.racks.second) {
            let tile = |end: End| match end {
                End::Uplink { hookup, .. } => world.game.campus().indoor_end(hookup),
                _ => end.gear().and_then(|g| plant.tile_of(g)),
            };
            let carries = match cabling::class_of(a, b) {
                opendc_sim::plant::LinkClass::Feed => TrayCarries::Power,
                _ => TrayCarries::Data,
            };
            if let (Some(from), Some(to)) = (tile(a), tile(b))
                && let Ok(route) = plant.route(
                    world.registry,
                    world.game.campus(),
                    carries,
                    from,
                    to,
                    &self.racks.via,
                )
            {
                marks.extend(route.tiles.into_iter().map(|t| Mark::Tile(t, SHOWN)));
            }
            marks.extend(self.racks.via.iter().map(|&t| Mark::Tile(t, VIA)));
        } else if let Some(link) = self.shown_link.and_then(|l| plant.link(l)) {
            marks.extend(link.route.iter().map(|&t| Mark::Tile(t, SHOWN)));
        }
        marks
    }

    /// What to say about the cable that is lit up.
    pub fn shown_text(&self, world: &World<'_>) -> Option<String> {
        let link = world.game.plant().link(self.shown_link?)?;
        let name = super::words::name_of(world.registry, &link.cable);
        let a = crate::gear::end_label(&self.strings, world.game, link.a);
        let b = crate::gear::end_label(&self.strings, world.game, link.b);
        let cable = format!("{name}, {}", crate::locale::metres(link.length_m.into()));
        Some(super::words::fill(
            &self.strings,
            "ui.status.shown",
            &[&cable, &a, &b],
        ))
    }
}

/// The utility box drawn at the pointer.
fn box_under(world: &World<'_>, below: impl Fn(f32) -> (f32, f32)) -> Option<u32> {
    let campus = world.game.campus();
    (0..=BOX_HEIGHT).rev().find_map(|height| {
        let tile = tile_at(below(f32::from(height)));
        campus.hookups().map(|(number, _)| number).find(|&number| {
            // The box stands against the wall, so only that side of
            // the tile counts.
            let edge = campus.hookup(number).map(|h| h.edge);
            campus.box_tile(number) == Some(tile)
                && edge == Some(nearest_edge(below(f32::from(height))))
        })
    })
}

fn tile_at(point: (f32, f32)) -> Tile {
    (point.0.floor() as i32, point.1.floor() as i32)
}

/// The tile with an overhead tray drawn at the pointer, given the floor point
/// that far below it. Trays run through the middle of their tiles.
fn overhead_tray(world: &World<'_>, point: (f32, f32)) -> Option<Tile> {
    let middle = |v: f32| (0.25..0.75).contains(&(v - v.floor()));
    if !middle(point.0) && !middle(point.1) {
        return None;
    }
    let tile = tile_at(point);
    [
        TrayCarries::Power,
        TrayCarries::Data,
        TrayCarries::Pipe,
        TrayCarries::ColdDuct,
        TrayCarries::HotDuct,
    ]
    .into_iter()
    .any(|carries| {
        let slot = TraySlot {
            tile,
            mount: TrayMount::Overhead,
            carries,
        };
        world.game.campus().tray(slot).is_some()
    })
    .then_some(tile)
}

/// The rack drawn at the pointer. The nearest to the viewer wins, so the
/// highest points are tried first.
fn rack_under(world: &World<'_>, below: impl Fn(f32) -> (f32, f32)) -> Option<u32> {
    let racks: Vec<(u32, Tile, u8)> = world
        .game
        .plant()
        .gear()
        .filter_map(|(number, g)| match (&g.kind, g.place) {
            (Kind::Rack(part), Place::Floor { tile, .. }) => {
                let units = world.registry.rack.get(part)?.spec.item.units;
                Some((number, tile, units.saturating_add(RACK_EXTRA)))
            }
            _ => None,
        })
        .collect();
    let tallest = racks.iter().map(|r| r.2).max()?;
    (0..=tallest).rev().find_map(|height| {
        let tile = tile_at(below(f32::from(height)));
        racks
            .iter()
            .find(|r| r.1 == tile && height <= r.2)
            .map(|r| r.0)
    })
}

/// The transformer, generator or other unit drawn at the pointer.
fn unit_under(world: &World<'_>, below: impl Fn(f32) -> (f32, f32)) -> Option<u32> {
    (0..=UNIT_HEIGHT).rev().find_map(|height| {
        let tile = tile_at(below(f32::from(height)));
        world
            .game
            .plant()
            .standing_at(tile)
            // What is on the roof is not clicked through the room.
            .find(|(_, g)| {
                matches!(g.kind, Kind::Unit(_) | Kind::Cooler(_))
                    && matches!(g.place, Place::Floor { .. } | Place::Yard { .. })
            })
            .map(|(id, _)| id)
    })
}

/// Whether a panel's wall edge is clicked on the floor, or the box on it.
fn panel_under(world: &World<'_>, at: (f32, f32), below: impl Fn(f32) -> (f32, f32)) -> bool {
    world
        .game
        .plant()
        .gear()
        .any(|(_, g)| matches!(g.kind, Kind::Panel(_)) && on_wall(g.place, PANEL, at, &below))
}

/// The fan or unit on a wall that is clicked.
fn hung_under(world: &World<'_>, at: (f32, f32), below: impl Fn(f32) -> (f32, f32)) -> Option<u32> {
    world
        .game
        .plant()
        .gear()
        .find(|(_, g)| matches!(g.kind, Kind::Cooler(_)) && on_wall(g.place, HUNG, at, &below))
        .map(|(id, _)| id)
}

/// Whether a click is on the wall edge something hangs on, on the floor, or on
/// the thing itself at the heights it is drawn.
fn on_wall(
    place: Place,
    heights: std::ops::RangeInclusive<u8>,
    at: (f32, f32),
    below: &impl Fn(f32) -> (f32, f32),
) -> bool {
    let Place::Wall { tile: on, side } = place else {
        return false;
    };
    let edge = side.edge_of(on);
    if tile_at(at) == on && nearest_edge(at) == edge {
        return true;
    }
    heights.into_iter().any(|height| {
        let point = below(f32::from(height));
        let near = (point.0.round() - point.0, point.1.round() - point.1);
        nearest_edge(point) == edge && near.0.abs().min(near.1.abs()) < 0.15
    })
}
