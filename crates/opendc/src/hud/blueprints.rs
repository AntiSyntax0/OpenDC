//! The window for rack blueprints: the library of them, changing one, and
//! putting one down.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use opendc_data::geom::Tile;
use opendc_data::{Id, Registry};
use opendc_render::Rgba;
use opendc_sim::blueprint::{
    Blueprint, BlueprintEnd, BlueprintFile, BlueprintGear, BlueprintLook, BlueprintNeeds,
    BlueprintPlacement, BlueprintTarget, LeftOut, MAX_TAGS, PartTrouble, PoolChoice, Spot,
    Troubled,
};
use opendc_sim::plant::{End, Facing, Kind, Place};
use opendc_sim::server::{Design, Goods};
use opendc_sim::{Command, CommandError, GameState, MAX_NAME_CHARS, Money};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::areas::{Area, area_ghosts, gathered, piece_mark, piece_text, plan_picture};
use super::column::Column;
use super::finder::{self, Bar, By, Card};
use super::rack::standing_racks;
use super::servers::{action_button, row_colors};
use super::words::{fill, name_of};
use super::{Action, Hud, Screen, TOOLBAR_HEIGHT, World, text_area, utilities, wrapped};
use crate::blueprints::{Entry, Key};
use crate::catalog::{money, quantity};
use crate::gear::{end_label, label_of};
use crate::scene::{Ghost, Mark, Shape};
use crate::strings::Strings;
use crate::tools::Tool;

pub(super) const ROW: i32 = 13;
pub(super) const BUTTON: i32 = 16;
const LEFT: i32 = 168;
pub(super) const PICTURE: i32 = 264;
/// How many of an area can be put in a row, and how far apart.
const MOST_COPIES: i32 = 16;
const MOST_GAP: i32 = 12;
/// Racks shown side by side in a picture.
const SHOWN: usize = 4;

const LIST: WidgetId = WidgetId("blueprints.list", 0);
const PARTS: WidgetId = WidgetId("blueprints.parts", 0);
const ITEMS: WidgetId = WidgetId("blueprints.items", 0);
const DECIDE: WidgetId = WidgetId("blueprints.decide", 0);
const SUMMARY: WidgetId = WidgetId("blueprints.summary", 0);
const FILES: WidgetId = WidgetId("blueprints.files", 0);

const SERVER: Rgba = [92, 128, 196, 255];
const SWITCH: Rgba = [82, 150, 96, 255];
const STRIP: Rgba = [204, 146, 60, 255];
const RACK_FACE: Rgba = [58, 56, 52, 255];
/// Where a blueprint can be put, and where it cannot.
pub(super) const FITS: Rgba = [90, 210, 110, 200];
pub(super) const REFUSED: Rgba = [255, 90, 80, 200];

/// What the window asks of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlueprintAction {
    /// Looks at the folder again.
    Refresh,
    SaveNew(BlueprintFile),
    Replace(Key, BlueprintFile),
    Delete(Key),
    Duplicate(Key),
    /// Shows a folder, to pick a file in or a place to put one.
    Browse(PathBuf),
    Import(PathBuf),
    Export(Key, PathBuf),
    /// Opens the library's folder in the system's file browser.
    OpenFolder,
    /// Sets a blueprint out on the workbench, or an empty bench.
    OpenBench(Option<Key>),
    CloseBench,
    /// Keeps what is on the bench, over what it came from or as new.
    SaveBench {
        over: bool,
        name: String,
    },
}

/// Looking through folders for a file to take in, or for where to put one.
#[derive(Debug)]
struct Browsing {
    /// What is being put somewhere. None while a file is being picked.
    export: Option<Key>,
    at: PathBuf,
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

/// Picking racks on the map to save.
#[derive(Debug, Default)]
struct Saving {
    racks: BTreeSet<u32>,
    name: String,
}

/// A blueprint on its way to the site.
#[derive(Debug)]
pub(super) struct Placing {
    original: BlueprintFile,
    troubles: Vec<Troubled>,
    /// The parts whose stand-ins have been accepted.
    accepted: BTreeSet<Id>,
    /// Where it is to go. None while that is being picked on the map.
    target: Option<BlueprintTarget>,
    pools: BTreeMap<String, PoolChoice>,
    outside: BTreeMap<u16, Option<End>>,
    /// What it comes to, with what that was worked out from.
    look: Option<(LookKey, BlueprintLook)>,
    /// How an area is to be put down: mirrored, then turned, then so many of
    /// it in a row.
    mirrored: bool,
    turns: u8,
    repeats: u8,
    along_x: bool,
    gap: u8,
}

#[derive(Debug, PartialEq, Eq)]
struct LookKey {
    placement: BlueprintPlacement,
    plan: Option<u32>,
    /// Half hours of game time, so that it is not worked out all the time.
    time: u64,
    cash: Money,
    orders: usize,
    built: (usize, usize),
}

impl Placing {
    /// The blueprint with the stand-ins that have been accepted.
    fn blueprint(&self) -> Blueprint {
        let mut blueprint = self.original.blueprint.clone();
        for trouble in &self.troubles {
            if let Some(to) = &trouble.suggestion
                && self.accepted.contains(&trouble.part)
            {
                blueprint.replace_part(&trouble.part, to);
            }
        }
        if blueprint.is_area() {
            if self.mirrored {
                blueprint.mirror_area();
            }
            for _ in 0..self.turns {
                blueprint.turn_area();
            }
            if self.repeats > 1
                && let Some(row) = blueprint.repeated(self.repeats, self.along_x, self.gap)
            {
                blueprint = row;
            }
        }
        blueprint
    }

    pub(super) fn is_area(&self) -> bool {
        self.original.blueprint.is_area()
    }

    /// Turns or mirrors an area.
    pub(super) fn rearrange(&mut self, mirror: bool) {
        if mirror {
            // Mirrored as it stands, which comes before the turns.
            self.mirrored = !self.mirrored;
            self.turns = (4 - self.turns) % 4;
        } else {
            self.turns = (self.turns + 1) % 4;
        }
        self.outside.clear();
    }

