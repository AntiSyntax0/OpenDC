//! Areas of the site: selecting one, copying it or keeping it in the library,
//! and moving it. Copies are placed as any blueprint is.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::geom::{Axis, Tile};
use opendc_render::Rgba;
use opendc_sim::blueprint::{AreaParts, Blueprint, BlueprintFile, LeftOut, Piece};
use opendc_sim::moves::{MOST_DAYS_AHEAD, MoveLook, MoveRequest, NOTICE_DAYS, Shift};
use opendc_sim::plant::{End, Facing, Kind, Place};
use opendc_sim::{Command, GameState, Money, TICKS_PER_DAY};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::servers::action_button;
use super::words::{fill, name_of};
use super::{Action, Hud, Screen, World, text_area, utilities, wrapped};
use crate::gear::{end_label, label_of};
use crate::scene::{Ghost, Mark, Shape};
use crate::strings::Strings;
use crate::tools::Tool;

use super::blueprints::{BUTTON, BlueprintAction, FITS, PICTURE, REFUSED, ROW};

const CHOICES: WidgetId = WidgetId("areas.choices", 0);
const SUMMARY: WidgetId = WidgetId("areas.summary", 0);
const MOVES: WidgetId = WidgetId("areas.moves", 0);

/// What of an area is selected, until something is done with it.
#[derive(Debug)]
pub struct Area {
    tiles: BTreeSet<Tile>,
    parts: AreaParts,
    name: String,
    moving: Option<Moving>,
}

/// A move being decided on.
#[derive(Debug, Default)]
struct Moving {
    /// Where it is to go. None while that is being picked on the map.
    to: Option<Tile>,
    turns: u8,
    mirrored: bool,
    order: Vec<u32>,
    edges: BTreeMap<u32, Option<End>>,
    remove_old: bool,
    /// Days from now, and the hour of the day. Without an hour it is the
    /// same time of day as now.
    days: u64,
    hour: Option<u8>,
    tell: bool,
    look: Option<(MoveKey, MoveLook)>,
}

#[derive(Debug, PartialEq, Eq)]
struct MoveKey {
    request: MoveRequest,
    /// Hours of game time, so that it is not worked out all the time.
    time: u64,
    cash: Money,
    orders: usize,
    built: (usize, usize),
}

/// The tick a move starts at.
fn start_of(now: u64, days: u64, hour: Option<u8>) -> u64 {
    let day = u64::from(TICKS_PER_DAY);
    let earliest = now + days * day;
    match hour {
        None => earliest,
        Some(hour) => {
            let wanted = u64::from(hour) * 60;
            let this_day = earliest / day * day + wanted;
            if this_day >= earliest {
                this_day
            } else {
                this_day + day
            }
        }
    }
}

impl Area {
    fn request(&self, now: u64) -> Option<MoveRequest> {
        let moving = self.moving.as_ref()?;
        Some(MoveRequest {
            name: self.name.trim().to_owned(),
            tiles: self.tiles.iter().copied().collect(),
            parts: self.parts,
            to: moving.to?,
            turns: moving.turns,
            mirrored: moving.mirrored,
            order: moving.order.clone(),
            edges: moving.edges.clone(),
            remove_old: moving.remove_old,
            start: start_of(now, moving.days, moving.hour),
            tell: moving.tell,
        })
    }
}

/// The parts of an area that can be left behind, with their words.
fn part_choices(parts: &mut AreaParts) -> [(&'static str, &mut bool); 9] {
    [
        ("ui.areas.part.floor", &mut parts.floor),
        ("ui.areas.part.walls", &mut parts.walls),
        ("ui.areas.part.trays", &mut parts.trays),
        ("ui.areas.part.shelves", &mut parts.shelves),
        ("ui.areas.part.racks", &mut parts.racks),
        ("ui.areas.part.cables", &mut parts.cables),
        ("ui.areas.part.settings", &mut parts.settings),
        ("ui.areas.part.panels", &mut parts.panels),
        ("ui.areas.part.backup", &mut parts.backup),
    ]
}

/// An area seen from above.
pub(super) fn plan_picture(pass: &mut Pass<'_>, area: Rect, blueprint: &Blueprint) {
    pass.bevel(area, theme::WELL, false);
    let (width, depth) = blueprint.extent();
    if width < 1 || depth < 1 {
        return;
    }
    let tile = ((area.w - 8) / width)
        .min((area.h - 8) / depth)
        .clamp(1, 32);
    let left = area.x + (area.w - tile * width) / 2;
    let top = area.y + (area.h - tile * depth) / 2;
    let at = |x: i32, y: i32| (left + tile * x, top + tile * y);
    let gap = i32::from(tile > 3);
    for floor in &blueprint.floors {
        let (x, y) = at(floor.x, floor.y);
        pass.fill(
            Rect::new(x, y, tile - gap, tile - gap),
            [150, 146, 134, 255],
        );
    }
    let inset = |pass: &mut Pass<'_>, x: i32, y: i32, by: i32, color: Rgba| {
        let (x, y) = at(x, y);
        let by = by.min((tile - 1) / 2);
        let side = (tile - 2 * by).max(1);
        pass.fill(Rect::new(x + by, y + by, side, side), color);
    };
    for shelf in &blueprint.shelves {
        inset(pass, shelf.x, shelf.y, tile / 5, [128, 96, 62, 255]);
    }
    for rack in &blueprint.racks {
        inset(pass, rack.x, rack.y, tile / 8, [58, 56, 52, 255]);
    }
    for tray in &blueprint.trays {
        inset(pass, tray.x, tray.y, tile * 2 / 5, [208, 176, 72, 255]);
    }
    let thick = (tile / 6).max(1);
    for wall in &blueprint.walls {
        let (x, y) = at(wall.x, wall.y);
        let line = match wall.axis {
            Axis::X => Rect::new(x, y - thick / 2, tile, thick),
            Axis::Y => Rect::new(x - thick / 2, y, thick, tile),
        };
        pass.fill(line, theme::OUTLINE);
    }
    for fixture in &blueprint.fixtures {
        inset(pass, fixture.x, fixture.y, tile / 4, [204, 146, 60, 255]);
    }
}

