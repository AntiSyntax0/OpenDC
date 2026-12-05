//! Building with the mouse: what is selected, and the command that a click or
//! drag in the world stands for.

use opendc_data::defs::{CoolingRole, TrayMount, UnitRole};
use opendc_data::geom::{Axis, Edge, Rect, Tile};
use opendc_data::{Id, Registry};
use opendc_sim::campus::{MAX_PIECES, TraySlot};
use opendc_sim::plant::{Facing, Kind, MoveReport, Place, Placement, Plant, room_of};
use opendc_sim::{Command, CommandError, GameState, Quote};

use crate::scene::{Ghost, Mark, Shape};

const ALLOWED: [u8; 4] = [120, 230, 90, 255];
const REFUSED: [u8; 4] = [240, 70, 50, 255];
/// Where there is nothing to do, which is no cause for alarm.
const IDLE: [u8; 4] = [255, 255, 255, 255];

/// What the left button does in the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Buys land, or sells it.
    Land,
    /// A flooring, by its ID.
    Floor(Id),
    /// A wall or a door.
    Wall(Id),
    Tray(Id),
    /// Storeroom shelving, by its ID.
    Shelving(Id),
    /// Stands a rack from the store on the floor, or hangs a panel on a wall.
    Place {
        gear: u32,
        wall: bool,
    },
    /// Moves a rack that stands, or a panel that hangs, somewhere else.
    Move {
        gear: u32,
        wall: bool,
    },
    /// Picks the tiles a cable must run through. It gives no command.
    Via,
    /// Picks where a blueprint goes. It gives no command.
    Blueprint,
    /// Picks racks to save as a blueprint. It gives no command.
    PickRacks,
    /// Drags boxes over an area to copy or move. It gives no command.
    SelectArea,
    /// Marks the room of the clicked tile as the lobby.
    Lobby,
    /// Chooses another wall for a connection to come in at.
    MoveHookup {
        hookup: u32,
    },
    /// Chooses the wall where a connection that is being ordered enters.
    Hookup {
        plan: Id,
        express: bool,
    },
}

impl Tool {
    /// Whether the tool belongs to the build window.
    pub fn is_construction(&self) -> bool {
        matches!(
            self,
            Self::Land | Self::Floor(_) | Self::Wall(_) | Self::Tray(_) | Self::Shelving(_)
        )
    }

    /// The tool for `land`, or for the content with this ID.
    pub fn named(registry: &Registry, name: &str) -> Option<Self> {
        if name == "land" {
            return Some(Self::Land);
        }
        let id: Id = name.parse().ok()?;
        if registry.flooring.contains_key(&id) {
            Some(Self::Floor(id))
        } else if registry.wall.contains_key(&id) {
            Some(Self::Wall(id))
        } else if registry.tray.contains_key(&id) {
            Some(Self::Tray(id))
        } else if registry.shelving.contains_key(&id) {
            Some(Self::Shelving(id))
        } else if registry.utility_plan.contains_key(&id) {
            Some(Self::Hookup {
                plan: id,
                express: false,
            })
        } else {
            None
        }
    }
}

/// A drag from one world position to another, in tiles. A plain click, or the
/// pointer merely resting, starts and ends at the same place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub from: (f32, f32),
    pub to: (f32, f32),
}

fn tile((x, y): (f32, f32)) -> Tile {
    (x.floor() as i32, y.floor() as i32)
}

/// The nearest corner of the tile grid.
fn corner((x, y): (f32, f32)) -> (i32, i32) {
    (x.round() as i32, y.round() as i32)
}

pub fn nearest_edge((x, y): (f32, f32)) -> Edge {
    let (tx, ty) = tile((x, y));
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let sides = [
        (fy, Edge::new(tx, ty, Axis::X)),
        (1.0 - fy, Edge::new(tx, ty + 1, Axis::X)),
        (fx, Edge::new(tx, ty, Axis::Y)),
        (1.0 - fx, Edge::new(tx + 1, ty, Axis::Y)),
    ];
    sides
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("there are four sides")
        .1
}

/// The walls of a drag between grid corners: a straight line, or the outline of
/// a rectangle. Within one corner it is the single nearest edge.
fn wall_run(drag: Drag) -> Vec<Edge> {
    let (a, b) = (corner(drag.from), corner(drag.to));
    if a == b {
        return vec![nearest_edge(drag.to)];
    }
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    if y0 == y1 {
        (x0..x1).map(|x| Edge::new(x, y0, Axis::X)).collect()
    } else if x0 == x1 {
        (y0..y1).map(|y| Edge::new(x0, y, Axis::Y)).collect()
    } else {
        Rect::new(x0, y0, x1 - x0, y1 - y0).perimeter().collect()
    }
}