    fn placement(&self) -> Option<BlueprintPlacement> {
        Some(BlueprintPlacement {
            name: self.original.name.clone(),
            blueprint: self.blueprint(),
            target: self.target?,
            pools: self.pools.clone(),
            outside: self.outside.clone(),
        })
    }
}

/// A copy of a blueprint being changed in the window.
#[derive(Debug)]
struct Editing {
    key: Key,
    file: BlueprintFile,
    /// A rack, or something in it.
    chosen: (usize, Option<Spot>),
}

/// What the window says while a blueprint is on the workbench.
#[derive(Debug, Default)]
pub struct BenchPanel {
    pub name: String,
    /// It can be saved over what it came from.
    pub mine: bool,
    /// How much of it could not be brought onto the bench.
    pub lost: usize,
}

#[derive(Debug, Default)]
pub struct BlueprintsState {
    entries: Vec<Entry>,
    broken: Vec<(String, String)>,
    chosen: Option<Key>,
    /// The one whose name and tags are in the fields.
    filled: Option<Key>,
    name: String,
    tags: String,
    deleting: bool,
    pub(super) said: Option<(String, bool)>,
    browsing: Option<Browsing>,
    saving: Option<Saving>,
    pub(super) placing: Option<Placing>,
    editing: Option<Editing>,
    bench: Option<BenchPanel>,
    /// The first rack in the picture.
    turned_to: usize,
    needs: Option<(Blueprint, u64, BlueprintNeeds)>,
    pub(super) area: Option<Area>,
    /// Whether the list of moves is up, and the one picked in it.
    pub(super) moves_shown: bool,
    pub(super) move_chosen: Option<u32>,
}

fn tags_of(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.split(',') {
        let tag = tag.trim();
        if !tag.is_empty() && !tags.iter().any(|t| t == tag) {
            tags.push(tag.to_owned());
        }
    }
    tags.truncate(MAX_TAGS);
    tags
}

fn units_in(blueprint: &Blueprint) -> usize {
    blueprint.racks.iter().map(|r| r.units.len()).sum()
}

/// What something in a rack is called.
fn gear_name(registry: &Registry, gear: &BlueprintGear) -> String {
    match gear {
        BlueprintGear::Server { name, .. } => name.clone(),
        BlueprintGear::Switch(part) | BlueprintGear::Pdu(part) => {
            name_of(registry, part).to_owned()
        }
        BlueprintGear::Chassis(design) => name_of(registry, &design.build.chassis).to_owned(),
    }
}

fn color_of(gear: &BlueprintGear) -> Rgba {
    match gear {
        BlueprintGear::Server { .. } => SERVER,
        BlueprintGear::Switch(_) | BlueprintGear::Chassis(_) => SWITCH,
        BlueprintGear::Pdu(_) => STRIP,
    }
}

fn goods_name(registry: &Registry, goods: &Goods, name: Option<&str>) -> String {
    match goods {
        Goods::Server(design) => match name {
            Some(name) => format!("{name} ({})", name_of(registry, &design.chassis)),
            None => name_of(registry, &design.chassis).to_owned(),
        },
        Goods::Part { part, .. } => name_of(registry, part).to_owned(),
        Goods::Chassis(design) => name_of(registry, &design.build.chassis).to_owned(),
        Goods::Client(_) => String::new(),
    }
}

/// The racks of a blueprint drawn from the front, each in a column. One on its
/// own has the names beside it.
fn picture(
    pass: &mut Pass<'_>,
    strings: &Strings,
    registry: &Registry,
    area: Rect,
    blueprint: &Blueprint,
    first: &mut usize,
    marked: Option<(usize, Option<Spot>)>,
) {
    pass.bevel(area, theme::WELL, false);
    let count = blueprint.racks.len();
    if count == 0 {
        return;
    }
    let shown = count.min(SHOWN);
    *first = (*first).min(count - shown);
    let mut inner = Rect::new(area.x + 4, area.y + 4, area.w - 8, area.h - 8);
    if count > SHOWN {
        let back = Rect::new(inner.x, inner.y, 16, BUTTON - 3);
        let on = Rect::new(inner.right() - 16, inner.y, 16, BUTTON - 3);
        if pass.button(WidgetId("blueprints.back", 0), back, "<", false, "") {
            *first = first.saturating_sub(1);
        }
        if pass.button(WidgetId("blueprints.on", 0), on, ">", false, "") {
            *first = (*first + 1).min(count - shown);
        }
        let range = fill(
            strings,
            "ui.blueprints.range",
            &[
                &(*first + 1).to_string(),
                &(*first + shown).to_string(),
                &count.to_string(),
            ],
        );
        let x = inner.x + (inner.w - pass.font().width(&range)) / 2;
        pass.text(x, inner.y + 3, &range, theme::TEXT_SOFT);
        inner = Rect::new(inner.x, inner.y + BUTTON, inner.w, inner.h - BUTTON);
    }
    let width = inner.w / shown as i32;
    for (column, number) in (*first..*first + shown).enumerate() {
        let rack = &blueprint.racks[number];
        let units = registry
            .rack
            .get(&rack.part)
            .map_or(0, |r| u16::from(r.spec.item.units))
            .max(blueprint.height_needed(registry, number))
            .max(1);
        let title = pass
            .font()
            .fit(name_of(registry, &rack.part), width.saturating_sub(4));
        let x = inner.x + width * column as i32;
        pass.text(x + 2, inner.y, &title, theme::HEADING);
        let top = inner.y + Font::LINE + 1;
        let tall = ((inner.bottom() - top) / i32::from(units)).clamp(1, 12);
        // One alone leaves half the room for names.
        let across = if count == 1 { 84 } else { width - 14 };
        let frame = Rect::new(x + 2, top, across, tall * i32::from(units) + 2);
        let mine = marked.is_some_and(|m| m == (number, None));
        let edge = if mine {
            theme::SELECTED
        } else {
            theme::OUTLINE
        };
        pass.fill(
            Rect::new(frame.x - 1, frame.y - 1, frame.w + 2, frame.h + 2),
            edge,
        );
        pass.fill(frame, RACK_FACE);
        // Where the next name can go without covering the last.
        let mut free_at = top;
        let mut held: Vec<_> = rack.units.iter().collect();
        held.sort_by_key(|u| std::cmp::Reverse(u.spot));
        let mut side = 0;
        for unit in held {
            let height = i32::from(
                opendc_sim::plant::Plant::height_of_kind(registry, &unit.gear.kind()).max(1),
            );
            let bar = match unit.spot {
                Spot::Unit(at) => {
                    let above = i32::from(units) - (i32::from(at) + height - 1);
                    Rect::new(
                        frame.x + 3,
                        top + 1 + above * tall,
                        frame.w - 6,
                        height * tall - 1,
                    )
                }
                Spot::Side(slot) => {
                    side += 1;
                    let x = frame.right() + 1 + i32::from(slot) * 4;
                    Rect::new(x, top + 1, 3, frame.h - 2)
                }
            };
            if marked == Some((number, Some(unit.spot))) {
                pass.fill(
                    Rect::new(bar.x - 2, bar.y - 1, bar.w + 4, bar.h + 2),
                    theme::TEXT_LIGHT,
                );
            }
            pass.fill(bar, color_of(&unit.gear));
            let name = gear_name(registry, &unit.gear);
            let at = match unit.spot {
                Spot::Unit(at) => at.to_string(),
                Spot::Side(slot) => (slot + 1).to_string(),
            };
            let key = match unit.spot {
                Spot::Unit(_) => "ui.blueprints.at_unit",
                Spot::Side(_) => "ui.blueprints.at_side",
            };
            let tip = fill(strings, key, &[&name, &at]);
            let id = WidgetId(
                "blueprints.unit",
                (number as u32) * 512
                    + match unit.spot {
                        Spot::Unit(u) => u32::from(u),
                        Spot::Side(s) => 256 + u32::from(s),
                    },
            );
            pass.region(id, bar, &tip);
            if count == 1 {
                let x = frame.right() + 14;
                let y = match unit.spot {
                    Spot::Unit(_) => bar.y + (bar.h - 7) / 2,
                    Spot::Side(_) => top + 2 + (side - 1) * Font::LINE,
                };
                let y = y.max(free_at);
                if y + Font::LINE <= area.bottom() {
                    let text = pass.font().fit(&tip, area.right() - x - 3);
                    pass.fill(Rect::new(x - 9, y + 3, 6, 1), color_of(&unit.gear));
                    pass.text(x, y, &text, theme::TEXT);
                    free_at = y + Font::LINE;
                }
            }
        }
    }
}

/// The rows that say what a blueprint is made of.
fn parts_rows(
    pass: &Pass<'_>,
    strings: &Strings,
    registry: &Registry,
    rect: Rect,
    needs: &BlueprintNeeds,
    rows: &mut Vec<(String, Rgba)>,
) {
    for (heading, lines) in [
        ("ui.blueprints.equipment", &needs.equipment),
        ("ui.blueprints.supplies", &needs.supplies),
    ] {
        if lines.is_empty() {
            continue;
        }
        rows.push((strings.get(heading), theme::HEADING));
        for line in lines {
            let name = goods_name(registry, &line.goods, line.name.as_deref());
            let text = fill(
                strings,
                "ui.blueprints.line",
                &[&line.count.to_string(), &name],
            );
            wrapped(pass, rect, &text, theme::TEXT, rows);
            let short = line.count.saturating_sub(line.stored);
            let (text, color) = if short == 0 {
                (strings.get("ui.blueprints.all_stored"), theme::MONEY)
            } else {
                let values = [line.stored.to_string(), short.to_string()];
                let text = fill(strings, "ui.blueprints.stored", &[&values[0], &values[1]]);
                (text, theme::TEXT_SOFT)
            };
            wrapped(pass, rect, &format!("  {text}"), color, rows);
        }
    }
}

/// The pieces a server could be swapped for: the game's designs and the
/// ready-made ones, by name.
fn server_choices(registry: &Registry, game: &GameState) -> Vec<(String, Design)> {
    let mut all: Vec<(String, Design)> = game
        .shop()
        .designs()
        .iter()
        .map(|d| (d.name.clone(), d.design.clone()))
        .collect();
    for entry in registry.server_design.values() {
        if let Ok(design) = Design::from_preset(registry, &entry.spec) {
            all.push((entry.name.clone(), design));
        }
    }
    all.retain(|(_, d)| opendc_sim::server::report(registry, d).complete());
    let mut seen: Vec<Design> = Vec::new();
    all.retain(|(_, d)| {
        let new = !seen.contains(d);
        seen.push(d.clone());
        new
    });
    all
}

/// What something could be swapped for, in order.
fn swaps(
    registry: &Registry,
    game: &GameState,
    blueprint: &Blueprint,
    rack: usize,
    spot: Option<Spot>,
) -> Vec<Swap> {
    let can = |id: &Id| {
        !matches!(
            game.part_trouble(registry, id),
            Some(PartTrouble::Missing | PartTrouble::WrongRegion | PartTrouble::NotSold)
        )
    };
    let Some(spot) = spot else {
        let needed = blueprint.height_needed(registry, rack);
        return registry
            .rack
            .iter()
            .filter(|(id, r)| u16::from(r.spec.item.units) >= needed && can(id))
            .map(|(id, _)| Swap::Rack(id.clone()))
            .collect();
    };
    let Some(unit) = blueprint
        .racks
        .get(rack)
        .and_then(|r| r.units.iter().find(|u| u.spot == spot))
    else {
        return Vec::new();
    };
    let room = |height: u8| match spot {
        Spot::Unit(at) => u16::from(height) <= blueprint.room_for(registry, rack, at),
        Spot::Side(_) => height == 0,
    };
    match &unit.gear {
        BlueprintGear::Server { .. } => server_choices(registry, game)
            .into_iter()
            .map(|(name, design)| BlueprintGear::Server {
                name,
                design: Box::new(design),
            })
            .filter(|g| {
                room(opendc_sim::plant::Plant::height_of_kind(
                    registry,
                    &g.kind(),
                ))
            })
            .map(Swap::Gear)
            .collect(),
        BlueprintGear::Switch(_) => registry
            .switch
            .iter()
            .filter(|(id, s)| room(s.spec.item.rack_units) && can(id))
            .map(|(id, _)| Swap::Gear(BlueprintGear::Switch(id.clone())))
            .collect(),
        // Its modules are chosen where the device is, not here.
        BlueprintGear::Chassis(_) => Vec::new(),
        BlueprintGear::Pdu(_) => registry
            .pdu
            .iter()
            .filter(|(id, p)| room(p.spec.item.rack_units) && can(id))
            .map(|(id, _)| Swap::Gear(BlueprintGear::Pdu(id.clone())))
            .collect(),
    }
}

#[derive(Clone, Debug)]
enum Swap {
    Rack(Id),
    Gear(BlueprintGear),
}

/// Whether a rack could be put on a tile: floored, with nothing on it.
fn free_floor(game: &GameState, tile: Tile) -> bool {
    game.campus().floor(tile).is_some()
        && game.campus().shelf(tile).is_none()
        && game.plant().standing_at(tile).next().is_none()
}

/// The empty rack on a tile, if there is one.
fn empty_rack(game: &GameState, tile: Tile) -> Option<u32> {
    game.plant()
        .standing_at(tile)
        .find(|(id, g)| {
            matches!(g.kind, Kind::Rack(_))
                && matches!(g.place, Place::Floor { .. })
                && game.plant().mounted(*id).next().is_none()
        })
        .map(|(id, _)| id)
}

impl Hud {
    /// What the library holds, as the game has just read it.
    pub fn show_blueprints(&mut self, entries: &[Entry], broken: &[(String, String)]) {
        let state = &mut self.blueprints;
        state.entries = entries.to_vec();
        state.broken = broken.to_vec();
        // A name may have changed.
        state.filled = None;
    }

    /// Picks one out in the library.
    pub fn choose_blueprint(&mut self, key: Key) {
        let state = &mut self.blueprints;
        state.chosen = Some(key);
        state.filled = None;
        state.deleting = false;
        state.editing = None;
        state.turned_to = 0;
    }

    /// Says how something asked of the library went.
    pub fn say_blueprints(&mut self, key: &str, value: &str, failed: bool) {
        let text = self.strings.with(key, value);
        self.blueprints.said = Some((text, failed));
    }

    pub fn blueprint_files(&mut self, at: PathBuf, folders: Vec<PathBuf>, files: Vec<PathBuf>) {
        if let Some(browsing) = &mut self.blueprints.browsing {
            browsing.at = at;
            browsing.folders = folders;
            browsing.files = files;
        }
    }

