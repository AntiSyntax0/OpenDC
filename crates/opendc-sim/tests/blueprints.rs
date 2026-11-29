//! Rack blueprints: reading racks off the site and putting them down again.

mod common;

use common::*;
use opendc_data::geom::Tile;
use opendc_sim::blueprint::{
    Blueprint, BlueprintEnd, BlueprintFile, BlueprintFileError, BlueprintPlacement,
    BlueprintTarget, LeftOut, PartTrouble, PoolChoice, Spot,
};
use opendc_sim::planning::Planned;
use opendc_sim::plant::{Facing, Kind, Place};
use opendc_sim::{Command, CommandError as E, GameState};

/// The usual room, with money to spare, a pool for its servers, and trays on
/// to where a second rack can stand.
fn stocked_room(region: &str) -> Room {
    let mut room = room(region);
    let company = room.world.game().company();
    let amount = company.loan_limit.minus(company.loan);
    room.world.apply_any(Command::TakeLoan { amount });
    room.world.apply(Command::CreatePool {
        name: "Sites".into(),
        system: id("os/trestle"),
    });
    let pool = room.world.game().business().pools()[0].number;
    for &gear in &room.servers {
        room.world.apply(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    room.world.lay("data_overhead", &run_of((21, 31), RACK_B));
    room.world.lay("power_overhead", &run_of((21, 31), RACK_B));
    room.world.settle();
    room
}

fn captured(room: &Room) -> Blueprint {
    room.world.game().capture_blueprint(&[room.rack]).unwrap()
}

fn on_the_floor(blueprint: Blueprint, tile: Tile) -> BlueprintPlacement {
    BlueprintPlacement {
        name: "Copy".into(),
        blueprint,
        target: BlueprintTarget::Floor {
            tile,
            facing: Facing::PosY,
        },
        pools: Default::default(),
        outside: Default::default(),
    }
}

fn place(placement: &BlueprintPlacement, carry: Option<bool>) -> Command {
    Command::PlaceBlueprint {
        placement: Box::new(placement.clone()),
        plan: None,
        carry,
    }
}

/// What is in the one rack standing at a tile, as a blueprint.
fn at(game: &GameState, tile: Tile) -> Blueprint {
    let rack = game
        .plant()
        .standing_at(tile)
        .find(|(_, g)| matches!(g.kind, Kind::Rack(_)))
        .expect("a rack stands there")
        .0;
    game.capture_blueprint(&[rack]).unwrap()
}

#[test]
fn a_rack_is_read_off_the_site() {
    let room = stocked_room("na");
    let blueprint = captured(&room);
    assert!(blueprint.is_sound());
    assert_eq!(blueprint.racks.len(), 1);
    assert_eq!(blueprint.racks[0].part, id("rack/open_42"));
    assert_eq!(blueprint.racks[0].units.len(), 4);
    assert_eq!(blueprint.pools().len(), 1);
    // A feed, five cords and three network cables.
    assert_eq!(blueprint.cables.len(), 9);
    let leaving: Vec<_> = blueprint.outside().collect();
    assert_eq!(leaving.len(), 2);
    let outer: Vec<_> = leaving
        .iter()
        .flat_map(|c| [&c.a, &c.b])
        .filter(|e| e.is_outside())
        .collect();
    assert!(outer.contains(&&BlueprintEnd::Panel {
        part: id("panel/na_100")
    }));
    assert!(outer.contains(&&BlueprintEnd::Uplink));
    // Only standing racks can be read.
    let game = room.world.game();
    assert!(game.capture_blueprint(&[room.switch]).is_none());
    assert!(game.capture_blueprint(&[]).is_none());
}

#[test]
fn a_blueprint_is_built_beside_the_rack_it_came_from() {
    let mut room = stocked_room("na");
    let blueprint = captured(&room);
    let placement = on_the_floor(blueprint.clone(), RACK_B);
    let cash = room.world.game().company().cash;

    let look =
        room.world
            .game()
            .look_at_blueprint(&room.world.registry, &placement, None, Some(false));
    assert_eq!(look.error, None);
    assert!(look.preview.troubles.is_empty());
    // The uplink's one port is taken, and the panel has room.
    assert_eq!(look.preview.outside.len(), 2);
    let lost: Vec<_> = look.preview.left_out.iter().collect();
    assert!(
        lost.iter()
            .all(|(what, _)| matches!(what, LeftOut::Cable { .. })),
        "{lost:?}"
    );
    let review = look.review.unwrap();
    assert!(review.cost > Default::default());
    assert_eq!(review.error, None);
    // Looking changes nothing.
    assert_eq!(room.world.game().plans().count(), 0);
    assert_eq!(room.world.game().company().cash, cash);

    room.world.apply(place(&placement, Some(false)));
    assert_eq!(cash.minus(room.world.game().company().cash), review.cost);
    room.world.settle();
    room.world.run(DAY);
    // The passing plan is gone once all of it is done.
    assert_eq!(room.world.game().plans().count(), 0);
    let copy = at(room.world.game(), RACK_B);
    assert_eq!(copy.racks, blueprint.racks);
    assert_eq!(
        copy.cables.len(),
        blueprint.cables.len() - look.preview.left_out.len()
    );
    let game = room.world.game();
    assert_eq!(game.business().members().count(), 4);
}

#[test]
fn everything_can_wait_for_the_last_delivery() {
    let mut room = stocked_room("na");
    let placement = on_the_floor(captured(&room), RACK_B);
    room.world.apply(place(&placement, Some(true)));
    assert_eq!(room.world.game().plant().standing_at(RACK_B).count(), 0);
    room.world.settle();
    room.world.run(DAY);
    assert_eq!(room.world.game().plans().count(), 0);
    assert_eq!(at(room.world.game(), RACK_B).racks[0].units.len(), 4);
}

#[test]
fn a_blueprint_can_be_put_down_as_a_plan_only() {
    let mut room = stocked_room("na");
    let placement = on_the_floor(captured(&room), RACK_B);
    let cash = room.world.game().company().cash;
    room.world.apply(place(&placement, None));
    assert_eq!(room.world.game().company().cash, cash);
    let (_, plan) = room.world.game().plans().next().unwrap();
    assert_eq!(plan.name, "Copy");
    assert!(!plan.passing);
    let joins = plan
        .items()
        .filter(|(_, i)| matches!(i.change, Planned::Join { .. }))
        .count();
    assert_eq!(joins, 2);
    assert_eq!(room.world.game().plant().standing_at(RACK_B).count(), 0);
    // A second one goes into the same plan.
    let more = on_the_floor(captured(&room), (25, 31));
    let before = plan.items().count();
    room.world.apply(Command::PlaceBlueprint {
        placement: Box::new(more),
        plan: Some(1),
        carry: None,
    });
    let plan = room.world.game().plan(1).unwrap();
    assert!(plan.items().count() > before);
}

#[test]
fn an_empty_rack_can_be_filled() {
    let mut room = stocked_room("na");
    let blueprint = captured(&room);
    room.world.part("rack/open_42", 1);
    room.world.settle();
    let empty = room.world.all("rack/open_42")[1];
    room.world.place(
        empty,
        Place::Floor {
            tile: RACK_B,
            facing: Facing::PosY,
        },
    );
    room.world.settle();
    let mut placement = on_the_floor(blueprint.clone(), RACK_B);
    placement.target = BlueprintTarget::Fill { rack: room.rack };
    assert_eq!(
        room.world.refused(place(&placement, Some(false))),
        E::RackNotEmpty
    );
    placement.target = BlueprintTarget::Fill { rack: empty };
    room.world.apply(place(&placement, Some(false)));
    room.world.settle();
    room.world.run(DAY);
    assert_eq!(at(room.world.game(), RACK_B).racks, blueprint.racks);
}

#[test]
fn pools_and_cables_that_leave_are_as_chosen() {
    let mut room = stocked_room("na");
    let blueprint = captured(&room);
    let mut placement = on_the_floor(blueprint, RACK_B);
    placement.pools.insert("Sites".into(), PoolChoice::Leave);
    // Leave out every cable that leaves.
    placement.outside.insert(0, None);
    placement.outside.insert(1, None);
    let look =
        room.world
            .game()
            .look_at_blueprint(&room.world.registry, &placement, None, Some(false));
    assert!(look.preview.outside.iter().all(|o| o.chosen.is_none()));
    assert!(look.preview.left_out.is_empty(), "{:?}", look.preview);
    room.world.apply(place(&placement, Some(false)));
    room.world.settle();
    room.world.run(DAY);
    let game = room.world.game();
    assert_eq!(game.business().members().count(), 2);
    assert!(at(game, RACK_B).outside().next().is_none());
}

#[test]
fn a_pool_that_is_missing_is_made() {
    let room = stocked_room("na");
    let blueprint = captured(&room);
    let mut other = common::room("na");
    other.world.apply_any(Command::TakeLoan {
        amount: other.world.game().company().loan_limit,
    });
    let placement = on_the_floor(blueprint, RACK_B);
    other.world.apply(place(&placement, None));
    let pools = other.world.game().business().pools();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].name, "Sites");
}