/// The tiles of an L-shaped path, going the longer way first.
fn tile_run(drag: Drag) -> Vec<Tile> {
    let (a, b) = (tile(drag.from), tile(drag.to));
    let wide = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
    let turn = if wide { (b.0, a.1) } else { (a.0, b.1) };
    let mut run = vec![a];
    for goal in [turn, b] {
        let mut at = *run.last().expect("the run has started");
        while at != goal && run.len() <= MAX_PIECES {
            at.0 += (goal.0 - at.0).signum();
            at.1 += (goal.1 - at.1).signum();
            run.push(at);
        }
    }
    run
}

fn area(drag: Drag) -> Rect {
    Rect::spanning(tile(drag.from), tile(drag.to))
}

/// Where something would stand with the pointer here: on the tile under it. A
/// rack faces the way it has been turned, or without one, the nearest side of
/// the tile. A panel hangs on the wall nearest the pointer.
fn standing_place(wall: bool, at: (f32, f32), turned: Option<Facing>) -> Place {
    let (tile, edge) = (tile(at), nearest_edge(at));
    let nearest = Facing::ALL
        .into_iter()
        .find(|f| f.edge_of(tile) == edge)
        .expect("the nearest side is one of the tile's own");
    let facing = turned.filter(|_| !wall).unwrap_or(nearest);
    if wall {
        Place::Wall { tile, side: facing }
    } else {
        Place::Floor { tile, facing }
    }
}

/// The tile under the pointer, and the way a rack put there would face.
pub fn floor_spot(at: (f32, f32), turned: Option<Facing>) -> (Tile, Facing) {
    match standing_place(false, at, turned) {
        Place::Floor { tile, facing } => (tile, facing),
        _ => unreachable!("a rack stands on the floor"),
    }
}

/// What a piece of gear does in the power chain, if it has a part in it.
pub fn unit_role(registry: &Registry, game: &GameState, gear: u32) -> Option<UnitRole> {
    let item = game.plant().item(gear)?;
    Plant::unit_of(registry, item).map(|u| u.role)
}

/// The role of a fan or air conditioner, and whether it is made for a roof.
fn cooling_role(registry: &Registry, game: &GameState, gear: u32) -> Option<(CoolingRole, bool)> {
    let item = game.plant().item(gear)?;
    Plant::cooler_of(registry, item).map(|u| (u.role, u.roof))
}

/// Transformers, generators, tanks and condensers stand in the yard and not on
/// a floor. What is made for a roof goes there.
fn where_it_goes(registry: &Registry, game: &GameState, gear: u32, place: Place) -> Place {
    let Place::Floor { tile, facing } = place else {
        return place;
    };
    match cooling_role(registry, game, gear) {
        Some((_, true)) => Place::Roof { tile, facing },
        Some((CoolingRole::Condenser, false)) => Place::Yard { tile, facing },
        Some(_) => place,
        None if unit_role(registry, game, gear).is_some_and(UnitRole::outdoors) => {
            Place::Yard { tile, facing }
        }
        None => place,
    }
}