    /// Whether a folder is being looked through.
    pub fn browsing_blueprints(&self) -> bool {
        self.blueprints
            .browsing
            .as_ref()
            .is_some_and(|b| !b.at.as_os_str().is_empty())
    }

    pub fn set_bench_panel(&mut self, bench: Option<BenchPanel>) {
        self.blueprints.bench = bench;
        self.blueprints.deleting = false;
        if let Some(bench) = &self.blueprints.bench {
            self.blueprints.name.clone_from(&bench.name);
            self.blueprints.placing = None;
            self.blueprints.saving = None;
            self.blueprints.editing = None;
        }
        self.blueprints.filled = None;
    }

    /// A game has been begun or loaded.
    pub(super) fn forget_blueprint_work(&mut self) {
        let state = &mut self.blueprints;
        state.saving = None;
        state.placing = None;
        state.needs = None;
        state.bench = None;
        state.said = None;
        state.area = None;
        state.moves_shown = false;
    }

    /// Adds the racks clicked or boxed on the map to those being saved, or
    /// takes the one clicked away.
    pub fn pick_blueprint_racks(&mut self, racks: &[u32]) {
        let Some(saving) = &mut self.blueprints.saving else {
            return;
        };
        match racks {
            [one] => {
                if !saving.racks.remove(one) {
                    saving.racks.insert(*one);
                }
            }
            many => saving.racks.extend(many),
        }
    }

    /// Whether the blueprint being placed is of one rack only.
    fn placing_one(&self) -> bool {
        self.blueprints
            .placing
            .as_ref()
            .is_some_and(|p| !p.is_area() && p.original.blueprint.racks.len() == 1)
    }

    /// Sets down what is being placed: on the free floor there, or into the
    /// empty rack that stands there. Returns whether anything is being
    /// placed.
    pub fn aim_blueprint(&mut self, game: &GameState, tile: Tile, facing: Facing) -> bool {
        if self.aim_move(tile) {
            return true;
        }
        let one = self.placing_one();
        let Some(placing) = &mut self.blueprints.placing else {
            return false;
        };
        let facing = if placing.is_area() {
            Facing::PosY
        } else {
            facing
        };
        placing.target = Some(match empty_rack(game, tile).filter(|_| one) {
            Some(rack) => BlueprintTarget::Fill { rack },
            None => BlueprintTarget::Floor { tile, facing },
        });
        placing.look = None;
        // Choices of devices go by what they would lead to from there.
        placing.outside.clear();
        true
    }

    /// What to draw over the map: the blueprint under the pointer, or where it
    /// has been set down, or the racks being picked.
    pub fn blueprint_marks(
        &self,
        game: &GameState,
        pointer: Option<(Tile, Facing)>,
    ) -> (Vec<Ghost>, Vec<Mark>) {
        let (mut ghosts, mut marks) = (Vec::new(), Vec::new());
        let state = &self.blueprints;
        self.area_marks(game, pointer, &mut ghosts, &mut marks);
        if let Some(saving) = &state.saving {
            let tiles = saving.racks.iter().filter_map(|&r| game.plant().tile_of(r));
            marks.extend(tiles.map(|t| Mark::Tile(t, FITS)));
        }
        let Some(placing) = &state.placing else {
            return (ghosts, marks);
        };
        let blueprint = &placing.blueprint();
        let one = !blueprint.is_area() && blueprint.racks.len() == 1;
        let target = placing.target.or_else(|| {
            let (tile, facing) = pointer?;
            let facing = if blueprint.is_area() {
                Facing::PosY
            } else {
                facing
            };
            Some(match empty_rack(game, tile).filter(|_| one) {
                Some(rack) => BlueprintTarget::Fill { rack },
                None => BlueprintTarget::Floor { tile, facing },
            })
        });
        match target {
            Some(BlueprintTarget::Fill { rack }) => {
                if let Some(tile) = game.plant().tile_of(rack) {
                    marks.push(Mark::Tile(tile, FITS));
                }
            }
            Some(BlueprintTarget::Floor { tile, .. }) if blueprint.is_area() => {
                area_ghosts(game, blueprint, tile, &mut ghosts, &mut marks);
                // What the last working out found cannot go there.
                if let Some((key, look)) = &placing.look
                    && key.placement.target
                        == (BlueprintTarget::Floor {
                            tile,
                            facing: Facing::PosY,
                        })
                    && key.placement.blueprint == *blueprint
                {
                    for (what, _) in &look.preview.left_out {
                        if let LeftOut::Piece(piece) = what {
                            marks.push(piece_mark(*piece, REFUSED));
                        }
                    }
                }
            }
            Some(BlueprintTarget::Floor { tile, facing }) => {
                for ((at, facing), rack) in blueprint
                    .footprint(tile, facing)
                    .into_iter()
                    .zip(&blueprint.racks)
                {
                    if !game.campus().contains(at) {
                        continue;
                    }
                    let free = free_floor(game, at);
                    marks.push(Mark::Tile(at, if free { FITS } else { REFUSED }));
                    marks.push(Mark::Edge(facing.edge_of(at), FITS));
                    ghosts.push(Ghost {
                        shape: Shape::Rack {
                            tile: at,
                            facing,
                            part: rack.part.clone(),
                        },
                        allowed: free,
                        planned: false,
                    });
                }
            }
            None => {}
        }
        (ghosts, marks)
    }

    /// The way back to the window while it is closed and something waits for
    /// it: the workbench, racks being picked, or a blueprint being placed.
    pub(super) fn blueprint_return(
        &mut self,
        pass: &mut Pass<'_>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let area = self.area_return();
        let state = &self.blueprints;
        // What is being aimed can be turned while it is.
        let mut aiming = false;
        let text = if let Some(bench) = &state.bench {
            self.strings.with("ui.blueprints.return_bench", &bench.name)
        } else if let Some(saving) = &state.saving {
            let count = saving.racks.len().to_string();
            self.strings.with("ui.blueprints.return_picking", &count)
        } else if let Some(placing) = &state.placing {
            aiming = placing.is_area();
            let key = if placing.target.is_none() {
                "ui.blueprints.return_aiming"
            } else {
                "ui.areas.return_placing"
            };
            self.strings.with(key, &placing.original.name)
        } else if let Some(text) = area {
            aiming = self.aiming_area();
            text
        } else {
            return false;
        };
        let width = pass.font().width(&text) + 12;
        let turning = if aiming { 2 * 66 } else { 0 };
        let x = ((pass.screen().0 - width - turning) / 2).max(0);
        let rect = Rect::new(x, TOOLBAR_HEIGHT + 3, width, 16);
        pass.float(1000, rect);
        let tip = self.strings.get("ui.blueprints.return_help");
        if pass.button(WidgetId("blueprints.return", 0), rect, &text, false, &tip) {
            actions.push(Action::Open(Screen::Blueprints));
        }
        if aiming {
            for (i, key) in ["ui.areas.turn", "ui.areas.mirror"].into_iter().enumerate() {
                let rect = Rect::new(rect.right() + 2 + 66 * i as i32, rect.y, 64, 16);
                pass.float(1001 + i as u32, rect);
                let label = self.strings.get(key);
                let tip = self.strings.get(&format!("{key}.help"));
                if pass.button(
                    WidgetId("areas.return", i as u32),
                    rect,
                    &label,
                    false,
                    &tip,
                ) {
                    self.turn_aimed(i == 1);
                }
            }
        }
        true
    }

    pub(super) fn blueprints_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.blueprints");
        let area = pass.window(Screen::Blueprints.id(), &title, theme::TITLE_BROWN);
        if self.blueprints.bench.is_some() {
            self.bench_view(pass, world, area, actions);
        } else if self.blueprints.browsing.is_some() {
            self.browse_view(pass, area, actions);
        } else if self.blueprints.saving.is_some() {
            self.saving_view(pass, world, area, actions);
        } else if self.blueprints.placing.is_some() {
            self.placing_view(pass, world, area, actions);
        } else if self.blueprints.area.is_some() {
            self.area_view(pass, world, area, actions);
        } else if self.blueprints.moves_shown {
            self.moves_view(pass, world, area, actions);
        } else if self.blueprints.editing.is_some() {
            self.editing_view(pass, world, area, actions);
        } else {
            self.library_view(pass, world, area, actions);
        }
    }

