//! The workbench: a bare room that holds one blueprint, where it can be drawn
//! again with the ordinary tools. Nothing there costs anything, takes any
//! time or is locked, and it has nothing to do with the site.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::TrayCarries;
use opendc_data::geom::{Rect, Tile};
use opendc_data::{Id, Registry};

use super::{
    Blueprint, BlueprintCable, BlueprintEnd, BlueprintGear, BlueprintPlacement, BlueprintTarget,
    LeftOut, PoolChoice, Spot,
};
use crate::campus::Campus;
use crate::plant::{Kind, Place, Plant};
use crate::{Command, CommandError as E, GameState};

/// How wide and deep the room is, in tiles.
pub const BENCH_SIZE: i32 = 24;

#[derive(Clone, Debug)]
pub struct Workbench {
    pub game: GameState,
    /// The blueprint as it was brought in.
    original: Blueprint,
    /// What each rack of it became.
    racks: Vec<Option<u32>>,
    /// Where each piece of equipment that was brought in came from.
    from: BTreeMap<(u16, Spot), u32>,
    /// What could not be brought onto the bench. Saving loses it.
    pub left_out: Vec<(LeftOut, Option<E>)>,
}

/// Whether two pieces are of the same sort, so that one can take over the
/// cables of the other.
fn same_sort(a: &BlueprintGear, b: &Kind) -> bool {
    matches!(
        (a, b),
        (BlueprintGear::Server { .. }, Kind::Server { .. })
            | (BlueprintGear::Switch(_), Kind::Switch(_))
            | (BlueprintGear::Chassis(_), Kind::Chassis(_))
            | (BlueprintGear::Pdu(_), Kind::Pdu(_))
    )
}

impl GameState {
    /// The room before anything is put in it: the game's date, mains, prices,
    /// designs and pools, and nothing else.
    fn bare_room(&self, registry: &Registry) -> Result<GameState, E> {
        let mut room = self.plan_base();
        room.campus = Campus::bare(BENCH_SIZE, BENCH_SIZE);
        let mut plant = Plant::new(self.plant.region().clone(), u16::MAX);
        plant.feeders_on_trays = self.plant.feeders_on_trays;
        plant.allow_any_amount();
        // The network as the game has it, so that what only an expert sets
        // up stays on the bench.
        plant.net_level = self.plant.net_level;
        room.plant = plant;
        room.shop.take_orders_but(&BTreeSet::new());
        let pools: Vec<(String, Id)> = room
            .business
            .pools()
            .iter()
            .map(|p| (p.name.clone(), p.system.clone()))
            .collect();
        let network = room.business.levels().network;
        room.business = crate::business::Business::new(0);
        let mut levels = room.business.levels();
        levels.network = network;
        room.business.set_starting_levels(levels);
        room.business.unlock_all();
        for (name, system) in pools {
            room.business.create_pool(registry, &name, &system)?;
        }
        // A floor all over, with trays above it for every kind of cable.
        let floor = registry.flooring.keys().next().ok_or(E::UnknownItem)?;
        let all = Rect::new(0, 0, BENCH_SIZE, BENCH_SIZE);
        room.campus.lay_floor(registry, all, floor)?;
        room.campus.finish_all();
        let tiles: Vec<Tile> = all.tiles().collect();
        for carries in [TrayCarries::Data, TrayCarries::Power] {
            let tray = registry
                .tray
                .iter()
                .find(|(_, t)| t.spec.carries == carries)
                .ok_or(E::UnknownItem)?
                .0;
            room.campus.lay_trays(registry, &tiles, tray)?;
        }
        room.campus.finish_all();
        Ok(room)
    }