/// What a piece of structure is called, with where it is.
pub(super) fn piece_text(strings: &Strings, piece: Piece) -> String {
    let (key, (x, y)) = match piece {
        Piece::Floor(tile) => ("ui.areas.piece.floor", tile),
        Piece::Wall(edge) => ("ui.areas.piece.wall", (edge.x, edge.y)),
        Piece::Tray(slot) => ("ui.areas.piece.tray", slot.tile),
        Piece::Shelf(tile) => ("ui.areas.piece.shelf", tile),
    };
    fill(strings, key, &[&x.to_string(), &y.to_string()])
}

/// Things left out, with the many of one sort and reason put together.
pub(super) fn gathered(
    strings: &Strings,
    pieces: impl Iterator<Item = (Piece, String)>,
) -> Vec<String> {
    let mut groups: BTreeMap<(u8, String), (Piece, usize)> = BTreeMap::new();
    for (piece, why) in pieces {
        let sort = match piece {
            Piece::Floor(_) => 0,
            Piece::Wall(_) => 1,
            Piece::Tray(_) => 2,
            Piece::Shelf(_) => 3,
        };
        groups.entry((sort, why)).or_insert((piece, 0)).1 += 1;
    }
    groups
        .into_iter()
        .map(|((sort, why), (first, count))| {
            let what = if count == 1 {
                piece_text(strings, first)
            } else {
                let key = ["floors", "walls", "trays", "shelves"][usize::from(sort)];
                strings.with(&format!("ui.areas.many.{key}"), &count.to_string())
            };
            fill(strings, "ui.blueprints.trouble", &[&what, &why])
        })
        .collect()
}

/// The marks for a piece of structure.
pub(super) fn piece_mark(piece: Piece, color: Rgba) -> Mark {
    match piece {
        Piece::Floor(tile) | Piece::Shelf(tile) => Mark::Tile(tile, color),
        Piece::Tray(slot) => Mark::Tile(slot.tile, color),
        Piece::Wall(edge) => Mark::Edge(edge, color),
    }
}

/// Whether the floor, a rack or a panel could go on a tile as things are.
fn open_ground(game: &GameState, tile: Tile) -> bool {
    game.campus().owns(tile) && game.plant().standing_at(tile).next().is_none()
}

/// Marks and shapes for an area with its corner at a tile, before anything has
/// been worked out about it.
pub(super) fn area_ghosts(
    game: &GameState,
    blueprint: &Blueprint,
    at: Tile,
    ghosts: &mut Vec<Ghost>,
    marks: &mut Vec<Mark>,
) {
    let there = |x: i32, y: i32| (at.0.saturating_add(x), at.1.saturating_add(y));
    let mut tiles: BTreeSet<Tile> = BTreeSet::new();
    tiles.extend(blueprint.floors.iter().map(|t| there(t.x, t.y)));
    tiles.extend(blueprint.racks.iter().map(|r| there(r.x, r.y)));
    for &tile in &tiles {
        if game.campus().contains(tile) {
            let color = if open_ground(game, tile) {
                FITS
            } else {
                REFUSED
            };
            marks.push(Mark::Tile(tile, color));
        }
    }
    for wall in &blueprint.walls {
        let edge = opendc_data::geom::Edge::new(
            at.0.saturating_add(wall.x),
            at.1.saturating_add(wall.y),
            wall.axis,
        );
        marks.push(Mark::Edge(edge, FITS));
    }
    for rack in &blueprint.racks {
        let tile = there(rack.x, rack.y);
        if game.campus().contains(tile) {
            marks.push(Mark::Edge(rack.facing.edge_of(tile), FITS));
            ghosts.push(Ghost {
                shape: Shape::Rack {
                    tile,
                    facing: rack.facing,
                    part: rack.part.clone(),
                },
                allowed: open_ground(game, tile),
                planned: false,
            });
        }
    }
}