/// What releasing the button would ask the simulation to do.
pub fn command(
    game: &GameState,
    registry: &Registry,
    tool: &Tool,
    remove: bool,
    drag: Drag,
    turned: Option<Facing>,
) -> Option<Command> {
    Some(match tool {
        Tool::Land if remove => Command::SellLand { area: area(drag) },
        Tool::Land => Command::BuyLand { area: area(drag) },
        Tool::Floor(_) if remove => Command::RemoveFloor { area: area(drag) },
        Tool::Floor(kind) => Command::LayFloor {
            area: area(drag),
            kind: kind.clone(),
        },
        Tool::Wall(kind) => {
            let door = registry.wall.get(kind)?.spec.door;
            // Doors go in one at a time, where the pointer is.
            let edges = if door {
                vec![nearest_edge(drag.to)]
            } else {
                wall_run(drag)
            };
            if remove {
                Command::RemoveWalls { edges }
            } else {
                Command::BuildWalls {
                    edges,
                    kind: kind.clone(),
                }
            }
        }
        Tool::Tray(kind) => {
            let tiles = tile_run(drag);
            if remove {
                let spec = &registry.tray.get(kind)?.spec;
                Command::RemoveTrays {
                    tiles,
                    mount: spec.mount,
                    carries: spec.carries,
                }
            } else {
                Command::LayTrays {
                    tiles,
                    kind: kind.clone(),
                }
            }
        }
        Tool::Shelving(kind) => {
            let tiles = tile_run(drag);
            if remove {
                Command::RemoveShelving { tiles }
            } else {
                Command::LayShelving {
                    tiles,
                    kind: kind.clone(),
                    // The way it was turned, not the way it was dragged.
                    along_y: matches!(turned, Some(Facing::PosY | Facing::NegY)),
                }
            }
        }
        Tool::Place { gear, wall } => Command::Install {
            items: vec![Placement {
                gear: *gear,
                place: where_it_goes(
                    registry,
                    game,
                    *gear,
                    standing_place(*wall, drag.to, turned),
                ),
            }],
        },
        Tool::Move { gear, wall } => Command::Move {
            gear: *gear,
            place: where_it_goes(
                registry,
                game,
                *gear,
                standing_place(*wall, drag.to, turned),
            ),
        },
        Tool::Lobby => Command::SetLobby {
            tile: Some(tile(drag.to)),
        },
        Tool::Via | Tool::Blueprint | Tool::PickRacks | Tool::SelectArea => return None,
        Tool::MoveHookup { hookup } => Command::MoveHookup {
            hookup: *hookup,
            edge: nearest_edge(drag.to),
        },
        Tool::Hookup { plan, express } => Command::OrderHookup {
            plan: plan.clone(),
            edge: nearest_edge(drag.to),
            express: *express,
        },
    })
}

/// The tool for standing up the next rack in the store, or hanging the next
/// panel, if there is one.
pub fn next_to_place(game: &GameState, wall: bool) -> Option<Tool> {
    game.plant()
        .stored()
        .find(|(_, g)| match g.kind {
            Kind::Rack(_) => !wall,
            Kind::Panel(_) => wall,
            _ => false,
        })
        .map(|(gear, _)| Tool::Place { gear, wall })
}

/// A command a tool would give, what it would cost and how to show it.
pub struct Preview {
    pub quote: Quote,
    pub marks: Vec<Mark>,
    /// What would be put there, to be drawn see-through.
    pub ghosts: Vec<Ghost>,
    /// Tiles of trench a new connection would need.
    pub trench: Option<usize>,
    /// What a move would do to the cables.
    pub moving: Option<MoveReport>,
}

impl Preview {
    /// What there is to say about it: nothing where nothing would happen, so
    /// that finishing a job does not look like a mistake.
    pub fn label(&self) -> Option<(Quote, Option<usize>)> {
        let idle = self.quote.error == Some(CommandError::NothingToDo);
        (!idle).then_some((self.quote, self.trench))
    }
}

/// Whether the tool's keys turn what it places. With `pointer`, the pointer
/// does it, so the side the front goes to is marked.
pub fn preview(game: &GameState, registry: &Registry, command: &Command, pointer: bool) -> Preview {
    let quote = game.quote(registry, command);
    let color = match quote.error {
        None => ALLOWED,
        Some(CommandError::NothingToDo) => IDLE,
        Some(_) => REFUSED,
    };
    let mut trench = None;
    let ghosts = if quote.error == Some(CommandError::NothingToDo) {
        Vec::new()
    } else {
        ghosts(game, registry, command)
    };
    let moving = match *command {
        Command::Move { gear, place } if quote.error.is_none() => {
            game.move_report(registry, Placement { gear, place })
        }
        Command::MoveHookup { hookup, edge } if quote.error.is_none() => {
            game.hookup_move_report(registry, hookup, edge)
        }
        _ => None,
    };
    // Equipment being put somewhere, new or moved.
    let standing = match command {
        Command::Install { items } => items.clone(),
        &Command::Move { gear, place } => vec![Placement { gear, place }],
        _ => Vec::new(),
    };
    let marks = match command {
        Command::BuyLand { area }
        | Command::SellLand { area }
        | Command::LayFloor { area, .. }
        | Command::RemoveFloor { area } => {
            // Only what is on the map is worth marking.
            let campus = game.campus();
            area.tiles()
                .filter(|&t| campus.contains(t))
                .map(|t| Mark::Tile(t, color))
                .collect()
        }
        // The walls themselves show where they would go.
        Command::BuildWalls { .. } if !ghosts.is_empty() => Vec::new(),
        Command::BuildWalls { edges, .. } | Command::RemoveWalls { edges } => edges
            .iter()
            .take(MAX_PIECES)
            .map(|&e| Mark::Edge(e, color))
            .collect(),
        Command::LayTrays { tiles, .. } | Command::RemoveTrays { tiles, .. } => {
            tiles.iter().map(|&t| Mark::Tile(t, color)).collect()
        }
        Command::LayShelving { tiles, .. } | Command::RemoveShelving { tiles } => {
            tiles.iter().map(|&t| Mark::Tile(t, color)).collect()
        }
        Command::Install { .. } | Command::Move { .. } => standing
            .iter()
            .flat_map(|item| match item.place {
                // When the pointer turns the rack, the side its front would
                // go to is marked.
                Place::Floor { tile, facing } | Place::Yard { tile, facing } if pointer => vec![
                    Mark::Tile(tile, color),
                    Mark::Edge(facing.edge_of(tile), color),
                ],
                Place::Floor { tile, .. } | Place::Yard { tile, .. } | Place::Roof { tile, .. } => {
                    vec![Mark::Tile(tile, color)]
                }
                // The panel itself shows which wall it would hang on.
                Place::Wall { tile, .. } => vec![Mark::Tile(tile, color)],
                Place::Store | Place::Rack { .. } | Place::Side { .. } => Vec::new(),
            })
            .collect(),
        // The room that would be the lobby.
        Command::SetLobby { tile: Some(tile) } => room_of(registry, game.campus(), *tile)
            .into_iter()
            .map(|t| Mark::Tile(t, color))
            .collect(),
        Command::OrderHookup { edge, .. } | Command::MoveHookup { edge, .. } => {
            let mut marks = vec![Mark::Edge(*edge, color)];
            if let Some(route) = game.campus().trench_route(*edge) {
                trench = Some(route.len());
                marks.extend(route.into_iter().map(Mark::Trench));
            }
            marks
        }
        _ => Vec::new(),
    };
    Preview {
        quote,
        marks,
        ghosts: ghosts
            .into_iter()
            .map(|g| g.colored(quote.error.is_none()))
            .collect(),
        trench,
        moving,
    }
}