    /// Sets a blueprint out on a workbench.
    pub fn workbench(&self, registry: &Registry, blueprint: &Blueprint) -> Result<Workbench, E> {
        let mut room = self.bare_room(registry)?;
        let mut bench = Workbench {
            game: room.clone(),
            original: blueprint.clone(),
            racks: vec![None; blueprint.racks.len()],
            from: BTreeMap::new(),
            left_out: Vec::new(),
        };
        // An empty blueprint is a place to start from scratch.
        // The bench is for racks. An area is changed by putting it down.
        if blueprint.is_area() {
            return Err(E::BadBlueprint);
        }
        if !blueprint.racks.is_empty() {
            if !blueprint.is_sound() {
                return Err(E::BadBlueprint);
            }
            let troubles = room.blueprint_troubles(registry, blueprint);
            let unusable = GameState::unusable_parts(&troubles, true);
            let first = &blueprint.racks[0];
            // In the middle of the room.
            let span = |of: fn(&super::BlueprintRack) -> i32| {
                let all = blueprint.racks.iter().map(of);
                let (low, high) = all.fold((0, 0), |(l, h), v| (l.min(v), h.max(v)));
                (low + high) / 2
            };
            let middle = BENCH_SIZE / 2;
            let tile = (
                middle - span(|r| r.x) + first.x,
                middle - span(|r| r.y) + first.y,
            );
            let placement = BlueprintPlacement {
                name: String::new(),
                blueprint: blueprint.clone(),
                target: BlueprintTarget::Floor {
                    tile,
                    facing: first.facing,
                },
                pools: BTreeMap::new(),
                // Nothing outside the racks is here to be joined to.
                outside: blueprint
                    .outside()
                    .zip(0u16..)
                    .map(|(_, number)| (number, None))
                    .collect(),
            };
            let choices = room.pool_choices(&placement);
            debug_assert!(choices.values().all(|c| *c != PoolChoice::Leave));
            let pools = room.make_pools(registry, &placement);
            let drawn = room.draw_blueprint(registry, &placement, &pools, &unusable, &|_| true);
            bench.left_out = drawn.preview.left_out;
            bench.racks = drawn.racks;
            for (&(rack, spot), &gear) in &drawn.made {
                if let Ok(rack) = u16::try_from(rack) {
                    bench.from.insert((rack, spot), gear);
                }
            }
        }
        bench.game = room;
        Ok(bench)
    }
}

impl Workbench {
    /// Does something on the bench, at once and for nothing.
    pub fn apply(&mut self, registry: &Registry, command: &Command) -> Result<(), E> {
        let mut game = self.game.clone();
        game.draw_exactly(registry, command)?;
        // What is taken out of its place is gone from the bench.
        if let Command::Remove { gear } = command {
            for &gear in gear {
                game.plant.drop_planned(gear);
            }
        }
        self.game = game;
        Ok(())
    }

    /// The racks standing on the bench.
    pub fn standing(&self) -> Vec<u32> {
        self.game
            .plant()
            .gear()
            .filter(|(_, g)| matches!((&g.kind, g.place), (Kind::Rack(_), Place::Floor { .. })))
            .map(|(id, _)| id)
            .collect()
    }

    /// What is on the bench, as a blueprint. Cables that left the racks as it
    /// was brought in are kept for as long as there is something in the same
    /// place, of the same sort, with the socket free. None with no rack there.
    pub fn read(&self) -> Option<Blueprint> {
        let (mut blueprint, racks, spots) = self.game.capture_with_spots(&self.standing())?;
        let used = |blueprint: &Blueprint, end: &BlueprintEnd| {
            blueprint.cables.iter().any(|c| c.a == *end || c.b == *end)
        };
        let outside: Vec<BlueprintCable> = self.original.outside().cloned().collect();
        for cable in outside {
            let moved = |end: &BlueprintEnd| -> Option<BlueprintEnd> {
                let BlueprintEnd::Here { rack, spot, socket } = end else {
                    return Some(end.clone());
                };
                let was = &self
                    .original
                    .racks
                    .get(usize::from(*rack))?
                    .units
                    .iter()
                    .find(|u| u.spot == *spot)?
                    .gear;
                // What was brought in, wherever it is now, or else what has
                // taken its place.
                let brought = self.from.get(&(*rack, *spot)).copied();
                let now = brought.filter(|g| spots.contains_key(g)).or_else(|| {
                    let into = (*self.racks.get(usize::from(*rack))?)?;
                    let rack = u16::try_from(racks.iter().position(|&r| r == into)?).ok()?;
                    let taken = spots.iter().find(|&(_, at)| *at == (rack, *spot))?;
                    Some(*taken.0)
                })?;
                if !same_sort(was, &self.game.plant().item(now)?.kind) {
                    return None;
                }
                let &(rack, spot) = spots.get(&now)?;
                Some(BlueprintEnd::Here {
                    rack,
                    spot,
                    socket: *socket,
                })
            };
            let (Some(a), Some(b)) = (moved(&cable.a), moved(&cable.b)) else {
                continue;
            };
            let free = [&a, &b]
                .into_iter()
                .filter(|e| !e.is_outside())
                .all(|e| !used(&blueprint, e));
            if free {
                // Its group was numbered in the blueprint brought in, not this one.
                blueprint.cables.push(BlueprintCable {
                    a,
                    b,
                    group: None,
                    ..cable
                });
            }
        }
        Some(blueprint)
    }
}