    fn library_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let registry = world.registry;
        let cards: Vec<Card> = state
            .entries
            .iter()
            .map(|entry| {
                let blueprint = &entry.file.blueprint;
                let needs = world.real.blueprint_needs(registry, blueprint);
                let from = match &entry.key {
                    Key::Mine(_) => strings.get("ui.blueprints.mine"),
                    Key::Mod { id, .. } => registry.mods.get(id).unwrap_or(id).clone(),
                };
                let mut words: Vec<String> = blueprint
                    .units()
                    .map(|(_, u)| gear_name(registry, &u.gear))
                    .collect();
                words.dedup();
                Card {
                    name: entry.file.name.clone(),
                    words: words.join(" "),
                    tags: vec![
                        entry.file.tags.iter().map(|t| (0, t.clone())).collect(),
                        vec![(i64::from(!entry.is_mine()), from)],
                        vec![(
                            blueprint.racks.len() as i64,
                            strings.with("ui.blueprints.racks", &blueprint.racks.len().to_string()),
                        )],
                    ],
                    keys: vec![
                        needs.price.cents(),
                        i64::from(needs.max_w),
                        i64::try_from(entry.written).unwrap_or(i64::MAX),
                    ],
                }
            })
            .collect();
        let bar = Bar {
            filters: &finder::names(strings, &["tag", "from", "size"]),
            sorts: &[
                finder::sort(strings, "listed", By::Given),
                finder::sort(strings, "name", By::Name),
                finder::sort(strings, "cheapest", By::Low(0)),
                finder::sort(strings, "dearest", By::High(0)),
                finder::sort(strings, "power", By::High(1)),
                finder::sort(strings, "newest", By::High(2)),
            ],
        };
        // Room under the list for what works on the whole library.
        let moves = world.real.moves().count();
        let foot = (BUTTON + 2) * if moves > 0 { 5 } else { 4 };
        let left = Rect::new(area.x, area.y, LEFT, area.h - foot);
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "blueprints",
            "blueprints.find",
            left,
            &bar,
            &cards,
        );
        if found.changed {
            pass.scroll_to_top(LIST);
        }
        let shown = found.shown;
        let among = |k: &Key| {
            // After a search, what is chosen should be among what is shown.
            if found.changed {
                shown.iter().any(|&i| state.entries[i].key == *k)
            } else {
                state.entries.iter().any(|e| e.key == *k)
            }
        };
        if !state.chosen.as_ref().is_some_and(among) {
            state.chosen = shown.first().map(|&i| state.entries[i].key.clone());
        }
        let at = shown
            .iter()
            .position(|&i| Some(&state.entries[i].key) == state.chosen.as_ref());
        let entries = &state.entries;
        let clicked = pass.list(
            LIST,
            found.rest,
            ROW,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let entry = &entries[shown[i]];
                let color = row_colors(Some(i) == at)[0];
                let name = pass.font().fit(&entry.file.name, row.w - 6);
                pass.text(row.x + 3, row.y + 3, &name, color);
            },
        );
        if entries.is_empty() {
            let none = strings.get("ui.blueprints.none");
            let rows = pass.font().wrap(&none, found.rest.w - 8);
            for (i, line) in rows.iter().enumerate() {
                let y = found.rest.y + 4 + Font::LINE * i as i32;
                pass.text(found.rest.x + 4, y, line, theme::TEXT_SOFT);
            }
        } else if shown.is_empty() {
            finder::nothing(pass, strings, found.rest);
        }
        if let Some(i) = clicked {
            let key = entries[shown[i]].key.clone();
            if state.chosen.as_ref() != Some(&key) {
                state.chosen = Some(key);
                state.deleting = false;
                state.said = None;
                state.turned_to = 0;
                pass.scroll_to_top(PARTS);
            }
        }

        let mut y = left.bottom() + 3;
        let full = Rect::new(area.x, y, LEFT, BUTTON);
        let text = strings.get("ui.areas.select");
        let tip = strings.get("ui.areas.select.help");
        let mut select = pass.button(WidgetId("areas.select", 0), full, &text, false, &tip);
        y += BUTTON + 2;
        if moves > 0 {
            let full = Rect::new(area.x, y, LEFT, BUTTON);
            let text = strings.with("ui.areas.moves", &moves.to_string());
            if pass.button(WidgetId("areas.moves", 0), full, &text, false, "") {
                state.moves_shown = true;
                state.said = None;
            }
            y += BUTTON + 2;
        }
        let full = Rect::new(area.x, y, LEFT, BUTTON);
        let text = strings.get("ui.blueprints.from_site");
        let tip = strings.get("ui.blueprints.from_site.help");
        if pass.button(
            WidgetId("blueprints.from_site", 0),
            full,
            &text,
            false,
            &tip,
        ) {
            state.saving = Some(Saving::default());
            state.said = None;
            actions.push(Action::PickTool(Some(Tool::PickRacks)));
            actions.push(Action::Close(Screen::Blueprints));
        }
        y += BUTTON + 2;
        let half = (LEFT - 2) / 2;
        let pair = |i: i32, y: i32| Rect::new(area.x + (half + 2) * i, y, half, BUTTON);
        let text = strings.get("ui.blueprints.new");
        let tip = strings.get("ui.blueprints.new.help");
        if pass.button(
            WidgetId("blueprints.new", 0),
            pair(0, y),
            &text,
            false,
            &tip,
        ) {
            actions.push(Action::Blueprint(BlueprintAction::OpenBench(None)));
        }
        let text = strings.get("ui.blueprints.import");
        let tip = strings.get("ui.blueprints.import.help");
        if pass.button(
            WidgetId("blueprints.import", 0),
            pair(1, y),
            &text,
            false,
            &tip,
        ) {
            state.browsing = Some(Browsing {
                export: None,
                at: PathBuf::new(),
                folders: Vec::new(),
                files: Vec::new(),
            });
            state.said = None;
            actions.push(Action::Blueprint(BlueprintAction::Browse(PathBuf::new())));
        }
        y += BUTTON + 2;
        let text = strings.get("ui.blueprints.open_folder");
        let tip = strings.get("ui.blueprints.open_folder.help");
        if pass.button(
            WidgetId("blueprints.folder", 0),
            pair(0, y),
            &text,
            false,
            &tip,
        ) {
            actions.push(Action::Blueprint(BlueprintAction::OpenFolder));
        }
        let text = strings.get("ui.blueprints.refresh");
        let tip = strings.get("ui.blueprints.refresh.help");
        if pass.button(
            WidgetId("blueprints.refresh", 0),
            pair(1, y),
            &text,
            false,
            &tip,
        ) {
            actions.push(Action::Blueprint(BlueprintAction::Refresh));
        }

        let middle = Rect::new(area.x + LEFT + 4, area.y, PICTURE, area.h);
        let x = middle.right() + 4;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        let entry = state
            .chosen
            .as_ref()
            .and_then(|k| state.entries.iter().find(|e| e.key == *k))
            .cloned();
        // What went wrong or right goes under the picture.
        let mut notes = Vec::new();
        if let Some((text, failed)) = &state.said {
            let color = if *failed {
                theme::WARNING
            } else {
                theme::MONEY
            };
            notes.extend(
                pass.font()
                    .wrap(text, middle.w - 4)
                    .into_iter()
                    .map(|l| (l, color)),
            );
        }
        for (file, why) in state.broken.iter().take(3) {
            let text = fill(strings, "ui.blueprints.broken", &[file, why]);
            let line = pass.font().fit(&text, middle.w - 4);
            notes.push((line, theme::WARNING));
        }
        notes.truncate(5);
        let under = Font::LINE * notes.len() as i32;
        for (i, (line, color)) in notes.iter().enumerate() {
            let y = middle.bottom() - under + Font::LINE * i as i32;
            pass.text(middle.x + 2, y + 1, line, *color);
        }
        let Some(entry) = entry else {
            if select {
                self.begin_area(actions);
            }
            return;
        };
        let framed = Rect::new(middle.x, middle.y, middle.w, middle.h - under);
        let is_area = entry.file.blueprint.is_area();
        if is_area {
            plan_picture(pass, framed, &entry.file.blueprint);
        } else {
            picture(
                pass,
                strings,
                registry,
                framed,
                &entry.file.blueprint,
                &mut state.turned_to,
                None,
            );
        }

        // Name and tags, which the player's own can be given anew.
        if state.filled.as_ref() != Some(&entry.key) {
            state.filled = Some(entry.key.clone());
            state.name.clone_from(&entry.file.name);
            state.tags = entry.file.tags.join(", ");
        }
        let mine = entry.is_mine();
        let mut column = Column::new(right);
        if mine {
            let help = strings.get("ui.blueprints.name.help");
            column.field(pass, WidgetId("blueprints.name", 0), &mut state.name, &help);
            let help = strings.get("ui.blueprints.tags.help");
            let at = column.y;
            let typing = column.field(pass, WidgetId("blueprints.tags", 0), &mut state.tags, &help);
            if !typing && state.tags.is_empty() {
                let hint = strings.get("ui.blueprints.tags");
                pass.text(column.area.x + 4, at + 4, &hint, theme::TEXT_SOFT);
            }
            let name = state.name.trim().to_owned();
            let tags = tags_of(&state.tags);
            if !name.is_empty() && (name != entry.file.name || tags != entry.file.tags) {
                let text = strings.get("ui.blueprints.keep_name");
                if column.button(pass, WidgetId("blueprints.keep", 0), &text, true, "") {
                    let mut file = entry.file.clone();
                    file.name = name;
                    file.tags = tags
                        .into_iter()
                        .map(|t| t.chars().take(MAX_NAME_CHARS).collect())
                        .collect();
                    let action = BlueprintAction::Replace(entry.key.clone(), file);
                    actions.push(Action::Blueprint(action));
                }
            }
        } else {
            column.text(pass, &entry.file.name, theme::HEADING);
            if !entry.file.tags.is_empty() {
                column.text(pass, &entry.file.tags.join(", "), theme::TEXT_SOFT);
            }
            column.text(
                pass,
                &strings.get("ui.blueprints.ready_made"),
                theme::TEXT_SOFT,
            );
        }
        column.gap();

        let blueprint = &entry.file.blueprint;
        let tick = world.real.tick() / 30;
        if !state
            .needs
            .as_ref()
            .is_some_and(|(b, t, _)| b == blueprint && *t == tick)
        {
            let needs = world.real.blueprint_needs(registry, blueprint);
            state.needs = Some((blueprint.clone(), tick, needs));
        }
        let Some((_, _, needs)) = &state.needs else {
            return;
        };

        let buttons = (BUTTON + 2) * 3;
        let list = Rect::new(
            right.x,
            column.y,
            right.w,
            right.bottom() - buttons - column.y,
        );
        let mut rows = Vec::new();
        let size = fill(
            strings,
            "ui.blueprints.size",
            &[
                &blueprint.racks.len().to_string(),
                &units_in(blueprint).to_string(),
                &blueprint.cables.len().to_string(),
            ],
        );
        wrapped(pass, list, &size, theme::TEXT, &mut rows);
        if is_area {
            let (w, d) = blueprint.extent();
            let text = fill(strings, "ui.areas.size", &[&w.to_string(), &d.to_string()]);
            wrapped(pass, list, &text, theme::TEXT, &mut rows);
        }
        let price = strings.with("ui.blueprints.price", &money(needs.price));
        wrapped(pass, list, &price, theme::MONEY, &mut rows);
        let power = fill(
            strings,
            "ui.blueprints.power",
            &[
                &quantity("idle_w", needs.idle_w.into()),
                &quantity("max_w", needs.max_w.into()),
            ],
        );
        wrapped(pass, list, &power, theme::TEXT, &mut rows);
        let troubles = world.real.blueprint_troubles(registry, blueprint);
        if !troubles.is_empty() {
            let text = strings.with("ui.blueprints.troubled", &troubles.len().to_string());
            wrapped(pass, list, &text, theme::WARNING, &mut rows);
        }
        parts_rows(pass, strings, registry, list, needs, &mut rows);
        text_area(pass, PARTS, list, &rows);

        let half = (right.w - 2) / 2;
        let at = |i: i32| {
            Rect::new(
                right.x + (half + 2) * (i % 2),
                list.bottom() + 2 + (BUTTON + 2) * (i / 2),
                half,
                BUTTON,
            )
        };
        let button = |pass: &mut Pass<'_>, i: i32, key: &'static str, enabled: bool| {
            let text = strings.get(key);
            let tip = strings.get(&format!("{key}.help"));
            action_button(pass, WidgetId(key, 0), at(i), &text, enabled, &tip)
        };
        let mut place = None;
        if button(pass, 0, "ui.blueprints.place", true) {
            let troubles = world.real.blueprint_troubles(registry, blueprint);
            place = Some((entry.file.clone(), troubles));
            state.said = None;
            actions.push(Action::PickTool(Some(Tool::Blueprint)));
            actions.push(Action::Close(Screen::Blueprints));
        }
        // The workbench is a room of its own, which an area would not fit.
        if button(pass, 1, "ui.blueprints.bench", !is_area) {
            let action = BlueprintAction::OpenBench(Some(entry.key.clone()));
            actions.push(Action::Blueprint(action));
        }
        if button(
            pass,
            2,
            "ui.blueprints.change",
            mine && !blueprint.racks.is_empty(),
        ) {
            state.editing = Some(Editing {
                key: entry.key.clone(),
                file: entry.file.clone(),
                chosen: (0, None),
            });
            state.said = None;
        }
        if button(pass, 3, "ui.blueprints.duplicate", true) {
            let action = BlueprintAction::Duplicate(entry.key.clone());
            actions.push(Action::Blueprint(action));
        }
        if button(pass, 4, "ui.blueprints.export", true) {
            state.browsing = Some(Browsing {
                export: Some(entry.key.clone()),
                at: PathBuf::new(),
                folders: Vec::new(),
                files: Vec::new(),
            });
            state.said = None;
            actions.push(Action::Blueprint(BlueprintAction::Browse(PathBuf::new())));
        }
        let key = if state.deleting {
            "ui.blueprints.really_delete"
        } else {
            "ui.blueprints.delete"
        };
        if button(pass, 5, key, mine) {
            if state.deleting {
                state.deleting = false;
                actions.push(Action::Blueprint(BlueprintAction::Delete(
                    entry.key.clone(),
                )));
                state.chosen = None;
            } else {
                state.deleting = true;
            }
        }
        select &= place.is_none();
        if let Some((file, troubles)) = place {
            self.start_placing(file, troubles);
        } else if select {
            self.begin_area(actions);
        }
    }

    /// Takes a blueprint in hand, to be aimed at the map.
    pub(super) fn start_placing(&mut self, file: BlueprintFile, troubles: Vec<Troubled>) {
        self.blueprints.placing = Some(Placing {
            original: file,
            troubles,
            accepted: BTreeSet::new(),
            target: None,
            pools: BTreeMap::new(),
            outside: BTreeMap::new(),
            look: None,
            mirrored: false,
            turns: 0,
            repeats: 1,
            along_x: true,
            gap: 0,
        });
    }

    fn browse_view(&mut self, pass: &mut Pass<'_>, area: Rect, actions: &mut Vec<Action>) {
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(browsing) = &state.browsing else {
            return;
        };
        let taking = browsing.export.is_none();
        let mut y = area.y;
        let key = if taking {
            "ui.blueprints.pick_file"
        } else {
            "ui.blueprints.pick_folder"
        };
        pass.text(area.x, y, &strings.get(key), theme::HEADING);
        y += Font::LINE;
        let mut here = browsing.at.display().to_string();
        if browsing.at.as_os_str().is_empty() {
            here = strings.get("ui.saves.drives");
        }
        // The end of a long path says the most.
        if pass.font().width(&here) > area.w {
            while !here.is_empty() && pass.font().width(&format!("...{here}")) > area.w {
                here.remove(0);
            }
            here = format!("...{here}");
        }
        pass.text(area.x, y, &here, theme::TEXT);
        y += Font::LINE + 2;
        if let Some((text, true)) = &state.said {
            let line = pass.font().fit(text, area.w);
            pass.text(area.x, y, &line, theme::WARNING);
            y += Font::LINE + 2;
        }
        let list = Rect::new(area.x, y, area.w, area.bottom() - BUTTON - 3 - y);
        let folders = &browsing.folders;
        let files: &[PathBuf] = if taking { &browsing.files } else { &[] };
        let count = folders.len() + files.len();
        let number = opendc_data::fnv1a64(browsing.at.to_string_lossy().as_bytes()) as u32;
        let clicked = pass.list(
            WidgetId(FILES.0, number),
            list,
            ROW,
            count,
            Some(usize::MAX),
            |pass, i, row, _| {
                let (path, folder) = match folders.get(i) {
                    Some(path) => (path, true),
                    None => (&files[i - folders.len()], false),
                };
                let name = path.file_name().unwrap_or(path.as_os_str());
                let mut name = name.to_string_lossy().into_owned();
                if folder {
                    name.push('/');
                }
                let name = pass.font().fit(&name, row.w - 8);
                let color = if folder { theme::TEXT } else { theme::HEADING };
                pass.text(row.x + 3, row.y + 2, &name, color);
            },
        );
        if count == 0 {
            let none = strings.get("ui.blueprints.no_files");
            pass.text(list.x + 4, list.y + 4, &none, theme::TEXT_SOFT);
        }
        let export = browsing.export.clone();
        let at = browsing.at.clone();
        let mut picked = None;
        if let Some(i) = clicked {
            match folders.get(i) {
                Some(folder) => {
                    let action = BlueprintAction::Browse(folder.clone());
                    actions.push(Action::Blueprint(action));
                }
                None => picked = files.get(i - folders.len()).cloned(),
            }
        }
        let w = area.w / 4;
        let rect = |i: i32| Rect::new(area.x + w * i, list.bottom() + 3, w - 3, BUTTON);
        let up = strings.get("ui.saves.up");
        if pass.button(WidgetId("blueprints.up", 0), rect(0), &up, false, "")
            && let Some(above) = crate::saves::above(&at)
        {
            actions.push(Action::Blueprint(BlueprintAction::Browse(above)));
        }
        if let Some(key) = export {
            let label = strings.get("ui.blueprints.export_here");
            let id = WidgetId("blueprints.export_here", 0);
            let there = !at.as_os_str().is_empty();
            if action_button(pass, id, rect(1), &label, there, "") {
                state.browsing = None;
                actions.push(Action::Blueprint(BlueprintAction::Export(key, at)));
                return;
            }
        }
        let label = strings.get("ui.saves.cancel");
        if pass.button(WidgetId("blueprints.cancel", 0), rect(3), &label, false, "") {
            state.browsing = None;
        } else if let Some(file) = picked {
            state.browsing = None;
            actions.push(Action::Blueprint(BlueprintAction::Import(file)));
        }
    }

    fn saving_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(saving) = &mut state.saving else {
            return;
        };
        let standing = standing_racks(world.game);
        saving.racks.retain(|r| standing.contains(r));
        let left = Rect::new(area.x, area.y, LEFT + 40, area.h);
        let mut column = Column::new(left);
        let help = strings.get("ui.blueprints.picking.help");
        column.text(pass, &help, theme::TEXT);
        column.gap();
        let names: Vec<String> = saving
            .racks
            .iter()
            .map(|&r| label_of(strings, world.game, r))
            .collect();
        let count = strings.with("ui.blueprints.picked", &names.len().to_string());
        column.text(pass, &count, theme::HEADING);
        if !names.is_empty() {
            column.text(pass, &names.join(", "), theme::TEXT_SOFT);
        }
        column.gap();
        column.text(pass, &strings.get("ui.blueprints.name_it"), theme::HEADING);
        let help = strings.get("ui.blueprints.name.help");
        column.field(
            pass,
            WidgetId("blueprints.save_name", 0),
            &mut saving.name,
            &help,
        );
        let picked: Vec<u32> = saving.racks.iter().copied().collect();
        let blueprint = world
            .game
            .capture_blueprint(&picked)
            .filter(Blueprint::is_sound);
        let name = match saving.name.trim() {
            "" => names.first().cloned().unwrap_or_default(),
            typed => typed.to_owned(),
        };
        let text = strings.get("ui.blueprints.save");
        let mut done = false;
        if column.button(
            pass,
            WidgetId("blueprints.save", 0),
            &text,
            blueprint.is_some(),
            "",
        ) && let Some(blueprint) = blueprint.clone()
        {
            let file = BlueprintFile::new(&name, blueprint);
            actions.push(Action::Blueprint(BlueprintAction::SaveNew(file)));
            done = true;
        }
        let text = strings.get("ui.saves.cancel");
        if column.button(pass, WidgetId("blueprints.stop", 0), &text, true, "") {
            done = true;
        }
        if done {
            state.saving = None;
            actions.push(Action::PickTool(None));
            return;
        }
        // Picking goes on after another tool has been used.
        let text = strings.get("ui.blueprints.pick_on_map");
        if column.button(pass, WidgetId("blueprints.pick", 0), &text, true, "") {
            actions.push(Action::PickTool(Some(Tool::PickRacks)));
            actions.push(Action::Close(Screen::Blueprints));
        }
        let x = left.right() + 4;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        if let Some(blueprint) = blueprint {
            picture(
                pass,
                strings,
                world.registry,
                right,
                &blueprint,
                &mut state.turned_to,
                None,
            );
        }
    }

    fn editing_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(editing) = &mut state.editing else {
            return;
        };
        let registry = world.registry;
        let game = world.real;
        let blueprint = &mut editing.file.blueprint;
        // Racks, each with what is in it from the top down.
        let mut rows: Vec<(usize, Option<Spot>, String)> = Vec::new();
        for (number, rack) in blueprint.racks.iter().enumerate() {
            let name = name_of(registry, &rack.part);
            let text = fill(
                strings,
                "ui.blueprints.rack_row",
                &[&(number + 1).to_string(), name],
            );
            rows.push((number, None, text));
            let mut held: Vec<_> = rack.units.iter().collect();
            held.sort_by_key(|u| std::cmp::Reverse(u.spot));
            for unit in held {
                let at = match unit.spot {
                    Spot::Unit(u) => strings.with("ui.blueprints.u", &u.to_string()),
                    Spot::Side(_) => strings.get("ui.blueprints.side"),
                };
                let text = format!("   {at}  {}", gear_name(registry, &unit.gear));
                rows.push((number, Some(unit.spot), text));
            }
        }
        let mut at = rows
            .iter()
            .position(|r| (r.0, r.1) == editing.chosen)
            .unwrap_or(0);
        let left = Rect::new(area.x, area.y, LEFT + 20, area.h);
        let clicked = pass.list(ITEMS, left, ROW, rows.len(), Some(at), |pass, i, row, _| {
            let color = row_colors(i == at)[0];
            let text = pass.font().fit(&rows[i].2, row.w - 6);
            pass.text(row.x + 3, row.y + 3, &text, color);
        });
        if let Some(i) = clicked {
            at = i;
        }
        let Some(&(rack, spot, _)) = rows.get(at) else {
            return;
        };
        editing.chosen = (rack, spot);

        let middle = Rect::new(left.right() + 4, area.y, PICTURE - 30, area.h);
        picture(
            pass,
            strings,
            registry,
            middle,
            blueprint,
            &mut state.turned_to,
            Some((rack, spot)),
        );
        let x = middle.right() + 4;
        let mut column = Column::new(Rect::new(x, area.y, area.right() - x, area.h));

        let choices = swaps(registry, game, blueprint, rack, spot);
        let held = spot.and_then(|s| blueprint.racks[rack].units.iter().find(|u| u.spot == s));
        let now = choices.iter().position(|c| match (c, held) {
            (Swap::Rack(id), None) => *id == blueprint.racks[rack].part,
            (Swap::Gear(gear), Some(unit)) => *gear == unit.gear,
            _ => false,
        });
        let current = match held {
            Some(unit) => gear_name(registry, &unit.gear),
            None => name_of(registry, &blueprint.racks[rack].part).to_owned(),
        };
        column.text(pass, &current, theme::HEADING);
        let count = choices.len();
        let mut swap = None;
        for (id, key, by) in [
            ("blueprints.next", "ui.blueprints.swap_next", 1),
            (
                "blueprints.previous",
                "ui.blueprints.swap_previous",
                count.saturating_sub(1),
            ),
        ] {
            let usable = count > usize::from(now.is_some());
            let text = strings.get(key);
            let tip = strings.get("ui.blueprints.swap.help");
            if column.button(pass, WidgetId(id, 0), &text, usable, &tip) {
                let from = now.map_or(0, |n| (n + by) % count);
                swap = choices.get(from).cloned();
            }
        }
        let removable = spot.is_some() || blueprint.racks.len() > 1;
        let key = if spot.is_some() {
            "ui.blueprints.remove"
        } else {
            "ui.blueprints.remove_rack"
        };
        let mut remove = false;
        if column.button(
            pass,
            WidgetId("blueprints.remove", 0),
            &strings.get(key),
            removable,
            &strings.get("ui.blueprints.remove.help"),
        ) {
            remove = true;
        }
        column.gap();
        // The settings of what is picked.
        match spot {
            None => {
                let on = blueprint.racks[rack].rented;
                let text = strings.get("ui.blueprints.rented");
                if column.toggle(pass, WidgetId("blueprints.rented", 0), &text, on) {
                    blueprint.racks[rack].rented = !on;
                }
            }
            Some(spot) => {
                let unit = blueprint.racks[rack]
                    .units
                    .iter()
                    .find(|u| u.spot == spot)
                    .cloned();
                if let Some(unit) = unit.filter(|u| matches!(u.gear, BlueprintGear::Server { .. }))
                {
                    // No pool, then each the blueprint or the game has.
                    let mut pools: Vec<(String, Id)> = blueprint
                        .pools()
                        .into_iter()
                        .map(|(n, s)| (n.to_owned(), s.clone()))
                        .collect();
                    for pool in game.business().pools() {
                        if !pools.iter().any(|(n, _)| *n == pool.name) {
                            pools.push((pool.name.clone(), pool.system.clone()));
                        }
                    }
                    pools.sort();
                    let now = unit
                        .pool
                        .as_ref()
                        .and_then(|p| pools.iter().position(|(n, _)| *n == p.name));
                    let text = match &unit.pool {
                        Some(pool) => strings.with("ui.blueprints.pool", &pool.name),
                        None => strings.get("ui.blueprints.no_pool"),
                    };
                    let tip = strings.get("ui.blueprints.pool.help");
                    if column.button(pass, WidgetId("blueprints.pool", 0), &text, true, &tip) {
                        let next = match now {
                            None => 0,
                            Some(n) => n + 1,
                        };
                        let pool = pools.get(next).map(|(name, system)| {
                            opendc_sim::blueprint::BlueprintPool {
                                name: name.clone(),
                                system: system.clone(),
                            }
                        });
                        let found = blueprint.racks[rack]
                            .units
                            .iter_mut()
                            .find(|u| u.spot == spot);
                        if let Some(found) = found {
                            found.pool = pool;
                        }
                    }
                    if let Some(pool) = &unit.pool {
                        let system = name_of(registry, &pool.system);
                        column.text(pass, system, theme::TEXT_SOFT);
                    }
                }
            }
        }
        match (swap, spot) {
            (Some(Swap::Rack(part)), None) => blueprint.racks[rack].part = part,
            (Some(Swap::Gear(gear)), Some(spot)) => {
                blueprint.swap_unit(registry, rack, spot, gear);
            }
            _ => {}
        }
        if remove {
            match spot {
                Some(spot) => blueprint.remove_unit(rack, spot),
                None => blueprint.remove_rack(rack),
            }
            editing.chosen = (rack.min(blueprint.racks.len() - 1), None);
        }

        column.gap();
        let key = editing.key.clone();
        let file = editing.file.clone();
        let sound = file.blueprint.is_sound();
        let mut done = false;
        let text = strings.get("ui.blueprints.save_over");
        if column.button(pass, WidgetId("blueprints.over", 0), &text, sound, "") {
            let action = BlueprintAction::Replace(key, file.clone());
            actions.push(Action::Blueprint(action));
            done = true;
        }
        let text = strings.get("ui.blueprints.save_new");
        if column.button(pass, WidgetId("blueprints.as_new", 0), &text, sound, "") {
            actions.push(Action::Blueprint(BlueprintAction::SaveNew(file)));
            done = true;
        }
        let text = strings.get("ui.saves.cancel");
        if column.button(pass, WidgetId("blueprints.leave", 0), &text, true, "") {
            done = true;
        }
        if done {
            state.editing = None;
        }
    }

    fn placing_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        // In planning mode it goes into the plan in hand.
        let planning = self.plans_in_hand(world);
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(placing) = &mut state.placing else {
            return;
        };
        let registry = world.registry;
        let Some(placement) = placing.placement() else {
            let mut column = Column::new(Rect::new(area.x, area.y, LEFT + 80, area.h));
            let text = strings.with("ui.blueprints.aim", &placing.original.name);
            column.text(pass, &text, theme::HEADING);
            let key = if placing.original.blueprint.racks.len() == 1 {
                "ui.blueprints.aim_one"
            } else {
                "ui.blueprints.aim_many"
            };
            column.text(pass, &strings.get(key), theme::TEXT);
            column.gap();
            let text = strings.get("ui.blueprints.pick_on_map");
            if column.button(pass, WidgetId("blueprints.aim", 0), &text, true, "") {
                actions.push(Action::PickTool(Some(Tool::Blueprint)));
                actions.push(Action::Close(Screen::Blueprints));
            }
            let text = strings.get("ui.saves.cancel");
            if column.button(pass, WidgetId("blueprints.unaim", 0), &text, true, "") {
                state.placing = None;
                actions.push(Action::PickTool(None));
            }
            return;
        };
        let real = world.real;
        let carry = planning.is_none().then_some(false);
        let key = LookKey {
            placement: placement.clone(),
            plan: planning,
            time: real.tick() / 30,
            cash: real.company().cash,
            orders: real.shop().orders().len(),
            built: (
                real.plant().gear().count(),
                real.plant().links().count()
                    + planning
                        .and_then(|p| real.plan(p))
                        .map_or(0, |p| p.items().count()),
            ),
        };
        if !placing.look.as_ref().is_some_and(|(k, _)| *k == key) {
            let look = real.look_at_blueprint(registry, &placement, planning, carry);
            placing.look = Some((key, look));
        }
        let Some((_, look)) = &placing.look else {
            return;
        };
        let shown = look.world.as_ref().map_or(real, |w| &w.game);

        // What there is to decide, a line for each. A click changes it.
        enum Choose {
            Nothing,
            Accept(Id),
            Pool(String, PoolChoice),
            Outside(u16, Option<Option<End>>),
        }
        let arranging = placing.original.blueprint.is_area();
        let under = if arranging { (BUTTON + 2) * 2 } else { 0 };
        let left = Rect::new(area.x, area.y, 360, area.h - under);
        let width = left.w - 18;
        let mut rows: Vec<(String, Rgba, Choose)> = Vec::new();
        let mut line = |_: &Pass<'_>, text: &str, color: Rgba, choose: Choose| {
            rows.push((text.to_owned(), color, choose));
        };
        let heading = |key: &str| strings.get(key);
        if !placing.troubles.is_empty() {
            line(
                pass,
                &heading("ui.blueprints.troubles"),
                theme::HEADING,
                Choose::Nothing,
            );
            for trouble in &placing.troubles {
                let name = name_of(registry, &trouble.part);
                let why = match trouble.trouble {
                    PartTrouble::Missing => strings.get("ui.blueprints.trouble.missing"),
                    PartTrouble::Locked(n) => {
                        strings.with("ui.blueprints.trouble.locked", &n.to_string())
                    }
                    PartTrouble::NeedsResearch => strings.get("ui.blueprints.trouble.research"),
                    PartTrouble::WrongRegion => strings.get("ui.blueprints.trouble.region"),
                    PartTrouble::NotSold => strings.get("ui.blueprints.trouble.not_sold"),
                };
                let text = fill(strings, "ui.blueprints.trouble", &[name, &why]);
                line(pass, &text, theme::WARNING, Choose::Nothing);
                match &trouble.suggestion {
                    Some(to) => {
                        let accepted = placing.accepted.contains(&trouble.part);
                        let key = if accepted {
                            "ui.blueprints.using"
                        } else {
                            "ui.blueprints.use_instead"
                        };
                        let text = strings.with(key, name_of(registry, to));
                        let color = if accepted { theme::MONEY } else { theme::TEXT };
                        line(
                            pass,
                            &format!("  {text}"),
                            color,
                            Choose::Accept(trouble.part.clone()),
                        );
                    }
                    None => {
                        let text = strings.get("ui.blueprints.no_stand_in");
                        line(
                            pass,
                            &format!("  {text}"),
                            theme::TEXT_SOFT,
                            Choose::Nothing,
                        );
                    }
                }
            }
        }
        if !look.preview.outside.is_empty() {
            let key = if arranging {
                "ui.areas.edges"
            } else {
                "ui.blueprints.outside"
            };
            line(pass, &heading(key), theme::HEADING, Choose::Nothing);
            for outside in &look.preview.outside {
                let cable = &placement.blueprint.cables[outside.cable];
                let what = outer_text(strings, registry, cable);
                let led_to = |end: End| match end {
                    End::Breaker { panel, .. } => label_of(strings, shown, panel),
                    end => end_label(strings, shown, end),
                };
                let (to, color) = match outside.chosen {
                    Some(end) => {
                        let metres = outside
                            .options
                            .iter()
                            .find(|(e, _)| *e == end)
                            .map_or(0, |o| o.1);
                        let length = quantity("length_m", metres.into());
                        (format!("{} ({length})", led_to(end)), theme::TEXT)
                    }
                    None if outside.options.is_empty() => {
                        (strings.get("ui.blueprints.nowhere"), theme::TEXT_SOFT)
                    }
                    None => (
                        strings.get("ui.blueprints.left_unplugged"),
                        theme::TEXT_SOFT,
                    ),
                };
                // Each device in turn, and then nothing.
                let next = match outside.chosen {
                    Some(end) => {
                        let at = outside.options.iter().position(|(e, _)| *e == end);
                        let after = at.and_then(|a| outside.options.get(a + 1));
                        Some(after.map(|o| o.0))
                    }
                    None => outside.options.first().map(|o| Some(o.0)),
                };
                let text = fill(strings, "ui.blueprints.leads", &[&what, &to]);
                line(
                    pass,
                    &format!("  {text}"),
                    color,
                    Choose::Outside(outside.number, next),
                );
            }
        }
        if !look.preview.pools.is_empty() {
            line(
                pass,
                &heading("ui.blueprints.pools"),
                theme::HEADING,
                Choose::Nothing,
            );
            for (name, &choice) in &look.preview.pools {
                let mut all: Vec<PoolChoice> = real
                    .business()
                    .pools()
                    .iter()
                    .map(|p| PoolChoice::Join(p.number))
                    .collect();
                if !real.business().pools().iter().any(|p| p.name == *name) {
                    all.push(PoolChoice::New);
                }
                all.push(PoolChoice::Leave);
                let at = all.iter().position(|c| *c == choice).unwrap_or(0);
                let next = all[(at + 1) % all.len()];
                let what = match choice {
                    PoolChoice::Join(number) => {
                        let pool = real.business().pool(number);
                        let pool = pool.map_or("?", |p| p.name.as_str());
                        strings.with("ui.blueprints.join", pool)
                    }
                    PoolChoice::New => strings.with("ui.blueprints.new_pool", name),
                    PoolChoice::Leave => strings.get("ui.blueprints.leave_pool"),
                };
                let text = fill(strings, "ui.blueprints.leads", &[name, &what]);
                line(
                    pass,
                    &format!("  {text}"),
                    theme::TEXT,
                    Choose::Pool(name.clone(), next),
                );
            }
        }
        if !look.preview.left_out.is_empty() {
            line(
                pass,
                &heading("ui.blueprints.left_out"),
                theme::HEADING,
                Choose::Nothing,
            );
            let pieces = look.preview.left_out.iter().filter_map(|(what, why)| {
                let LeftOut::Piece(piece) = what else {
                    return None;
                };
                let why = why.map_or_else(
                    || strings.get("ui.blueprints.for_parts"),
                    |e| strings.get(e.key()),
                );
                Some((*piece, why))
            });
            for text in gathered(strings, pieces) {
                line(pass, &format!("  {text}"), theme::WARNING, Choose::Nothing);
            }
            // Many of one sort and reason are put together.
            let mut others: Vec<(String, usize)> = Vec::new();
            for (what, why) in &look.preview.left_out {
                if matches!(what, LeftOut::Piece(_)) {
                    continue;
                }
                let name = left_out_text(strings, registry, &placement.blueprint, *what);
                let why = why.map_or_else(
                    || {
                        let ends = cuts_off(&placement.blueprint, &look.preview.left_out, *what);
                        strings.get(if ends {
                            "ui.areas.for_ends"
                        } else {
                            "ui.blueprints.for_parts"
                        })
                    },
                    |e| strings.get(e.key()),
                );
                let text = fill(strings, "ui.blueprints.trouble", &[&name, &why]);
                match others.iter_mut().find(|o| o.0 == text) {
                    Some(other) => other.1 += 1,
                    None => others.push((text, 1)),
                }
            }
            for (mut text, count) in others {
                if count > 1 {
                    text = fill(strings, "ui.blueprints.line", &[&count.to_string(), &text]);
                }
                line(pass, &format!("  {text}"), theme::WARNING, Choose::Nothing);
            }
        }
        if rows.is_empty() {
            rows.push((
                strings.get("ui.blueprints.nothing_to_decide"),
                theme::TEXT_SOFT,
                Choose::Nothing,
            ));
        }
        let clicked = pass.list(
            DECIDE,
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
        let mut changed = None;
        if let Some((_, _, choose)) = clicked.and_then(|i| rows.into_iter().nth(i)) {
            changed = Some(choose);
        }

        let x = left.right() + 4;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        let mut text_rows = Vec::new();
        let buttons = if planning.is_some() { 3 } else { 5 };
        let summary = Rect::new(
            right.x,
            right.y,
            right.w,
            right.h - (BUTTON + 2) * buttons - 2,
        );
        wrapped(
            pass,
            summary,
            &placing.original.name,
            theme::HEADING,
            &mut text_rows,
        );
        if let Some(error) = look.error {
            wrapped(
                pass,
                summary,
                &strings.get(error.key()),
                theme::WARNING,
                &mut text_rows,
            );
        }
        if let Some(plan) = planning.and_then(|p| real.plan(p)) {
            let text = strings.with("ui.blueprints.goes_into", &plan.name);
            wrapped(pass, summary, &text, theme::TEXT, &mut text_rows);
        }
        let mut can_pay = look.error.is_none() && look.review.is_some();
        if let Some(review) = &look.review {
            if planning.is_none() {
                let text = utilities::charge(strings, review.cost);
                wrapped(pass, summary, &text, theme::MONEY, &mut text_rows);
                if let Some(error) = review.error {
                    can_pay = false;
                    let text = strings.get(error.key());
                    wrapped(pass, summary, &text, theme::WARNING, &mut text_rows);
                }
            }
            let to_order = !review.gear_to_order.is_empty() || !review.parts_to_order.is_empty();
            if planning.is_none() && to_order {
                text_rows.push((strings.get("ui.blueprints.to_order"), theme::HEADING));
                for (name, count) in &review.gear_to_order {
                    let text = fill(strings, "ui.blueprints.line", &[&count.to_string(), name]);
                    wrapped(pass, summary, &text, theme::TEXT, &mut text_rows);
                }
                for (stock, count) in &review.parts_to_order {
                    let mut name = name_of(registry, &stock.part).to_owned();
                    if stock.length_m > 0 {
                        let length = quantity("length_m", stock.length_m.into());
                        name = format!("{name}, {length}");
                    }
                    let text = fill(strings, "ui.blueprints.line", &[&count.to_string(), &name]);
                    wrapped(pass, summary, &text, theme::TEXT, &mut text_rows);
                }
            } else if planning.is_none() {
                let text = strings.get("ui.blueprints.from_store");
                wrapped(pass, summary, &text, theme::MONEY, &mut text_rows);
            }
        }
        text_area(pass, SUMMARY, summary, &text_rows);

        let mut column = Column::new(Rect::new(
            right.x,
            summary.bottom() + 2,
            right.w,
            right.bottom() - summary.bottom() - 2,
        ));
        let mut issue = None;
        let command = |carry: Option<bool>| Command::PlaceBlueprint {
            placement: Box::new(placement.clone()),
            plan: planning,
            carry,
        };
        if planning.is_some() {
            let text = strings.get("ui.blueprints.add_to_plan");
            let usable = look.error.is_none();
            if column.button(pass, WidgetId("blueprints.add", 0), &text, usable, "") {
                issue = Some(command(None));
            }
        } else {
            for (id, key, together) in [
                ("blueprints.stages", "ui.blueprints.in_stages", false),
                ("blueprints.together", "ui.blueprints.together", true),
            ] {
                let text = strings.get(key);
                let tip = strings.get(&format!("{key}.help"));
                if column.button(pass, WidgetId(id, 0), &text, can_pay, &tip) {
                    issue = Some(command(Some(together)));
                }
            }
            let text = strings.get("ui.blueprints.as_plan");
            let tip = strings.get("ui.blueprints.as_plan.help");
            // A plan can hold what is only locked or cannot yet be paid for.
            let id = WidgetId("blueprints.as_plan", 0);
            if column.button(pass, id, &text, true, &tip) {
                issue = Some(command(None));
            }
        }
        let mut turn = None;
        let (mut repeats, mut gap, mut along) = (0i32, 0i32, false);
        if arranging {
            let top = left.bottom() + 4;
            let cell =
                |x: i32, i: i32, w: i32| Rect::new(area.x + x, top + (BUTTON + 2) * i, w, BUTTON);
            let press = |pass: &mut Pass<'_>, key: &'static str, rect: Rect, on: bool| {
                let text = strings.get(key);
                let tip = strings.get(&format!("{key}.help"));
                pass.button(WidgetId(key, 1), rect, &text, on, &tip)
            };
            if press(pass, "ui.areas.turn", cell(0, 0, 80), false) {
                turn = Some(false);
            }
            if press(pass, "ui.areas.mirror", cell(82, 0, 80), placing.mirrored) {
                turn = Some(true);
            }
            let key = if placing.along_x {
                "ui.areas.along_x"
            } else {
                "ui.areas.along_y"
            };
            along = press(pass, key, cell(164, 0, 194), false);
            let step = |pass: &mut Pass<'_>, x: i32, id: &'static str, label: &str| {
                let minus = pass.button(WidgetId(id, 0), cell(x, 1, 16), "-", false, "");
                let plus = pass.button(WidgetId(id, 1), cell(x + 160, 1, 16), "+", false, "");
                let label = pass.font().fit(label, 140);
                let at = area.x + x + 18 + (140 - pass.font().width(&label)) / 2;
                pass.text(at, cell(x, 1, 16).y + 4, &label, theme::TEXT);
                i32::from(plus) - i32::from(minus)
            };
            let text = strings.with("ui.areas.copies", &placing.repeats.to_string());
            repeats = step(pass, 0, "areas.copies", &text);
            let text = strings.with("ui.areas.gap", &placing.gap.to_string());
            gap = step(pass, 182, "areas.gap", &text);
        }
        let mut gone = false;
        let text = strings.get("ui.blueprints.move");
        if column.button(pass, WidgetId("blueprints.move", 0), &text, true, "") {
            placing.target = None;
            actions.push(Action::PickTool(Some(Tool::Blueprint)));
            actions.push(Action::Close(Screen::Blueprints));
        }
        let text = strings.get("ui.saves.cancel");
        if column.button(pass, WidgetId("blueprints.drop", 0), &text, true, "") {
            gone = true;
        }
        match changed {
            Some(Choose::Accept(part)) => {
                if !placing.accepted.remove(&part) {
                    placing.accepted.insert(part);
                }
            }
            Some(Choose::Pool(name, choice)) => {
                placing.pools.insert(name, choice);
            }
            Some(Choose::Outside(number, Some(to))) => {
                placing.outside.insert(number, to);
            }
            _ => {}
        }
        if let Some(mirror) = turn {
            placing.rearrange(mirror);
        }
        if repeats != 0 || gap != 0 || along {
            let count = (i32::from(placing.repeats) + repeats).clamp(1, MOST_COPIES);
            // Only as many as one blueprint can hold.
            let mut one = placing.original.blueprint.clone();
            if placing.turns % 2 == 1 {
                one.turn_area();
            }
            let along_x = placing.along_x != along;
            let between = (i32::from(placing.gap) + gap).clamp(0, MOST_GAP);
            if count == 1 || one.repeated(count as u8, along_x, between as u8).is_some() {
                placing.repeats = count as u8;
            }
            placing.gap = between as u8;
            placing.along_x = along_x;
            placing.outside.clear();
        }
        if let Some(command) = issue {
            actions.push(Action::PlaceBlueprint(Box::new(command)));
        }
        if gone {
            state.placing = None;
        }
    }

    /// The tool for a blueprint has been put away before it was done with.
    pub fn cancel_blueprint_tool(&mut self, tool: &Tool) {
        let state = &mut self.blueprints;
        match tool {
            Tool::Blueprint if state.placing.as_ref().is_some_and(|p| p.target.is_none()) => {
                state.placing = None;
            }
            Tool::PickRacks => state.saving = None,
            _ => {}
        }
        self.cancel_area_tool(tool);
    }

    /// Starts saving these racks as a blueprint.
    pub(super) fn save_as_blueprint(&mut self, racks: &[u32]) {
        let state = &mut self.blueprints;
        state.saving = Some(Saving {
            racks: racks.iter().copied().collect(),
            name: String::new(),
        });
        state.placing = None;
        state.editing = None;
        state.browsing = None;
        state.said = None;
    }

    #[cfg(test)]
    pub(super) fn edit_chosen_blueprint(&mut self) {
        let state = &mut self.blueprints;
        let found = state
            .entries
            .iter()
            .find(|e| Some(&e.key) == state.chosen.as_ref());
        state.editing = found.map(|e| Editing {
            key: e.key.clone(),
            file: e.file.clone(),
            chosen: (0, None),
        });
    }

    /// Picks a row of the list being edited, counting racks and what is in
    /// them from the top.
    #[cfg(test)]
    pub(super) fn edit_blueprint_row(&mut self, row: usize) {
        let Some(editing) = &mut self.blueprints.editing else {
            return;
        };
        let rows = editing.file.blueprint.racks.iter().enumerate();
        let mut rows = rows.flat_map(|(number, rack)| {
            let mut held: Vec<Spot> = rack.units.iter().map(|u| u.spot).collect();
            held.sort_by_key(|&s| std::cmp::Reverse(s));
            std::iter::once((number, None)).chain(held.into_iter().map(move |s| (number, Some(s))))
        });
        if let Some(found) = rows.nth(row) {
            editing.chosen = found;
        }
    }

    /// Whether the map shows the workbench.
    pub(super) fn on_bench(&self) -> bool {
        self.blueprints.bench.is_some()
    }

    /// A blueprint has been put down.
    pub fn blueprint_placed(&mut self) {
        self.blueprints.placing = None;
    }

    fn bench_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.blueprints;
        let Some(bench) = &state.bench else {
            return;
        };
        let left = Rect::new(area.x, area.y, LEFT + 60, area.h);
        let mut column = Column::new(left);
        column.text(pass, &strings.get("ui.blueprints.on_bench"), theme::TEXT);
        column.gap();
        if bench.lost > 0 {
            let text = strings.with("ui.blueprints.bench_lost", &bench.lost.to_string());
            column.text(pass, &text, theme::WARNING);
            column.gap();
        }
        column.text(pass, &strings.get("ui.blueprints.name_it"), theme::HEADING);
        let help = strings.get("ui.blueprints.name.help");
        column.field(
            pass,
            WidgetId("blueprints.bench_name", 0),
            &mut state.name,
            &help,
        );
        let name = state.name.trim().to_owned();
        let racks = standing_racks(world.game);
        let there = !racks.is_empty() && !name.is_empty();
        let text = strings.get("ui.blueprints.save_over");
        if column.button(
            pass,
            WidgetId("blueprints.bench_over", 0),
            &text,
            there && bench.mine,
            "",
        ) {
            let action = BlueprintAction::SaveBench {
                over: true,
                name: name.clone(),
            };
            actions.push(Action::Blueprint(action));
        }
        let text = strings.get("ui.blueprints.save_new");
        if column.button(pass, WidgetId("blueprints.bench_new", 0), &text, there, "") {
            let action = BlueprintAction::SaveBench { over: false, name };
            actions.push(Action::Blueprint(action));
        }
        let text = strings.get("ui.blueprints.close_bench");
        let tip = strings.get("ui.blueprints.close_bench.help");
        if column.button(
            pass,
            WidgetId("blueprints.bench_close", 0),
            &text,
            true,
            &tip,
        ) {
            actions.push(Action::Blueprint(BlueprintAction::CloseBench));
        }
        let text = strings.get("ui.blueprints.hide");
        if column.button(pass, WidgetId("blueprints.bench_hide", 0), &text, true, "") {
            actions.push(Action::Close(Screen::Blueprints));
        }
        if let Some((text, failed)) = &state.said {
            column.gap();
            let color = if *failed {
                theme::WARNING
            } else {
                theme::MONEY
            };
            column.text(pass, text, color);
        }
        let x = left.right() + 4;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        if let Some(blueprint) = world.game.capture_blueprint(&racks) {
            picture(
                pass,
                strings,
                world.registry,
                right,
                &blueprint,
                &mut state.turned_to,
                None,
            );
        }
    }
}