/// A rack or panel where it would be.
fn standing_ghost(registry: &Registry, game: &GameState, item: Placement) -> Option<Ghost> {
    let gear = game.plant().item(item.gear)?;
    let shape = match (&gear.kind, item.place) {
        (Kind::Rack(part), Place::Floor { tile, facing }) => Shape::Rack {
            tile,
            facing,
            part: part.clone(),
        },
        (Kind::Panel(_), Place::Wall { tile, side }) => Shape::Panel {
            edge: side.edge_of(tile),
        },
        (Kind::Unit(_), Place::Floor { tile, facing } | Place::Yard { tile, facing }) => {
            Shape::Unit {
                tile,
                facing,
                role: unit_role(registry, game, item.gear)?,
            }
        }
        (Kind::Cooler(_), place) => {
            let (role, _) = cooling_role(registry, game, item.gear)?;
            cooler_shape(role, place)?
        }
        _ => return None,
    };
    Some(Ghost {
        shape,
        allowed: true,
        planned: false,
    })
}

/// A fan or air conditioner where it would be.
pub fn cooler_shape(role: CoolingRole, place: Place) -> Option<Shape> {
    Some(match place {
        Place::Wall { tile, side } => Shape::Hung {
            edge: side.edge_of(tile),
            role,
        },
        Place::Floor { tile, facing } | Place::Yard { tile, facing } => Shape::Cooler {
            tile,
            facing,
            role,
            roof: false,
        },
        Place::Roof { tile, facing } => Shape::Cooler {
            tile,
            facing,
            role,
            roof: true,
        },
        Place::Store | Place::Rack { .. } | Place::Side { .. } => return None,
    })
}