#[test]
fn parts_made_for_other_mains_are_replaced_or_left_out() {
    let room = stocked_room("na");
    let blueprint = captured(&room);
    let europe = common::room("eu");
    let game = europe.world.game();
    let registry = &europe.world.registry;
    let troubles = game.blueprint_troubles(registry, &blueprint);
    let wrong: Vec<_> = troubles
        .iter()
        .filter(|t| t.trouble == PartTrouble::WrongRegion)
        .collect();
    assert_eq!(wrong.len(), 2, "{troubles:?}");
    assert!(wrong.iter().all(|t| t.suggestion.is_some()), "{troubles:?}");
    // Left as it is, the strip and its circuit are left out.
    let placement = on_the_floor(blueprint.clone(), RACK_B);
    let look = game.look_at_blueprint(registry, &placement, None, None);
    assert!(look.preview.left_out.iter().any(|(what, _)| matches!(
        what,
        LeftOut::Unit {
            spot: Spot::Unit(_),
            ..
        }
    )));
    // With the suggestions taken, the strip goes in and is fed.
    let mut fixed = blueprint;
    for trouble in &wrong {
        fixed.replace_part(&trouble.part, trouble.suggestion.as_ref().unwrap());
    }
    assert!(
        game.blueprint_troubles(registry, &fixed)
            .iter()
            .all(|t| t.trouble != PartTrouble::WrongRegion)
    );
    let look = game.look_at_blueprint(registry, &on_the_floor(fixed, RACK_B), None, None);
    assert!(
        !look
            .preview
            .left_out
            .iter()
            .any(|(what, _)| matches!(what, LeftOut::Unit { .. })),
        "{:?}",
        look.preview
    );
}