/// Whether a cable is left out because something it joins is.
fn cuts_off(
    blueprint: &Blueprint,
    left_out: &[(LeftOut, Option<CommandError>)],
    what: LeftOut,
) -> bool {
    let LeftOut::Cable { cable } = what else {
        return false;
    };
    let Some(cable) = blueprint.cables.get(cable) else {
        return false;
    };
    [&cable.a, &cable.b].into_iter().any(|end| {
        left_out.iter().any(|(gone, _)| match (end, gone) {
            (BlueprintEnd::Here { rack, .. }, LeftOut::Rack { rack: r }) => {
                usize::from(*rack) == *r
            }
            (BlueprintEnd::Here { rack, spot, .. }, LeftOut::Unit { rack: r, spot: s }) => {
                usize::from(*rack) == *r && spot == s
            }
            (BlueprintEnd::Fixture { fixture, .. }, LeftOut::Fixture { fixture: f }) => {
                usize::from(*fixture) == *f
            }
            _ => false,
        })
    })
}

/// What a cable that leaves the racks was joined to.
fn outer_text(
    strings: &Strings,
    registry: &Registry,
    cable: &opendc_sim::blueprint::BlueprintCable,
) -> String {
    let outer = [&cable.a, &cable.b].into_iter().find(|e| e.is_outside());
    match outer {
        Some(BlueprintEnd::Switch { part, .. }) => name_of(registry, part).to_owned(),
        Some(BlueprintEnd::Uplink) => strings.get("ui.blueprints.to_internet"),
        Some(
            BlueprintEnd::Panel { part }
            | BlueprintEnd::Source { part }
            | BlueprintEnd::Feeds { part, .. },
        ) => name_of(registry, part).to_owned(),
        Some(BlueprintEnd::Utility) => strings.get("ui.areas.to_utility"),
        _ => String::new(),
    }
}

fn left_out_text(
    strings: &Strings,
    registry: &Registry,
    blueprint: &Blueprint,
    what: LeftOut,
) -> String {
    match what {
        LeftOut::Rack { rack } => {
            let name = blueprint
                .racks
                .get(rack)
                .map_or("?", |r| name_of(registry, &r.part));
            fill(
                strings,
                "ui.blueprints.rack_row",
                &[&(rack + 1).to_string(), name],
            )
        }
        LeftOut::Unit { rack, spot } => blueprint
            .racks
            .get(rack)
            .and_then(|r| r.units.iter().find(|u| u.spot == spot))
            .map_or_else(String::new, |u| gear_name(registry, &u.gear)),
        LeftOut::Cable { cable } => blueprint.cables.get(cable).map_or_else(String::new, |c| {
            let name = name_of(registry, &c.cable);
            match outer_text(strings, registry, c) {
                to if to.is_empty() => name.to_owned(),
                to => fill(strings, "ui.blueprints.cable_to", &[name, &to]),
            }
        }),
        LeftOut::Fixture { .. } => Hud::fixture_text(registry, blueprint, what),
        LeftOut::Piece(piece) => piece_text(strings, piece),
    }
}
