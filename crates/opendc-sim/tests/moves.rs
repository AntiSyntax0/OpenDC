//! Cutting an area and moving it.

mod common;

use common::*;
use opendc_data::geom::{Rect, Tile};
use opendc_sim::blueprint::AreaParts;
use opendc_sim::business::ClientState;
use opendc_sim::moves::{MoveLook, MoveRequest, notice_relief};
use opendc_sim::plant::Place;
use opendc_sim::{Command, CommandError as E};

fn running(room: &Room) -> bool {
    let game = room.world.game();
    let power = game.power_flow(&room.world.registry);
    let network = game.network(&room.world.registry);
    room.servers
        .iter()
        .all(|s| power.running(*s) && network.online.contains_key(s))
}

fn only_racks() -> AreaParts {
    AreaParts {
        floor: false,
        walls: false,
        trays: false,
        shelves: false,
        panels: false,
        backup: false,
        ..AreaParts::default()
    }
}

/// Moves the first rack to where the second would stand, starting now.
fn along(room: &Room) -> MoveRequest {
    MoveRequest {
        name: "Along".into(),
        tiles: vec![RACK_A],
        parts: only_racks(),
        to: RACK_B,
        turns: 0,
        mirrored: false,
        order: Vec::new(),
        edges: Default::default(),
        remove_old: false,
        start: room.world.game().tick(),
        tell: false,
    }
}

/// A room with tray to where the second rack would stand.
fn ready(mut room: Room) -> Room {
    room.world.lay("power_overhead", &run_of((21, 31), RACK_B));
    room.world
        .lay("data_overhead", &run_of(RACK_A, RACK_B)[1..]);
    room.world.run(DAY);
    room
}

fn look(room: &Room, request: &MoveRequest) -> MoveLook {
    room.world
        .game()
        .look_at_move(&room.world.registry, request)
}

fn start(request: MoveRequest) -> Command {
    Command::MoveArea {
        request: Box::new(request),
    }
}

/// Passes time until no move is left.
fn finish(room: &mut Room) {
    for _ in 0..10 * DAY {
        if room.world.game().moves().next().is_none() {
            return;
        }
        room.world.run(1);
    }
    panic!(
        "never finished: {:?}",
        room.world.game().moves().collect::<Vec<_>>()
    );
}

#[test]
fn a_rack_is_moved_with_new_cables_and_runs_again() {
    let mut room = ready(room("na"));
    assert!(running(&room));
    let request = along(&room);
    let seen = look(&room, &request);
    assert_eq!(seen.error, None, "{seen:?}");
    assert!(seen.stays.is_empty() && seen.lost.is_empty(), "{seen:?}");
    assert_eq!(seen.steps.len(), 1);
    // The feed and the uplink cross the edge, and keep their other ends.
    assert_eq!(seen.edges.len(), 2, "{:?}", seen.edges);
    assert!(seen.edges.iter().all(|e| e.chosen.is_some()));
    assert!(seen.labor.cents() > 0 && seen.cost >= seen.labor);
    assert!(!seen.needs_notice);
    let cash = room.world.game().company().cash;
    room.world.apply_any(start(request));
    // The cables are paid for and ordered. Nothing is unplugged yet.
    assert!(room.world.game().company().cash < cash);
    assert!(running(&room));
    let mut down = 0;
    for _ in 0..10 * DAY {
        if room.world.game().moves().next().is_none() {
            break;
        }
        room.world.run(1);
        let waiting = room.world.game().moves().any(|(_, m)| !m.is_started());
        if waiting {
            assert!(running(&room), "down before it was moved");
        } else if !running(&room) {
            down += 1;
        }
    }
    finish(&mut room);
    room.world.settle();
    assert!(running(&room));
    assert!(down > 0 && down < DAY, "{down}");
    assert!(matches!(
        room.world.game().plant().item(room.rack).unwrap().place,
        Place::Floor { tile, .. } if tile == RACK_B
    ));
}

#[test]
fn a_move_waits_for_its_start_and_can_be_called_off() {
    let mut room = ready(room("na"));
    let mut request = along(&room);
    request.start += 2 * DAY;
    room.world.apply_any(start(request.clone()));
    let again = room.world.refused(start(request));
    assert_eq!(again, E::AlreadyMoving);
    room.world.run(DAY);
    assert!(running(&room));
    let (number, moving) = room.world.game().moves().next().unwrap();
    assert_eq!(moving.done(), 0);
    room.world.apply(Command::CancelMove { number });
    assert!(room.world.game().moves().next().is_none());
    assert_eq!(
        room.world.refused(Command::CancelMove { number }),
        E::UnknownMove
    );
    room.world.run(2 * DAY);
    assert!(running(&room));
}

#[test]
fn a_move_replays_the_same() {
    let mut room = ready(room("na"));
    let mut request = along(&room);
    request.start += 60;
    room.world.apply_any(start(request));
    // Part way through.
    room.world.run(70);
    assert!(room.world.game().moves().next().is_some());
    let replayed = room
        .world
        .session
        .replay()
        .run(&room.world.registry)
        .unwrap();
    assert_eq!(replayed.hash(), room.world.game().hash());
}