#[test]
fn what_cannot_stand_there_is_said() {
    let mut room = stocked_room("na");
    let placement = on_the_floor(captured(&room), RACK_A);
    let look =
        room.world
            .game()
            .look_at_blueprint(&room.world.registry, &placement, None, Some(false));
    assert!(look.error.is_some());
    assert!(
        look.preview
            .left_out
            .iter()
            .any(|(what, _)| matches!(what, LeftOut::Rack { .. }))
    );
    room.world.refused(place(&placement, Some(false)));
    // One that does not hold together is turned down.
    let mut broken = placement;
    broken.blueprint.racks.clear();
    assert_eq!(
        room.world.refused(place(&broken, Some(false))),
        E::BadBlueprint
    );
}

#[test]
fn racks_keep_their_places_when_turned() {
    let mut room = stocked_room("na");
    room.world.part("rack/open_42", 1);
    room.world.settle();
    let second = room.world.all("rack/open_42")[1];
    room.world.place(
        second,
        Place::Floor {
            tile: (22, 31),
            facing: Facing::PosY,
        },
    );
    room.world.settle();
    let blueprint = room
        .world
        .game()
        .capture_blueprint(&[second, room.rack])
        .unwrap();
    assert_eq!(blueprint.racks.len(), 2);
    assert_eq!((blueprint.racks[1].x, blueprint.racks[1].y), (1, 0));
    let as_it_was = blueprint.footprint((5, 5), Facing::PosY);
    assert_eq!(as_it_was[1], ((6, 5), Facing::PosY));
    // A quarter turn takes the row with it.
    let turned = blueprint.footprint((5, 5), Facing::PosY.next());
    assert_eq!(turned[1].1, Facing::PosY.next());
    assert_ne!(turned[1].0, (6, 5));
    let all_round = blueprint.footprint((5, 5), Facing::PosY.next().next().next().next());
    assert_eq!(all_round, as_it_was);
}