/// What a command would put in the world.
fn ghosts(game: &GameState, registry: &Registry, command: &Command) -> Vec<Ghost> {
    let campus = game.campus();
    let shape = |shape| Ghost {
        shape,
        allowed: true,
        planned: false,
    };
    match command {
        Command::LayFloor { area, kind } => area
            .tiles()
            .filter(|&t| campus.contains(t) && campus.floor(t).is_none_or(|f| &f.kind != kind))
            .take(MAX_PIECES)
            .map(|tile| {
                shape(Shape::Floor {
                    tile,
                    kind: kind.clone(),
                })
            })
            .collect(),
        Command::BuildWalls { edges, kind } => edges
            .iter()
            .filter(|&&e| campus.wall(e).is_none_or(|w| &w.kind != kind))
            .take(MAX_PIECES)
            .map(|&edge| {
                shape(Shape::Wall {
                    edge,
                    kind: kind.clone(),
                })
            })
            .collect(),
        Command::LayTrays { tiles, kind } => {
            let Some(spec) = registry.tray.get(kind).map(|t| &t.spec) else {
                return Vec::new();
            };
            let laid = |tile| {
                let slot = TraySlot {
                    tile,
                    mount: spec.mount,
                    carries: spec.carries,
                };
                tiles.contains(&tile) || campus.tray(slot).is_some()
            };
            tiles
                .iter()
                .map(|&tile| {
                    let (x, y) = tile;
                    // Toward +x, +y, -x and -y.
                    let joined = [(x + 1, y), (x, y + 1), (x - 1, y), (x, y - 1)].map(laid);
                    shape(Shape::Tray {
                        tile,
                        kind: kind.clone(),
                        overhead: spec.mount == TrayMount::Overhead,
                        joined,
                    })
                })
                .collect()
        }
        Command::LayShelving {
            tiles,
            kind,
            along_y,
        } => {
            let along_x = !along_y;
            tiles
                .iter()
                .map(|&tile| {
                    shape(Shape::Shelving {
                        tile,
                        kind: kind.clone(),
                        along_x,
                    })
                })
                .collect()
        }
        Command::Install { items } => items
            .iter()
            .filter_map(|item| standing_ghost(registry, game, *item))
            .collect(),
        &Command::Move { gear, place } => standing_ghost(registry, game, Placement { gear, place })
            .into_iter()
            .collect(),
        Command::OrderHookup { plan, edge, .. } => registry
            .utility_plan
            .get(plan)
            .map(|p| {
                shape(Shape::Hookup {
                    edge: *edge,
                    service: p.spec.service,
                })
            })
            .into_iter()
            .collect(),
        &Command::MoveHookup { hookup, edge } => game
            .campus()
            .hookup(hookup)
            .map(|h| {
                shape(Shape::Hookup {
                    edge,
                    service: h.service(),
                })
            })
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(from: (f32, f32), to: (f32, f32)) -> Drag {
        Drag { from, to }
    }

    #[test]
    fn a_click_picks_the_nearest_side_of_a_tile() {
        assert_eq!(nearest_edge((3.5, 7.1)), Edge::new(3, 7, Axis::X));
        assert_eq!(nearest_edge((3.5, 7.9)), Edge::new(3, 8, Axis::X));
        assert_eq!(nearest_edge((3.1, 7.5)), Edge::new(3, 7, Axis::Y));
        assert_eq!(nearest_edge((3.9, 7.5)), Edge::new(4, 7, Axis::Y));
        let click = drag((3.5, 7.1), (3.5, 7.1));
        assert_eq!(wall_run(click), [Edge::new(3, 7, Axis::X)]);
    }

    #[test]
    fn wall_drags_make_lines_or_rectangles() {
        let line = wall_run(drag((5.1, 2.0), (2.0, 1.9)));
        assert_eq!(line.len(), 3);
        assert!(line.iter().all(|e| e.axis == Axis::X && e.y == 2));
        let line = wall_run(drag((2.0, 2.0), (2.2, 6.0)));
        assert_eq!(line.len(), 4);
        assert!(line.iter().all(|e| e.axis == Axis::Y && e.x == 2));
        assert_eq!(wall_run(drag((1.0, 1.0), (4.0, 3.0))).len(), 10);
    }

    #[test]
    fn racks_stand_on_the_tile_with_their_front_to_the_nearest_side() {
        let place = standing_place(false, (3.9, 7.5), None);
        assert_eq!(
            place,
            Place::Floor {
                tile: (3, 7),
                facing: Facing::PosX
            }
        );
        let turned = standing_place(false, (3.9, 7.5), Some(Facing::NegX));
        assert_eq!(
            turned,
            Place::Floor {
                tile: (3, 7),
                facing: Facing::NegX
            }
        );
        // A panel goes on the wall that is pointed at, however racks are
        // turned.
        let place = standing_place(true, (3.5, 7.1), Some(Facing::PosX));
        assert_eq!(
            place,
            Place::Wall {
                tile: (3, 7),
                side: Facing::NegY
            }
        );
    }

    #[test]
    fn tray_paths_turn_once_and_stay_connected() {
        let run = tile_run(drag((1.5, 1.5), (5.5, 3.5)));
        assert_eq!(run.first(), Some(&(1, 1)));
        assert_eq!(run[4], (5, 1));
        assert_eq!(run.last(), Some(&(5, 3)));
        assert_eq!(run.len(), 7);
        for pair in run.windows(2) {
            let step = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            assert_eq!(step.0.abs() + step.1.abs(), 1);
        }
        assert_eq!(tile_run(drag((2.5, 2.5), (2.5, 2.5))), [(2, 2)]);
    }
}
