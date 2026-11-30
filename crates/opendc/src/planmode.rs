//! Planning on the screen: the site as it would be with the plan in hand, and
//! how planned things are drawn on the map.

use std::collections::BTreeSet;

use opendc_data::Registry;
use opendc_data::geom::{Edge, Tile};
use opendc_sim::campus::TraySlot;
use opendc_sim::planning::{Planned, PlannedWorld, SitePlan};
use opendc_sim::plant::{Kind, Place};
use opendc_sim::{Command, GameState};
use web_time::{Duration, Instant};

use crate::scene::{Ghost, Mark, Shape};

/// Marks what a plan adds to and what it takes from. A tint of the yellow
/// tile outline, the first shows green and the second red.
const ADDS: [u8; 4] = [90, 235, 255, 160];
const TAKES: [u8; 4] = [255, 90, 80, 190];
/// The same two for walls and lines, which are drawn in the color given.
const ADDS_EDGE: [u8; 4] = [90, 210, 110, 190];

/// How often the planned site is worked out again while only time passes.
const AGAIN_AFTER: Duration = Duration::from_millis(500);

/// Whether a command goes on being obeyed as it is while planning. The rest of
/// what cannot be planned is refused.
pub fn passes(command: &Command) -> bool {
    matches!(
        command,
        Command::SaveDesign { .. }
            | Command::DeleteDesign { .. }
            | Command::NewSitePlan { .. }
            | Command::RenameSitePlan { .. }
            | Command::DeleteSitePlan { .. }
            | Command::PlanEdit { .. }
            | Command::PlaceBlueprint { plan: Some(_), .. }
            | Command::Unplan { .. }
            | Command::CarryOut { .. }
            | Command::HoldPlan { .. }
    )
}

struct Cache {
    plan: Option<u32>,
    site: SitePlan,
    tick: u64,
    changes: u64,
    when: Instant,
    world: PlannedWorld,
}

/// The planned site, kept until it is out of date.
#[derive(Default)]
pub struct Planner {
    /// Whether the player is in planning mode.
    pub on: bool,
    cache: Option<Cache>,
}

impl Planner {
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Works the planned site out again if it is wanted and out of date.
    /// `changes` counts what has been done to the game.
    pub fn refresh(
        &mut self,
        registry: &Registry,
        game: &GameState,
        plan: Option<u32>,
        wanted: bool,
        changes: u64,
    ) {
        if !wanted {
            self.cache = None;
            return;
        }
        let site = plan.and_then(|p| game.plan(p));
        let now = Instant::now();
        let fresh = self.cache.as_ref().is_some_and(|c| {
            c.plan == plan
                && c.changes == changes
                && site.is_none_or(|s| *s == c.site)
                && (c.tick == game.tick() || now.duration_since(c.when) < AGAIN_AFTER)
        });
        if fresh {
            return;
        }
        let world = plan
            .and_then(|p| game.planned_world(registry, p))
            .unwrap_or_else(|| game.blank_planned_world(registry));
        self.cache = Some(Cache {
            plan,
            site: site.cloned().unwrap_or_default(),
            tick: game.tick(),
            changes,
            when: now,
            world,
        });
    }

    /// The game that the windows look into: the planned one in planning mode.
    pub fn shown<'a>(&'a self, game: &'a GameState) -> &'a GameState {
        if self.on { self.view(game) } else { game }
    }

    /// The game to look at and to try things on: the planned one, if it is
    /// wanted.
    pub fn view<'a>(&'a self, game: &'a GameState) -> &'a GameState {
        self.cache.as_ref().map_or(game, |c| &c.world.game)
    }
}

/// What a plan looks like over the site as it is built.
#[derive(Debug, Default)]
pub struct Overlay {
    /// What would be new, for the map to draw faintly.
    pub ghosts: Vec<Ghost>,
    /// The tiles and edges it would change.
    pub marks: Vec<Mark>,
}