#[test]
fn a_game_with_a_blueprint_being_built_replays_the_same() {
    let mut room = stocked_room("na");
    let placement = on_the_floor(captured(&room), RACK_B);
    room.world.apply(place(&placement, Some(false)));
    room.world.run(DAY);
    let replayed = room
        .world
        .session
        .replay()
        .run(&room.world.registry)
        .unwrap();
    assert_eq!(replayed.hash(), room.world.game().hash());
}

#[test]
fn a_blueprint_keeps_through_its_file() {
    let room = stocked_room("na");
    let mut file = BlueprintFile::new("Web rack", captured(&room));
    file.tags = vec!["web".into(), "small".into()];
    let text = file.to_text().unwrap();
    assert_eq!(BlueprintFile::parse(&text), Ok(file));
    let newer = text.replace("format = 1", "format = 99");
    assert_eq!(BlueprintFile::parse(&newer), Err(BlueprintFileError::Newer));
    assert!(matches!(
        BlueprintFile::parse("name = 3"),
        Err(BlueprintFileError::Unreadable(_))
    ));
    assert_eq!(
        BlueprintFile::parse("format = 1\nname = \"Empty\""),
        Err(BlueprintFileError::Unsound)
    );
}

#[test]
fn space_is_offered_only_once_the_rack_is_full() {
    let mut room = stocked_room("na");
    let mut blueprint = captured(&room);
    blueprint.racks[0].rented = true;
    room.world
        .apply(place(&on_the_floor(blueprint, RACK_B), Some(true)));
    let rented = |game: &GameState| game.business().colo_racks().count();
    assert_eq!(rented(room.world.game()), 0);
    room.world.settle();
    room.world.run(DAY);
    assert_eq!(rented(room.world.game()), 1);
    assert!(at(room.world.game(), RACK_B).racks[0].rented);
}

#[test]
fn the_technician_level_adds_nothing_to_a_blueprint() {
    let mut room = stocked_room("na");
    room.world.apply_any(Command::SetComplexity {
        complexity: opendc_sim::Complexity::Technician,
    });
    let mut placement = on_the_floor(captured(&room), RACK_B);
    // Without any of its cables, none appear.
    placement.blueprint.cables.clear();
    let look = room
        .world
        .game()
        .look_at_blueprint(&room.world.registry, &placement, None, None);
    let world = look.world.unwrap();
    let links = |game: &GameState| game.plant().links().count();
    assert_eq!(links(&world.game), links(room.world.game()));
}

#[test]
fn a_blueprint_can_be_set_out_on_a_workbench_and_read_back() {
    let room = stocked_room("na");
    let blueprint = captured(&room);
    let before = room.world.game().hash();
    let registry = &room.world.registry;
    let bench = room.world.game().workbench(registry, &blueprint).unwrap();
    assert!(bench.left_out.is_empty(), "{:?}", bench.left_out);
    assert_eq!(bench.standing().len(), 1);
    let read = bench.read().unwrap();
    assert_eq!(read.racks, blueprint.racks);
    assert_eq!(read.cables.len(), blueprint.cables.len());
    assert_eq!(read.outside().count(), 2);
    assert_eq!(room.world.game().hash(), before);
}