impl Hud {
    /// Starts selecting an area on the map.
    pub(super) fn begin_area(&mut self, actions: &mut Vec<Action>) {
        let state = &mut self.blueprints;
        state.area = Some(Area {
            tiles: BTreeSet::new(),
            parts: AreaParts::default(),
            name: self.strings.get("ui.areas.default_name"),
            moving: None,
        });
        state.said = None;
        actions.push(Action::PickTool(Some(Tool::SelectArea)));
        actions.push(Action::Close(Screen::Blueprints));
    }

    /// Takes a box of tiles dragged on the map. Without `more` it is the whole
    /// selection. With it, the box is added, or taken away if the drag began
    /// on a tile that was selected.
    pub fn pick_area(&mut self, from: Tile, boxed: &[Tile], more: bool) {
        let Some(area) = &mut self.blueprints.area else {
            return;
        };
        if !more {
            area.tiles = boxed.iter().copied().collect();
        } else if area.tiles.contains(&from) {
            for tile in boxed {
                area.tiles.remove(tile);
            }
        } else {
            area.tiles.extend(boxed);
        }
        area.moving = None;
    }

    /// Whether what is being aimed on the map is an area: a copy of one, or
    /// one to be moved.
    pub(super) fn aiming_area(&self) -> bool {
        let state = &self.blueprints;
        state.area.as_ref().is_some_and(|a| a.moving.is_some())
            || state.placing.as_ref().is_some_and(|p| p.is_area())
    }

    /// Sets down where an area being moved goes. Returns whether one was
    /// waiting for that.
    pub(super) fn aim_move(&mut self, tile: Tile) -> bool {
        let Some(moving) = self
            .blueprints
            .area
            .as_mut()
            .and_then(|a| a.moving.as_mut())
        else {
            return false;
        };
        if moving.to.is_some() {
            return false;
        }
        moving.to = Some(tile);
        // Choices of devices go by what they would lead to from there.
        moving.edges.clear();
        moving.look = None;
        true
    }

    /// The tool for areas has been put away before it was done with.
    pub(super) fn cancel_area_tool(&mut self, tool: &Tool) {
        let state = &mut self.blueprints;
        match tool {
            Tool::SelectArea => state.area = None,
            Tool::Blueprint
                if state
                    .area
                    .as_ref()
                    .and_then(|a| a.moving.as_ref())
                    .is_some_and(|m| m.to.is_none()) =>
            {
                state.area = None;
            }
            _ => {}
        }
    }

    /// Turns or mirrors what is being aimed.
    pub(super) fn turn_aimed(&mut self, mirror: bool) {
        if let Some(moving) = self
            .blueprints
            .area
            .as_mut()
            .and_then(|a| a.moving.as_mut())
        {
            if mirror {
                moving.mirrored = !moving.mirrored;
            } else {
                moving.turns = (moving.turns + 1) % 4;
            }
            moving.edges.clear();
        } else if let Some(placing) = &mut self.blueprints.placing {
            placing.rearrange(mirror);
        }
    }

    /// What to draw over the map for the area selected, and for where it is
    /// to go.
    pub(super) fn area_marks(
        &self,
        game: &GameState,
        pointer: Option<(Tile, Facing)>,
        ghosts: &mut Vec<Ghost>,
        marks: &mut Vec<Mark>,
    ) {
        let Some(area) = &self.blueprints.area else {
            return;
        };
        marks.extend(area.tiles.iter().map(|&t| Mark::Tile(t, theme::SELECTED)));
        let Some(moving) = &area.moving else {
            return;
        };
        let Some(to) = moving.to.or_else(|| pointer.map(|p| p.0)) else {
            return;
        };
        let request = MoveRequest {
            name: String::new(),
            tiles: area.tiles.iter().copied().collect(),
            parts: area.parts,
            to,
            turns: moving.turns,
            mirrored: moving.mirrored,
            order: Vec::new(),
            edges: BTreeMap::new(),
            remove_old: false,
            start: 0,
            tell: false,
        };
        let Some(shift) = Shift::new(&request) else {
            return;
        };
        for &tile in &area.tiles {
            let there = shift.tile(tile);
            if game.campus().floor(tile).is_some() && game.campus().contains(there) {
                let free = open_ground(game, there);
                marks.push(Mark::Tile(there, if free { FITS } else { REFUSED }));
            }
        }
        for &tile in &area.tiles {
            for (_, gear) in game.plant().standing_at(tile) {
                if let (Kind::Rack(part), Place::Floor { facing, .. }) = (&gear.kind, gear.place)
                    && area.parts.racks
                {
                    let there = shift.tile(tile);
                    let facing = shift.facing(facing);
                    if game.campus().contains(there) {
                        marks.push(Mark::Edge(facing.edge_of(there), FITS));
                        ghosts.push(Ghost {
                            shape: Shape::Rack {
                                tile: there,
                                facing,
                                part: part.clone(),
                            },
                            allowed: open_ground(game, there),
                            planned: false,
                        });
                    }
                }
            }
        }
        // What the last working out found cannot be done.
        if let (Some(_), Some((key, look))) = (moving.to, &moving.look)
            && key.request.to == to
            && key.request.turns == moving.turns
            && key.request.mirrored == moving.mirrored
        {
            marks.extend(look.unbuilt.iter().map(|&(p, _)| piece_mark(p, REFUSED)));
        }
    }

