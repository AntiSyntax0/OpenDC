//! Moving where a utility connection comes into the building.

mod common;

use common::*;
use opendc_data::defs::Service;
use opendc_data::geom::Edge;
use opendc_sim::plant::End;
use opendc_sim::{Command, CommandError as E, GameState, Money};

/// A wall of the room that a connection could come in at instead.
fn another_wall(world: &World, hookup: u32) -> Edge {
    let game = world.game();
    game.campus()
        .walls()
        .map(|(edge, _)| edge)
        .find(|&edge| {
            let command = Command::MoveHookup { hookup, edge };
            game.quote(&world.registry, &command).error.is_none()
        })
        .expect("a free outside wall")
}

fn cables_on(game: &GameState, hookup: u32) -> Vec<u32> {
    game.plant()
        .links()
        .filter(|(_, l)| {
            [l.a, l.b].into_iter().any(|end| {
                matches!(end, End::Uplink { hookup: h, .. } | End::Utility { hookup: h } if h == hookup)
            })
        })
        .map(|(n, _)| n)
        .collect()
}

#[test]
fn a_line_in_service_goes_dead_for_a_day_and_takes_its_cables_along() {
    let room = room("na");
    let (mut world, uplink, servers) = (room.world, room.uplink, room.servers);
    let cables = cables_on(world.game(), uplink);
    assert!(!cables.is_empty());
    let was = world.game().campus().hookup(uplink).unwrap().edge;
    assert_eq!(
        world.refused(Command::MoveHookup {
            hookup: uplink,
            edge: was
        }),
        E::NothingToDo
    );
    // A wall that the cables can still reach.
    let to = world
        .game()
        .campus()
        .walls()
        .map(|(edge, _)| edge)
        .find(|&edge| {
            world
                .game()
                .hookup_move_report(&world.registry, uplink, edge)
                .is_some_and(|r| r.dropped == 0 && r.rerun as usize == cables.len())
        })
        .expect("a wall the cables can reach");
    let command = Command::MoveHookup {
        hookup: uplink,
        edge: to,
    };
    let quote = world.game().quote(&world.registry, &command);
    assert!(quote.cost > Money::ZERO);
    world.apply(command);
    let hookup = world.game().campus().hookup(uplink).unwrap();
    assert_eq!(hookup.edge, to);
    assert!(hookup.active.is_none() && hookup.pending.is_some());
    assert!(
        !world
            .game()
            .network(&world.registry)
            .online
            .contains_key(&servers[0])
    );
    // The same cables, to be run again.
    assert_eq!(cables_on(world.game(), uplink), cables);
    world.settle();
    world.run(2 * DAY);
    assert!(
        world
            .game()
            .campus()
            .hookup(uplink)
            .unwrap()
            .active
            .is_some()
    );
    assert!(
        world
            .game()
            .network(&world.registry)
            .online
            .contains_key(&servers[0])
    );
}

#[test]
fn a_connection_still_on_order_only_pays_for_the_trench() {
    let mut world = World::new("na");
    let power = world
        .game()
        .campus()
        .hookups()
        .find(|(_, h)| h.service() == Service::Power)
        .map(|(n, _)| n)
        .unwrap();
    let to = another_wall(&world, power);
    // Moved while on order: first take a live one off, then order afresh.
    let from = world.game().campus().hookup(power).unwrap().edge;
    world.apply(Command::RemoveHookup { hookup: power });
    world.apply(Command::OrderHookup {
        plan: id("utility_plan/brightwater_17"),
        edge: from,
        express: false,
    });
    let (number, ready, paid) = world
        .game()
        .campus()
        .hookups()
        .find(|(_, h)| h.active.is_none())
        .map(|(n, h)| (n, h.pending.as_ref().unwrap().ready_tick, h.paid))
        .unwrap();
    let before = world.game().campus().hookup(number).unwrap().trench();
    world.apply(Command::MoveHookup {
        hookup: number,
        edge: to,
    });
    let hookup = world.game().campus().hookup(number).unwrap();
    assert_eq!(hookup.pending.as_ref().unwrap().ready_tick, ready);
    let per_tile = Money::from_units(
        world.registry.utility_plan[&id("utility_plan/brightwater_17")]
            .spec
            .trench_fee,
    );
    let longer = i64::from(hookup.trench()) - i64::from(before);
    assert_eq!(
        hookup.paid,
        paid.plus(Money::from_cents(per_tile.cents() * longer))
    );
}