#[test]
fn what_is_changed_on_the_bench_is_what_is_read_back() {
    let room = stocked_room("na");
    let registry = &room.world.registry;
    let mut bench = room
        .world
        .game()
        .workbench(registry, &captured(&room))
        .unwrap();
    let gear = |bench: &opendc_sim::blueprint::Workbench, switch: bool| {
        bench
            .game
            .plant()
            .gear()
            .find(|(_, g)| match g.kind {
                Kind::Switch(_) => switch,
                Kind::Pdu(_) => !switch,
                _ => false,
            })
            .unwrap()
            .0
    };
    // Without the switch, its cables go, and the one to the internet with them.
    let switch = gear(&bench, true);
    let cash = bench.game.company().cash;
    bench
        .apply(registry, &Command::Remove { gear: vec![switch] })
        .unwrap();
    assert_eq!(bench.game.company().cash, cash);
    let read = bench.read().unwrap();
    assert_eq!(read.racks[0].units.len(), 3);
    assert_eq!(read.outside().count(), 1);
    // Anything can be had at once.
    bench
        .apply(
            registry,
            &Command::OrderParts {
                part: id("rack/open_42"),
                length_m: 0,
                count: 1,
            },
        )
        .unwrap();
    assert!(read.is_sound());
}

#[test]
fn an_empty_workbench_starts_a_blueprint_from_nothing() {
    let room = stocked_room("eu");
    let registry = &room.world.registry;
    let bench = room
        .world
        .game()
        .workbench(registry, &Blueprint::default())
        .unwrap();
    assert!(bench.standing().is_empty());
    assert!(bench.read().is_none());
}

#[test]
fn the_list_of_what_a_blueprint_needs_adds_up() {
    let room = stocked_room("na");
    let blueprint = captured(&room);
    let needs = room
        .world
        .game()
        .blueprint_needs(&room.world.registry, &blueprint);
    // The rack and the four things in it.
    let equipment: u32 = needs.equipment.iter().map(|n| n.count).sum();
    assert_eq!(equipment, 5);
    // Nine cables, and whatever modules and breakers go with them.
    let supplies: u32 = needs.supplies.iter().map(|n| n.count).sum();
    assert!(supplies >= 9, "{:?}", needs.supplies);
    assert!(needs.price > Default::default());
    assert!(needs.idle_w > 0 && needs.max_w > needs.idle_w);
}

#[test]
fn things_can_be_taken_out_of_a_blueprint() {
    let room = stocked_room("na");
    let mut blueprint = captured(&room);
    let spot = blueprint.racks[0].units[0].spot;
    let on_it =
        |end: &BlueprintEnd| matches!(end, BlueprintEnd::Here { spot: s, .. } if *s == spot);
    let before = blueprint.cables.len();
    assert!(blueprint.cables.iter().any(|c| on_it(&c.a) || on_it(&c.b)));
    blueprint.remove_unit(0, spot);
    assert_eq!(blueprint.racks[0].units.len(), 3);
    assert!(blueprint.cables.len() < before);
    assert!(!blueprint.cables.iter().any(|c| on_it(&c.a) || on_it(&c.b)));
    assert!(blueprint.is_sound());
    // The only rack stays.
    blueprint.remove_rack(0);
    assert_eq!(blueprint.racks.len(), 1);
}

#[test]
fn taking_the_first_rack_away_measures_from_the_next() {
    let room = stocked_room("na");
    let mut blueprint = captured(&room);
    let mut second = blueprint.racks[0].clone();
    (second.x, second.y) = (3, 1);
    second.units.truncate(1);
    blueprint.racks.push(second);
    assert!(blueprint.is_sound());
    blueprint.remove_rack(0);
    assert_eq!(blueprint.racks.len(), 1);
    assert_eq!((blueprint.racks[0].x, blueprint.racks[0].y), (0, 0));
    // The first rack's cables went with it.
    assert!(blueprint.cables.is_empty());
    assert!(blueprint.is_sound());
}

#[test]
fn something_taller_only_goes_where_there_is_room() {
    let room = stocked_room("na");
    let registry = &room.world.registry;
    let mut blueprint = captured(&room);
    let spots: Vec<Spot> = blueprint.racks[0].units.iter().map(|u| u.spot).collect();
    let (first, gear) = (
        blueprint.racks[0].units[0].spot,
        blueprint.racks[0].units[0].gear.clone(),
    );
    // The same thing again always fits.
    assert!(blueprint.swap_unit(registry, 0, first, gear.clone()));
    // Nothing is swapped in where nothing is.
    let free = (1..=42)
        .map(Spot::Unit)
        .find(|s| !spots.contains(s))
        .unwrap();
    assert!(!blueprint.swap_unit(registry, 0, free, gear));
}