#[test]
fn what_has_no_room_stays_where_it_is() {
    let room = ready(room("na"));
    // Onto the shelving.
    let mut request = along(&room);
    request.to = (27, 30);
    let seen = look(&room, &request);
    assert!(seen.error.is_some(), "{seen:?}");
    // Onto itself.
    request.to = RACK_A;
    assert_eq!(look(&room, &request).error, Some(E::NothingToDo));
    // Far past what can be planned ahead.
    let mut request = along(&room);
    request.start += 200 * DAY;
    assert_eq!(look(&room, &request).error, Some(E::MoveTooFarOff));
}

#[test]
fn a_whole_room_is_built_anew_and_the_old_one_removed() {
    let mut room = room("na");
    let company = room.world.game().company();
    let amount = company.loan_limit.minus(company.loan);
    room.world.apply_any(Command::TakeLoan { amount });
    room.world.apply(Command::BuyLand {
        area: Rect::new(16, 16, 16, 10),
    });
    let tiles: Vec<Tile> = Rect::new(19, 29, 10, 8).tiles().collect();
    let request = MoveRequest {
        name: "Next door".into(),
        tiles: tiles.clone(),
        parts: AreaParts::default(),
        to: (19, 17),
        turns: 0,
        mirrored: false,
        order: Vec::new(),
        edges: Default::default(),
        remove_old: true,
        start: room.world.game().tick(),
        tell: false,
    };
    let seen = look(&room, &request);
    assert_eq!(seen.error, None, "{seen:?}");
    assert!(seen.stays.is_empty(), "{:?}", seen.stays);
    // The panel goes first.
    assert_eq!(seen.steps[0].gear, room.panel);
    assert_eq!(seen.steps[1].gear, room.rack);
    // Without tray from the new room to the street, the uplink is lost, and
    // said to be.
    assert_eq!(seen.lost.len(), 1, "{:?}", seen.lost);
    room.world.apply_any(start(request));
    finish(&mut room);
    room.world.settle();
    let game = room.world.game();
    let power = game.power_flow(&room.world.registry);
    assert!(room.servers.iter().all(|s| power.running(*s)));
    assert!(matches!(
        game.plant().item(room.rack).unwrap().place,
        Place::Floor { tile, .. } if tile == (21, 19)
    ));
    // Nothing is left of the old room but what could not be taken away.
    let left = tiles
        .iter()
        .filter(|&&t| game.campus().floor(t).is_some())
        .count();
    assert!(left < 10, "{left} tiles of floor left");
}

#[test]
fn notice_softens_how_much_it_is_minded() {
    assert_eq!(notice_relief(0), 0);
    assert_eq!(notice_relief(2), 0);
    assert_eq!(notice_relief(3), 20);
    assert_eq!(notice_relief(14), 75);
    assert_eq!(notice_relief(60), 75);
    assert!((3..14).all(|d| notice_relief(d) <= notice_relief(d + 1)));
}

#[test]
fn colocated_equipment_needs_notice() {
    let mut room = room("na");
    let rack = room.rack;
    room.world.apply(Command::SetColoRack { rack, on: true });
    for name in ["colo_1u", "colo_2u"] {
        let mut terms = opendc_sim::business::terms_from_template(
            &room.world.registry,
            &id(&format!("plan_template/{name}")),
        )
        .unwrap();
        terms.price = opendc_sim::Money::from_cents(terms.price.cents() * 7 / 10);
        terms.limit = 1;
        room.world.apply(Command::SavePlan {
            number: None,
            terms: Box::new(terms),
            keep_old_prices: false,
        });
    }
    // Clients are kept apart for the technician.
    room.world.apply(Command::SetLevel {
        skill: opendc_sim::Skill::Network,
        level: opendc_sim::Complexity::Technician,
    });
    room.world.run(30 * DAY);
    let mut room = ready(room);
    let client = room
        .world
        .game()
        .business()
        .clients()
        .find(|c| c.state == ClientState::Active)
        .unwrap()
        .number;
    let mut request = along(&room);
    let seen = look(&room, &request);
    assert!(
        seen.needs_notice && seen.affected.contains(&client),
        "{seen:?}"
    );
    assert_eq!(seen.error, Some(E::NeedsNotice));
    assert_eq!(room.world.refused(start(request.clone())), E::NeedsNotice);
    request.start += 5 * DAY;
    assert_eq!(look(&room, &request).error, Some(E::NeedsNotice));
    request.tell = true;
    let seen = look(&room, &request);
    assert_eq!(seen.error, None, "{seen:?}");
    assert_eq!(seen.relief, notice_relief(5));
    let mood = |room: &Room| {
        let business = room.world.game().business();
        business.client(client).unwrap().satisfaction
    };
    let before = mood(&room);
    let offered = |room: &Room| {
        room.world
            .game()
            .business()
            .colo_racks()
            .any(|r| r == room.rack)
    };
    room.world.apply_any(start(request));
    assert_eq!(mood(&room), before - 10);
    assert!(!offered(&room));
    finish(&mut room);
    room.world.settle();
    assert!(room.world.game().business().client(client).is_some());
    assert!(offered(&room));
    assert_eq!(
        room.world.game().business().client(client).unwrap().excused,
        notice_relief(5)
    );
}