    /// The words on the way back to the window while an area waits for it.
    pub(super) fn area_return(&self) -> Option<String> {
        let area = self.blueprints.area.as_ref()?;
        let text = match &area.moving {
            Some(m) if m.to.is_none() => self
                .strings
                .with("ui.areas.return_aiming", area.name.trim()),
            Some(_) => self
                .strings
                .with("ui.areas.return_moving", area.name.trim()),
            None => self
                .strings
                .with("ui.areas.return_selected", &area.tiles.len().to_string()),
        };
        Some(text)
    }

    pub(super) fn area_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        if self
            .blueprints
            .area
            .as_ref()
            .is_some_and(|a| a.moving.as_ref().is_some_and(|m| m.to.is_some()))
        {
            self.moving_view(pass, world, area, actions);
        } else {
            self.selected_view(pass, world, area, actions);
        }
    }

    fn selected_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let planning = self.plans_in_hand(world).is_some();
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(chosen) = &mut state.area else {
            return;
        };
        let registry = world.registry;
        if let Some(moving) = &chosen.moving {
            // Waiting to be told where.
            debug_assert!(moving.to.is_none());
            let mut column = Column::new(Rect::new(area.x, area.y, 260, area.h));
            let text = strings.with("ui.areas.aim_move", chosen.name.trim());
            column.text(pass, &text, theme::HEADING);
            column.text(pass, &strings.get("ui.areas.aim_help"), theme::TEXT);
            column.gap();
            let text = strings.get("ui.blueprints.pick_on_map");
            if column.button(pass, WidgetId("areas.aim", 0), &text, true, "") {
                actions.push(Action::PickTool(Some(Tool::Blueprint)));
                actions.push(Action::Close(Screen::Blueprints));
            }
            let text = strings.get("ui.areas.back");
            if column.button(pass, WidgetId("areas.unaim", 0), &text, true, "") {
                chosen.moving = None;
                actions.push(Action::PickTool(None));
                // Putting the tool away is not the end of the selection.
                actions.push(Action::PickTool(Some(Tool::SelectArea)));
            }
            return;
        }

        let mut parts_column = Column::new(Rect::new(area.x, area.y, 168, area.h));
        let text = strings.with("ui.areas.tiles", &chosen.tiles.len().to_string());
        parts_column.text(pass, &text, theme::HEADING);
        parts_column.text(pass, &strings.get("ui.areas.take"), theme::TEXT_SOFT);
        let mut parts = chosen.parts;
        for (i, (key, on)) in part_choices(&mut parts).into_iter().enumerate() {
            let label = strings.get(key);
            let id = WidgetId("areas.part", i as u32);
            if parts_column.toggle(pass, id, &label, *on) {
                *on = !*on;
            }
        }
        chosen.parts = parts;

        let captured = world.game.capture_area(&chosen.tiles, chosen.parts);
        let middle = Rect::new(area.x + 172, area.y, PICTURE, area.h);
        match &captured {
            Some(blueprint) => plan_picture(pass, middle, blueprint),
            None => pass.bevel(middle, theme::WELL, false),
        }
        let x = middle.right() + 4;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        let mut column = Column::new(right);
        let help = strings.get("ui.areas.name.help");
        column.field(pass, WidgetId("areas.name", 0), &mut chosen.name, &help);
        let buttons = (BUTTON + 2) * 5;
        let list = Rect::new(
            right.x,
            column.y,
            right.w,
            right.bottom() - buttons - column.y,
        );
        let mut rows = Vec::new();
        match &captured {
            None => wrapped(
                pass,
                list,
                &strings.get("ui.areas.empty"),
                theme::TEXT_SOFT,
                &mut rows,
            ),
            Some(blueprint) => {
                let (w, d) = blueprint.extent();
                let units: usize = blueprint.racks.iter().map(|r| r.units.len()).sum();
                for (key, count) in [
                    ("ui.areas.count.floor", blueprint.floors.len()),
                    ("ui.areas.count.walls", blueprint.walls.len()),
                    ("ui.areas.count.trays", blueprint.trays.len()),
                    ("ui.areas.count.shelves", blueprint.shelves.len()),
                    ("ui.areas.count.racks", blueprint.racks.len()),
                    ("ui.areas.count.units", units),
                    ("ui.areas.count.fixtures", blueprint.fixtures.len()),
                    ("ui.areas.count.cables", blueprint.cables.len()),
                    ("ui.areas.count.outside", blueprint.outside().count()),
                ] {
                    if count > 0 {
                        let text = strings.with(key, &count.to_string());
                        wrapped(pass, list, &text, theme::TEXT, &mut rows);
                    }
                }
                if blueprint.is_area() {
                    let text = fill(strings, "ui.areas.size", &[&w.to_string(), &d.to_string()]);
                    wrapped(pass, list, &text, theme::TEXT, &mut rows);
                }
                let needs = world.real.blueprint_needs(registry, blueprint);
                if needs.price > Money::ZERO {
                    let price = crate::catalog::money(needs.price);
                    let text = strings.with("ui.areas.gear_price", &price);
                    wrapped(pass, list, &text, theme::MONEY, &mut rows);
                }
            }
        }
        if let Some((text, failed)) = &state.said {
            let color = if *failed {
                theme::WARNING
            } else {
                theme::MONEY
            };
            wrapped(pass, list, text, color, &mut rows);
        }
        text_area(pass, SUMMARY, list, &rows);

        let mut column = Column::new(Rect::new(
            right.x,
            list.bottom() + 2,
            right.w,
            right.bottom() - list.bottom() - 2,
        ));
        let named = !chosen.name.trim().is_empty();
        let usable = captured.is_some() && named;
        let mut copy = None;
        let text = strings.get("ui.areas.copy");
        let tip = strings.get("ui.areas.copy.help");
        if column.button(pass, WidgetId("areas.copy", 0), &text, usable, &tip) {
            copy = captured.clone();
        }
        let text = strings.get("ui.areas.move");
        let key = if planning {
            "ui.areas.move.planning"
        } else {
            "ui.areas.move.help"
        };
        let movable = !planning
            && named
            && world
                .real
                .capture_area(&chosen.tiles, chosen.parts)
                .is_some_and(|b| !b.racks.is_empty() || !b.fixtures.is_empty());
        let tip = strings.get(key);
        let mut start_move = false;
        if column.button(pass, WidgetId("areas.move", 0), &text, movable, &tip) {
            start_move = true;
        }
        let text = strings.get("ui.areas.keep");
        let tip = strings.get("ui.areas.keep.help");
        if column.button(pass, WidgetId("areas.keep", 0), &text, usable, &tip)
            && let Some(blueprint) = captured
        {
            let file = BlueprintFile::new(chosen.name.trim(), blueprint);
            actions.push(Action::Blueprint(BlueprintAction::SaveNew(file)));
            actions.push(Action::PickTool(None));
            state.area = None;
            return;
        }
        let text = strings.get("ui.areas.reselect");
        let tip = strings.get("ui.areas.reselect.help");
        if column.button(pass, WidgetId("areas.reselect", 0), &text, true, &tip) {
            actions.push(Action::PickTool(Some(Tool::SelectArea)));
            actions.push(Action::Close(Screen::Blueprints));
        }
        let text = strings.get("ui.saves.cancel");
        if column.button(pass, WidgetId("areas.drop", 0), &text, true, "") {
            actions.push(Action::PickTool(None));
            state.area = None;
            return;
        }
        if let Some(blueprint) = copy {
            let file = BlueprintFile::new(chosen.name.trim(), blueprint);
            let troubles = world.real.blueprint_troubles(registry, &file.blueprint);
            state.area = None;
            self.start_placing(file, troubles);
            actions.push(Action::PickTool(Some(Tool::Blueprint)));
            actions.push(Action::Close(Screen::Blueprints));
        } else if start_move {
            chosen.moving = Some(Moving {
                remove_old: true,
                days: 0,
                ..Moving::default()
            });
            actions.push(Action::PickTool(Some(Tool::Blueprint)));
            actions.push(Action::Close(Screen::Blueprints));
        }
    }

    fn moving_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let planning = self.plans_in_hand(world).is_some();
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(chosen) = &mut state.area else {
            return;
        };
        let registry = world.registry;
        let real = world.real;
        let now = real.tick();
        let (Some(request), Some(keyed)) = (chosen.request(now), chosen.request(now / 60 * 60))
        else {
            return;
        };
        let key = MoveKey {
            request: keyed,
            time: now / 60,
            cash: real.company().cash,
            orders: real.shop().orders().len(),
            built: (real.plant().gear().count(), real.plant().links().count()),
        };
        let Some(moving) = &mut chosen.moving else {
            return;
        };
        if !moving.look.as_ref().is_some_and(|(k, _)| *k == key) {
            moving.look = Some((key, real.look_at_move(registry, &request)));
        }
        let Some((_, look)) = &moving.look else {
            return;
        };

        enum Choose {
            Nothing,
            Earlier(usize),
            Edge(u32, Option<End>),
        }
        let left = Rect::new(area.x, area.y, 360, area.h - (BUTTON + 2) * 3);
        let width = left.w - 18;
        let mut rows: Vec<(String, Rgba, Choose)> = Vec::new();
        let said = |rows: &mut Vec<(String, Rgba, Choose)>, key: &str| {
            rows.push((strings.get(key), theme::HEADING, Choose::Nothing));
        };
        let named = |gear: u32| label_of(strings, real, gear);
        if !look.steps.is_empty() {
            said(&mut rows, "ui.areas.order");
            for (i, step) in look.steps.iter().enumerate() {
                let text = fill(
                    strings,
                    "ui.areas.step",
                    &[&(i + 1).to_string(), &named(step.gear)],
                );
                let choose = if i > 0 {
                    Choose::Earlier(i)
                } else {
                    Choose::Nothing
                };
                rows.push((format!("  {text}"), theme::TEXT, choose));
            }
        }
        if !look.edges.is_empty() {
            said(&mut rows, "ui.areas.edges");
            for edge in &look.edges {
                let what = end_label(strings, real, edge.outer);
                let (to, color) = match edge.chosen {
                    Some(end) => {
                        let metres = edge.options.iter().find(|o| o.0 == end).map_or(0, |o| o.1);
                        let length = crate::catalog::quantity("length_m", metres.into());
                        let text = format!("{} ({length})", end_label(strings, real, end));
                        (text, theme::TEXT)
                    }
                    None if edge.options.is_empty() => {
                        (strings.get("ui.blueprints.nowhere"), theme::WARNING)
                    }
                    None => (
                        strings.get("ui.blueprints.left_unplugged"),
                        theme::TEXT_SOFT,
                    ),
                };
                // Each device in turn, and then nothing.
                let next = match edge.chosen {
                    Some(end) => {
                        let at = edge.options.iter().position(|o| o.0 == end);
                        at.and_then(|a| edge.options.get(a + 1)).map(|o| o.0)
                    }
                    None => edge.options.first().map(|o| o.0),
                };
                let choose = if edge.options.is_empty() {
                    Choose::Nothing
                } else {
                    Choose::Edge(edge.link, next)
                };
                let text = fill(strings, "ui.blueprints.trouble", &[&what, &to]);
                rows.push((format!("  {text}"), color, choose));
            }
        }
        if !look.stays.is_empty() {
            said(&mut rows, "ui.areas.stays");
            for &(gear, why) in &look.stays {
                let why = strings.get(why.key());
                let text = fill(strings, "ui.blueprints.trouble", &[&named(gear), &why]);
                rows.push((format!("  {text}"), theme::WARNING, Choose::Nothing));
            }
        }
        if !look.unbuilt.is_empty() {
            said(&mut rows, "ui.areas.unbuilt");
            let pieces = look
                .unbuilt
                .iter()
                .map(|&(p, why)| (p, strings.get(why.key())));
            for text in gathered(strings, pieces) {
                rows.push((format!("  {text}"), theme::WARNING, Choose::Nothing));
            }
        }
        if !look.lost.is_empty() {
            said(&mut rows, "ui.areas.lost");
            for (spec, why) in &look.lost {
                let name = fill(
                    strings,
                    "ui.areas.edge",
                    &[
                        &end_label(strings, real, spec.a),
                        &end_label(strings, real, spec.b),
                    ],
                );
                let why = strings.get(why.key());
                let text = fill(strings, "ui.blueprints.trouble", &[&name, &why]);
                rows.push((format!("  {text}"), theme::WARNING, Choose::Nothing));
            }
        }
        if !look.affected.is_empty() {
            said(&mut rows, "ui.areas.affected");
            for &number in &look.affected {
                if let Some(client) = real.business().client(number) {
                    let text = format!("  {}", client.name);
                    rows.push((text, theme::TEXT, Choose::Nothing));
                }
            }
        }
        let clicked = pass.list(
            CHOICES,
            left,
            ROW,
            rows.len(),
            None,
            |pass, i, row, hovered| {
                let (text, color, choose) = &rows[i];
                if hovered && !matches!(choose, Choose::Nothing) {
                    pass.fill(row, theme::ROW_HOVER);
                }
                let short = pass.font().fit(text, width);
                if hovered && short != *text {
                    pass.hint(text);
                }
                pass.text(row.x + 3, row.y + 3, &short, *color);
            },
        );

        let x = left.right() + 4;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        let summary = Rect::new(right.x, right.y, right.w, right.h - (BUTTON + 2) * 3 - 2);
        let mut text_rows = Vec::new();
        let title = strings.with("ui.areas.moving", chosen.name.trim());
        wrapped(pass, summary, &title, theme::HEADING, &mut text_rows);
        if let Some(error) = look.error {
            let text = strings.get(error.key());
            wrapped(pass, summary, &text, theme::WARNING, &mut text_rows);
        }
        if !look.steps.is_empty() {
            let text = utilities::charge(strings, look.cost);
            wrapped(pass, summary, &text, theme::MONEY, &mut text_rows);
            let labor = strings.with("ui.areas.labor", &crate::catalog::money(look.labor));
            wrapped(pass, summary, &labor, theme::TEXT, &mut text_rows);
            let when = if moving.days == 0 && moving.hour.is_none() {
                strings.get("ui.areas.when_ready")
            } else {
                starts_text(strings, now, request.start)
            };
            wrapped(pass, summary, &when, theme::TEXT, &mut text_rows);
            if !look.affected.is_empty() {
                let text = strings.with("ui.areas.down", &look.affected.len().to_string());
                wrapped(pass, summary, &text, theme::TEXT, &mut text_rows);
                let text = if !moving.tell {
                    strings.get("ui.areas.untold")
                } else if look.relief > 0 {
                    strings.with("ui.areas.relief", &look.relief.to_string())
                } else {
                    strings.with("ui.areas.too_late", &NOTICE_DAYS.0.to_string())
                };
                wrapped(pass, summary, &text, theme::TEXT, &mut text_rows);
                if look.needs_notice {
                    let text = strings.get("ui.areas.theirs");
                    wrapped(pass, summary, &text, theme::WARNING, &mut text_rows);
                }
            }
            if !look.orders.is_empty() {
                text_rows.push((strings.get("ui.blueprints.to_order"), theme::HEADING));
                let mut counts: BTreeMap<String, u32> = BTreeMap::new();
                for line in &look.orders {
                    *counts.entry(order_name(registry, line)).or_default() += u32::from(line.count);
                }
                for (name, count) in counts {
                    let text = fill(strings, "ui.blueprints.line", &[&count.to_string(), &name]);
                    wrapped(pass, summary, &text, theme::TEXT, &mut text_rows);
                }
            }
        }
        text_area(pass, SUMMARY, summary, &text_rows);

        // Switches and steppers under the list.
        let top = left.bottom() + 4;
        let row = |i: i32| top + (BUTTON + 2) * i;
        let cell = |x: i32, i: i32, w: i32| Rect::new(area.x + x, row(i), w, BUTTON);
        let press = |pass: &mut Pass<'_>, name: &'static str, rect: Rect, on: bool| {
            let text = strings.get(name);
            let tip = strings.get(&format!("{name}.help"));
            pass.button(WidgetId(name, 0), rect, &text, on, &tip)
        };
        let mut turn = None;
        if press(pass, "ui.areas.turn", cell(0, 0, 70), false) {
            turn = Some(false);
        }
        if press(pass, "ui.areas.mirror", cell(72, 0, 70), moving.mirrored) {
            turn = Some(true);
        }
        let remove_old = press(
            pass,
            "ui.areas.remove_old",
            cell(144, 0, 214),
            moving.remove_old,
        );
        let tell = press(pass, "ui.areas.tell", cell(0, 1, 358), moving.tell);
        let step = |pass: &mut Pass<'_>, x: i32, id: &'static str, label: &str| {
            let minus = pass.button(WidgetId(id, 0), cell(x, 2, 16), "-", false, "");
            let plus = pass.button(WidgetId(id, 1), cell(x + 160, 2, 16), "+", false, "");
            let label = pass.font().fit(label, 140);
            let at = area.x + x + 18 + (140 - pass.font().width(&label)) / 2;
            pass.text(at, row(2) + 4, &label, theme::TEXT);
            i64::from(plus) - i64::from(minus)
        };
        let days_text = strings.with("ui.areas.days", &moving.days.to_string());
        let days = step(pass, 0, "areas.days", &days_text);
        let hour_text = match moving.hour {
            Some(hour) => strings.with("ui.areas.hour", &format!("{hour:02}:00")),
            None => strings.get("ui.areas.any_hour"),
        };
        let hour = step(pass, 182, "areas.hour", &hour_text);

        let mut column = Column::new(Rect::new(
            right.x,
            summary.bottom() + 2,
            right.w,
            right.bottom() - summary.bottom() - 2,
        ));
        let mut issue = false;
        let text = strings.get("ui.areas.confirm");
        let tip = strings.get("ui.areas.confirm.help");
        let ready = look.error.is_none() && !planning;
        if column.button(pass, WidgetId("areas.confirm", 0), &text, ready, &tip) {
            issue = true;
        }
        let mut again = false;
        let text = strings.get("ui.areas.elsewhere");
        if column.button(pass, WidgetId("areas.again", 0), &text, true, "") {
            again = true;
        }
        let mut back = false;
        let text = strings.get("ui.areas.back");
        if column.button(pass, WidgetId("areas.back", 0), &text, true, "") {
            back = true;
        }

        // Changes take effect on the next look.
        match clicked.and_then(|i| rows.get(i)).map(|r| &r.2) {
            Some(&Choose::Earlier(i)) => {
                let mut order: Vec<u32> = look.steps.iter().map(|s| s.gear).collect();
                order.swap(i - 1, i);
                moving.order = order;
            }
            Some(&Choose::Edge(link, to)) => {
                moving.edges.insert(link, to);
            }
            _ => {}
        }
        if remove_old {
            moving.remove_old = !moving.remove_old;
        }
        if tell {
            moving.tell = !moving.tell;
        }
        if days != 0 {
            moving.days = moving
                .days
                .saturating_add_signed(days)
                .min(MOST_DAYS_AHEAD - 1);
        }
        if hour != 0 {
            // From "any time" through each hour and round again.
            let at = moving.hour.map_or(0, |h| i64::from(h) + 1);
            let next = (at + hour).rem_euclid(25);
            moving.hour = u8::try_from(next - 1).ok();
        }
        if issue {
            let command = Command::MoveArea {
                request: Box::new(request),
            };
            actions.push(Action::MoveArea(Box::new(command)));
        }
        if again {
            moving.to = None;
            actions.push(Action::PickTool(Some(Tool::Blueprint)));
            actions.push(Action::Close(Screen::Blueprints));
        } else if back {
            chosen.moving = None;
        } else if let Some(mirror) = turn {
            self.turn_aimed(mirror);
        }
    }

    /// Has the blueprint window show the moves.
    pub(super) fn show_moves(&mut self) {
        self.blueprints.moves_shown = true;
    }

    /// A move has been confirmed.
    pub fn move_started(&mut self) {
        self.blueprints.area = None;
        self.blueprints.moves_shown = true;
    }

    /// The moves waiting and under way.
    pub(super) fn moves_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let planning = self.plans_in_hand(world).is_some();
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let real = world.real;
        let now = real.tick();
        let numbers: Vec<u32> = real.moves().map(|(n, _)| n).collect();
        if !state.move_chosen.is_some_and(|n| numbers.contains(&n)) {
            state.move_chosen = numbers.first().copied();
        }
        let at = numbers.iter().position(|&n| Some(n) == state.move_chosen);
        let list = Rect::new(area.x, area.y, 200, area.h - BUTTON - 3);
        let clicked = pass.list(
            MOVES,
            list,
            ROW,
            numbers.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                if let Some((_, moving)) = real.moves().nth(i) {
                    let color = super::servers::row_colors(Some(i) == at)[0];
                    let name = pass.font().fit(&moving.name, row.w - 6);
                    pass.text(row.x + 3, row.y + 3, &name, color);
                }
            },
        );
        if let Some(i) = clicked {
            state.move_chosen = numbers.get(i).copied();
        }
        let back = Rect::new(area.x, list.bottom() + 3, 200, BUTTON);
        let text = strings.get("ui.areas.back");
        if pass.button(WidgetId("areas.moves_back", 0), back, &text, false, "") {
            state.moves_shown = false;
        }
        let right = Rect::new(area.x + 204, area.y, area.w - 204, area.h);
        let chosen = state
            .move_chosen
            .and_then(|n| real.moves().find(|(m, _)| *m == n));
        let Some((number, moving)) = chosen else {
            let mut column = Column::new(right);
            column.text(pass, &strings.get("ui.areas.no_moves"), theme::TEXT_SOFT);
            return;
        };
        let summary = Rect::new(right.x, right.y, right.w, right.h - BUTTON - 3);
        let mut rows = Vec::new();
        wrapped(pass, summary, &moving.name, theme::HEADING, &mut rows);
        let done = fill(
            strings,
            "ui.areas.done",
            &[&moving.done().to_string(), &moving.steps.len().to_string()],
        );
        wrapped(pass, summary, &done, theme::TEXT, &mut rows);
        let status = if let Some(step) = moving.going.and_then(|i| moving.steps.get(i)) {
            strings.with("ui.areas.going", &label_of(strings, real, step.gear))
        } else if now < moving.start {
            starts_text(strings, now, moving.start)
        } else if let Some(why) = moving.waiting {
            strings.with("ui.areas.waiting", &strings.get(why.key()))
        } else {
            strings.get("ui.areas.building")
        };
        wrapped(pass, summary, &status, theme::MONEY, &mut rows);
        rows.push((strings.get("ui.areas.order_set"), theme::HEADING));
        for (i, step) in moving.steps.iter().enumerate() {
            let name = label_of(strings, real, step.gear);
            let text = fill(strings, "ui.areas.step", &[&(i + 1).to_string(), &name]);
            let (text, color) = if step.done {
                (strings.with("ui.areas.moved", &text), theme::TEXT_SOFT)
            } else {
                (text, theme::TEXT)
            };
            wrapped(pass, summary, &text, color, &mut rows);
        }
        text_area(pass, SUMMARY, summary, &rows);
        let stop = Rect::new(right.x, summary.bottom() + 3, 160, BUTTON);
        let text = strings.get("ui.areas.stop");
        let tip = strings.get("ui.areas.stop.help");
        let id = WidgetId("areas.stop", 0);
        if action_button(pass, id, stop, &text, !planning, &tip) {
            actions.push(Action::Issue(Command::CancelMove { number }));
        }
    }

    /// The text for something a blueprint has to leave out that is not a
    /// rack, something in one or a cable.
    pub(super) fn fixture_text(
        registry: &Registry,
        blueprint: &Blueprint,
        what: LeftOut,
    ) -> String {
        let part = match what {
            LeftOut::Fixture { fixture } => blueprint.fixtures.get(fixture).map(|f| &f.part),
            _ => None,
        };
        part.map_or_else(String::new, |p| name_of(registry, p).to_owned())
    }
}

/// When a move that has yet to start does.
fn starts_text(strings: &Strings, now: u64, start: u64) -> String {
    let day = u64::from(TICKS_PER_DAY);
    let days = (start / day).saturating_sub(now / day);
    let minute = start % day;
    let time = format!("{:02}:{:02}", minute / 60, minute % 60);
    match days {
        0 => strings.with("ui.areas.starts_today", &time),
        1 => strings.with("ui.areas.starts_tomorrow", &time),
        _ => fill(strings, "ui.areas.starts_in", &[&days.to_string(), &time]),
    }
}

fn order_name(registry: &Registry, line: &opendc_sim::server::Line) -> String {
    match &line.goods {
        opendc_sim::server::Goods::Part { part, length_m } => {
            let name = name_of(registry, part);
            if *length_m > 0 {
                let length = crate::catalog::quantity("length_m", (*length_m).into());
                format!("{name}, {length}")
            } else {
                name.to_owned()
            }
        }
        _ => String::new(),
    }
}
