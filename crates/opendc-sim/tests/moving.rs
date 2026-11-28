//! Moving equipment that is already in place.

use opendc_data::geom::{Axis, Edge};
use opendc_sim::plant::{End, Facing, MoveReport, Place, Placement};
use opendc_sim::{Command, CommandError as E};

mod common;
use common::*;

fn stand(tile: (i32, i32), facing: Facing) -> Place {
    Place::Floor { tile, facing }
}

fn move_to(gear: u32, place: Place) -> Command {
    Command::Move { gear, place }
}

fn running(room: &Room) -> bool {
    let game = room.world.game();
    let power = game.power_flow(&room.world.registry);
    let network = game.network(&room.world.registry);
    room.servers
        .iter()
        .all(|s| power.running(*s) && network.online.contains_key(s))
}

#[test]
fn a_rack_turns_where_it_stands_without_any_work() {
    let mut room = room("na");
    let turn = move_to(room.rack, stand(RACK_A, Facing::NegX));
    let cash = room.world.game().company().cash;
    room.world.apply(turn.clone());
    let plant = room.world.game().plant();
    assert!(plant.item(room.rack).unwrap().installed);
    assert!(plant.jobs().next().is_none());
    assert_eq!(room.world.game().company().cash, cash);
    assert!(running(&room));
    assert_eq!(room.world.refused(turn), E::NothingToDo);
}

#[test]
fn a_rack_moves_with_what_is_in_it_and_its_cables_follow() {
    let mut room = room("na");
    let registry = &room.world.registry;
    let links = room.world.game().plant().links().count();
    // The next tile along, with tray taken there from where the rack was.
    let to = (RACK_A.0 + 1, RACK_A.1);
    let command = move_to(room.rack, stand(to, Facing::PosY));
    let placement = Placement {
        gear: room.rack,
        place: stand(to, Facing::PosY),
    };
    // Without tray there, the feed and the uplink cannot follow.
    let report = room.world.game().move_report(registry, placement).unwrap();
    assert_eq!(
        report,
        MoveReport {
            rerun: 0,
            dropped: 2
        }
    );
    room.world.lay("power_overhead", &[to]);
    room.world.lay("data_overhead", &[to]);
    room.world.run(DAY);
    let registry = &room.world.registry;
    let report = room.world.game().move_report(registry, placement).unwrap();
    assert_eq!(
        report,
        MoveReport {
            rerun: 2,
            dropped: 0
        }
    );

    room.world.apply(command);
    let plant = room.world.game().plant();
    assert_eq!(plant.links().count(), links);
    assert!(!plant.item(room.rack).unwrap().installed);
    for &server in &room.servers {
        assert_eq!(plant.tile_of(server), Some(to));
    }
    assert!(!running(&room));
    room.world.settle();
    assert!(running(&room));
    let replay = room.world.session.replay();
    assert_eq!(
        &replay.run(&room.world.registry).unwrap(),
        room.world.game()
    );
}

#[test]
fn cables_that_cannot_follow_become_spares() {
    let mut room = room("na");
    let spares = |room: &Room| -> u32 { room.world.game().plant().spares().map(|s| s.1).sum() };
    let before = spares(&room);
    let links = room.world.game().plant().links().count();
    // Away from every tray.
    room.world
        .apply(move_to(room.rack, stand(RACK_B, Facing::PosY)));
    // The cords and the cables inside the rack stay; the feed and the uplink
    // come out, with the breaker.
    assert_eq!(room.world.game().plant().links().count(), links - 2);
    assert!(spares(&room) >= before + 3);
    room.world.settle();
    assert!(!running(&room));
}

#[test]
fn a_move_needs_room_for_what_is_moved() {
    let mut room = room("na");
    let (rack, panel, switch) = (room.rack, room.panel, room.switch);
    let world = &mut room.world;
    // Off the floor, and onto shelves.
    assert_eq!(
        world.refused(move_to(rack, stand((2, 2), Facing::PosY))),
        E::NeedsFloor
    );
    assert_eq!(
        world.refused(move_to(rack, stand((27, 30), Facing::PosY))),
        E::SpaceTaken
    );
    assert_eq!(world.refused(move_to(rack, Place::Store)), E::NotMounted);
    // A panel can go along the wall, past the rule of one panel.
    let along = Place::Wall {
        tile: (PANEL.0 + 1, PANEL.1),
        side: Facing::NegY,
    };
    assert!(
        world
            .game()
            .campus()
            .wall(Edge::new(PANEL.0 + 1, PANEL.1, Axis::X))
            .is_some()
    );
    world.apply(move_to(panel, along));
    world.settle();
    // The switch can shift in its rack, into units it partly covers too.
    let Place::Rack { unit, .. } = world.game().plant().item(switch).unwrap().place else {
        panic!("the switch is in the rack");
    };
    world.apply(move_to(switch, Place::Rack { rack, unit: 30 }));
    assert_eq!(
        world.refused(move_to(switch, Place::Rack { rack, unit: 43 })),
        E::DoesNotFit
    );
    let other = world.servers()[0];
    let taken = world.game().plant().item(other).unwrap().place;
    assert_eq!(world.refused(move_to(switch, taken)), E::SpaceTaken);
    world.apply(move_to(switch, Place::Rack { rack, unit }));
    world.settle();
}

#[test]
fn equipment_still_waiting_for_the_technician_can_be_moved() {
    let mut room = room("na");
    let switch = room.switch;
    let rack = room.rack;
    room.world
        .apply(move_to(switch, Place::Rack { rack, unit: 30 }));
    room.world
        .apply(move_to(switch, Place::Rack { rack, unit: 31 }));
    let plant = room.world.game().plant();
    let installs = plant
        .jobs()
        .flat_map(|w| &w.tasks)
        .filter(|t| t.0 == opendc_sim::plant::Task::Install(switch))
        .count();
    assert_eq!(installs, 1);
    room.world.settle();
    assert!(running(&room));
    let uplink = End::Net {
        gear: switch,
        port: 23,
    };
    assert!(
        room.world
            .game()
            .plant()
            .link_at(uplink)
            .unwrap()
            .1
            .installed
    );
}