impl Overlay {
    /// A tile near the middle of what the plan changes.
    pub fn anchor(&self) -> Option<Tile> {
        let tiles: BTreeSet<Tile> = self
            .marks
            .iter()
            .map(|m| match *m {
                Mark::Tile(tile, _) | Mark::Fill(tile, _) | Mark::Trench(tile) => tile,
                Mark::Edge(edge, _) => edge.tiles()[1],
            })
            .collect();
        let count = i32::try_from(tiles.len()).ok().filter(|&n| n > 0)?;
        let (x, y) = tiles.iter().fold((0, 0), |a, t| (a.0 + t.0, a.1 + t.1));
        let middle = (x / count, y / count);
        let far = |t: &Tile| (t.0 - middle.0).pow(2) + (t.1 - middle.1).pow(2);
        tiles.into_iter().min_by_key(far)
    }
}

fn ghost(shape: Shape) -> Ghost {
    Ghost {
        shape,
        allowed: true,
        planned: true,
    }
}

/// How a plan is shown over the site.
pub fn overlay(registry: &Registry, game: &GameState, plan: &SitePlan) -> Overlay {
    let campus = game.campus();
    let plant = game.plant();
    let mut found = Overlay::default();
    // The racks the plan would stand, by their numbers.
    let standing = |id: u32| -> Option<Tile> {
        let planned = plan.items().find_map(|(_, i)| match &i.change {
            Planned::New { made, place, .. } if *made == id => Some(*place),
            Planned::Place { gear, place } if *gear == id => Some(*place),
            _ => None,
        });
        match planned.or_else(|| plant.item(id).map(|g| g.place))? {
            Place::Floor { tile, .. }
            | Place::Yard { tile, .. }
            | Place::Wall { tile, .. }
            | Place::Roof { tile, .. } => Some(tile),
            _ => None,
        }
    };
    let tray_planned = |slot: TraySlot| {
        plan.items().any(
            |(_, i)| matches!(&i.change, Planned::Tray { slot: s, kind: Some(_) } if *s == slot),
        )
    };
    let shelf_planned = |tile: Tile| {
        plan.items().any(
            |(_, i)| matches!(&i.change, Planned::Shelf { tile: t, kind: Some(_) } if *t == tile),
        )
    };
    for (_, item) in plan.items() {
        let mut shapes: Vec<Shape> = Vec::new();
        let mut adds: Vec<Tile> = Vec::new();
        let mut takes: Vec<Tile> = Vec::new();
        let mut edges: Vec<(Edge, [u8; 4])> = Vec::new();
        let mut put = |kind: &Kind, place: Place| match place {
            _ if matches!(kind, Kind::Cooler(_)) => {
                if let Kind::Cooler(part) = kind
                    && let Some(unit) = registry.cooling_unit.get(part)
                {
                    shapes.extend(crate::tools::cooler_shape(unit.spec.item.role, place));
                }
                match place {
                    Place::Floor { tile, .. }
                    | Place::Yard { tile, .. }
                    | Place::Roof { tile, .. }
                    | Place::Wall { tile, .. } => adds.push(tile),
                    Place::Rack { .. } | Place::Side { .. } | Place::Store => {}
                }
            }
            Place::Floor { tile, facing }
            | Place::Yard { tile, facing }
            | Place::Roof { tile, facing } => {
                match kind {
                    Kind::Rack(part) => shapes.push(Shape::Rack {
                        tile,
                        facing,
                        part: part.clone(),
                    }),
                    Kind::Unit(part) => {
                        if let Some(unit) = registry.power_unit.get(part) {
                            shapes.push(Shape::Unit {
                                tile,
                                facing,
                                role: unit.spec.item.role,
                            });
                        }
                    }
                    _ => {}
                }
                adds.push(tile);
            }
            Place::Wall { tile, side } => {
                shapes.push(Shape::Panel {
                    edge: side.edge_of(tile),
                });
                adds.push(tile);
            }
            Place::Rack { rack, .. } | Place::Side { rack, .. } => {
                adds.extend(standing(rack));
            }
            Place::Store => {}
        };
        match &item.change {
            Planned::Land { tile } => adds.push(*tile),
            Planned::Floor { tile, kind } => match kind {
                Some(kind) => {
                    shapes.push(Shape::Floor {
                        tile: *tile,
                        kind: kind.clone(),
                    });
                    adds.push(*tile);
                }
                None => takes.push(*tile),
            },
            Planned::Wall { edge, kind } => match kind {
                Some(kind) => {
                    shapes.push(Shape::Wall {
                        edge: *edge,
                        kind: kind.clone(),
                    });
                    edges.push((*edge, ADDS_EDGE));
                }
                None => edges.push((*edge, TAKES)),
            },
            Planned::Tray { slot, kind } => match kind {
                Some(kind) => {
                    let joined = [(1, 0), (0, 1), (-1, 0), (0, -1)].map(|(dx, dy)| {
                        let next = TraySlot {
                            tile: (slot.tile.0 + dx, slot.tile.1 + dy),
                            ..*slot
                        };
                        campus.tray(next).is_some() || tray_planned(next)
                    });
                    shapes.push(Shape::Tray {
                        tile: slot.tile,
                        kind: kind.clone(),
                        overhead: slot.mount == opendc_data::defs::TrayMount::Overhead,
                        joined,
                    });
                    adds.push(slot.tile);
                }
                None => takes.push(slot.tile),
            },
            Planned::Shelf { tile, kind } => match kind {
                Some(kind) => {
                    let along_x = [-1, 1].into_iter().any(|dx| {
                        let next = (tile.0 + dx, tile.1);
                        campus.shelf(next).is_some() || shelf_planned(next)
                    });
                    shapes.push(Shape::Shelving {
                        tile: *tile,
                        kind: kind.clone(),
                        along_x,
                    });
                    adds.push(*tile);
                }
                None => takes.push(*tile),
            },
            Planned::NewLine { edge, plan, .. } => {
                if let Some(entry) = registry.utility_plan.get(plan) {
                    shapes.push(Shape::Hookup {
                        edge: *edge,
                        service: entry.spec.service,
                    });
                }
                edges.push((*edge, ADDS_EDGE));
            }
            Planned::MoveLine { hookup, edge } => {
                if let Some(line) = campus.hookup(*hookup) {
                    shapes.push(Shape::Hookup {
                        edge: *edge,
                        service: line.service(),
                    });
                    edges.push((line.edge, TAKES));
                }
                edges.push((*edge, ADDS_EDGE));
            }
            Planned::ChangeLine { hookup, .. } => {
                edges.extend(campus.hookup(*hookup).map(|l| (l.edge, ADDS_EDGE)));
            }
            Planned::DropLine { hookup } => {
                edges.extend(campus.hookup(*hookup).map(|l| (l.edge, TAKES)));
            }
            Planned::New { gear, place, .. } => put(gear, *place),
            Planned::Place { gear, place } => {
                if let Some(there) = plant.item(*gear) {
                    put(&there.kind, *place);
                    if let Place::Floor { tile, .. }
                    | Place::Yard { tile, .. }
                    | Place::Wall { tile, .. }
                    | Place::Roof { tile, .. } = there.place
                    {
                        takes.push(tile);
                    } else if let Place::Rack { rack, .. } | Place::Side { rack, .. } = there.place
                        && *place == Place::Store
                    {
                        takes.extend(standing(rack));
                    }
                }
            }
            Planned::Cable { .. }
            | Planned::Pull { .. }
            | Planned::Slot { .. }
            // Whatever they are for is marked already.
            | Planned::Join { .. }
            | Planned::Rent { .. } => {}
        }
        found.ghosts.extend(shapes.into_iter().map(ghost));
        found
            .marks
            .extend(adds.into_iter().map(|t| Mark::Tile(t, ADDS)));
        found
            .marks
            .extend(takes.into_iter().map(|t| Mark::Tile(t, TAKES)));
        found
            .marks
            .extend(edges.into_iter().map(|(e, c)| Mark::Edge(e, c)));
    }
    found
}
