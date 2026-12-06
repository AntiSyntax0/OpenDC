//! Tower cases, which go in a rack only standing on a rack shelf.

mod common;

use common::*;
use opendc_sim::plant::{Place, Placement, Stock};
use opendc_sim::{Command, CommandError as E};

fn shelf_stock(part: &str) -> Stock {
    Stock {
        part: id(part),
        length_m: 0,
    }
}

/// The usual room, with towers of a preset in the store.
fn towers(preset: &str, count: u8) -> (Room, Vec<u32>) {
    let mut room = room("na");
    let before = room.world.servers();
    room.world.apply(Command::OrderServers {
        name: "Tower".into(),
        design: preset_design(&room.world.registry, preset),
        count,
    });
    room.world.settle();
    let towers = room
        .world
        .servers()
        .into_iter()
        .filter(|s| !before.contains(s))
        .collect();
    (room, towers)
}

fn spares(room: &Room, part: &str) -> u32 {
    count_of(&room.world, part)
}

fn count_of(world: &World, part: &str) -> u32 {
    let wanted = shelf_stock(part);
    world
        .game()
        .plant()
        .spares()
        .find(|(s, _)| **s == wanted)
        .map_or(0, |(_, n)| n)
}

#[test]
fn a_tower_needs_a_rack_shelf_and_gives_it_back_when_it_leaves() {
    let (mut room, towers) = towers("tower", 1);
    let tower = towers[0];
    let at = Place::Rack {
        rack: room.rack,
        unit: 20,
    };
    let install = Command::Install {
        items: vec![Placement {
            gear: tower,
            place: at,
        }],
    };
    assert_eq!(room.world.refused(install.clone()), E::NeedsRackShelf);
    room.world.part("rack_shelf/fixed_1u", 1);
    room.world.settle();
    assert_eq!(spares(&room, "rack_shelf/fixed_1u"), 1);
    room.world.apply(install);
    let plant = room.world.game().plant();
    assert_eq!(
        plant.item(tower).unwrap().shelf,
        Some(id("rack_shelf/fixed_1u"))
    );
    assert_eq!(spares(&room, "rack_shelf/fixed_1u"), 0);
    // The shelf's unit counts: five units in all, from 20 to 24.
    assert_eq!(
        plant.height_of(&room.world.registry, plant.item(tower).unwrap()),
        5
    );
    room.world.settle();
    // Nothing else fits on top of the shelf.
    room.world.part("switch/gig_24", 1);
    room.world.settle();
    let switch = *room.world.all("switch/gig_24").last().unwrap();
    let on_top = Command::Install {
        items: vec![Placement {
            gear: switch,
            place: Place::Rack {
                rack: room.rack,
                unit: 24,
            },
        }],
    };
    assert_eq!(room.world.refused(on_top), E::SpaceTaken);
    room.world.apply(Command::Remove { gear: vec![tower] });
    assert_eq!(room.world.game().plant().item(tower).unwrap().shelf, None);
    assert_eq!(spares(&room, "rack_shelf/fixed_1u"), 1);
}

#[test]
fn a_workstation_tower_needs_a_shelf_that_holds_it() {
    let (mut room, towers) = towers("workstation", 1);
    let tower = towers[0];
    let install = Command::Install {
        items: vec![Placement {
            gear: tower,
            place: Place::Rack {
                rack: room.rack,
                unit: 20,
            },
        }],
    };
    // Six units is more than the fixed shelf takes.
    room.world.part("rack_shelf/fixed_1u", 1);
    room.world.settle();
    assert_eq!(room.world.refused(install.clone()), E::NeedsRackShelf);
    room.world.part("rack_shelf/heavy_1u", 1);
    room.world.settle();
    room.world.apply(install);
    let plant = room.world.game().plant();
    assert_eq!(
        plant.item(tower).unwrap().shelf,
        Some(id("rack_shelf/heavy_1u"))
    );
    assert_eq!(spares(&room, "rack_shelf/fixed_1u"), 1);
}

#[test]
fn the_cheapest_shelf_that_holds_a_tower_is_used() {
    let (mut room, towers) = towers("tower", 1);
    room.world.part("rack_shelf/heavy_1u", 1);
    room.world.part("rack_shelf/fixed_1u", 1);
    room.world.settle();
    room.world.place(
        towers[0],
        Place::Rack {
            rack: room.rack,
            unit: 20,
        },
    );
    assert_eq!(spares(&room, "rack_shelf/fixed_1u"), 0);
    assert_eq!(spares(&room, "rack_shelf/heavy_1u"), 1);
}

#[test]
fn two_towers_need_two_shelves_and_mounting_all_takes_what_there_is() {
    let (mut room, towers) = towers("tower", 2);
    room.world.part("rack_shelf/fixed_1u", 1);
    room.world.settle();
    let both = Command::Install {
        items: vec![
            Placement {
                gear: towers[0],
                place: Place::Rack {
                    rack: room.rack,
                    unit: 20,
                },
            },
            Placement {
                gear: towers[1],
                place: Place::Rack {
                    rack: room.rack,
                    unit: 30,
                },
            },
        ],
    };
    assert_eq!(room.world.refused(both), E::NeedsRackShelf);
    let game = room.world.game();
    let items =
        game.plant()
            .plan_mount(&room.world.registry, game.campus(), room.rack, &towers, &[]);
    assert_eq!(items.len(), 1);
    room.world.apply(Command::Install { items });
    room.world.settle();
    let plant = room.world.game().plant();
    let mounted = towers
        .iter()
        .filter(|&&t| plant.item(t).unwrap().place != Place::Store)
        .count();
    assert_eq!(mounted, 1);
}

#[test]
fn a_tower_moved_to_another_rack_keeps_its_shelf() {
    let (mut room, towers) = towers("tower", 1);
    let tower = towers[0];
    room.world.part("rack_shelf/fixed_1u", 1);
    room.world.settle();
    room.world.place(
        tower,
        Place::Rack {
            rack: room.rack,
            unit: 20,
        },
    );
    room.world.settle();
    room.world.apply(Command::Move {
        gear: tower,
        place: Place::Rack {
            rack: room.rack,
            unit: 30,
        },
    });
    room.world.settle();
    let plant = room.world.game().plant();
    let gear = plant.item(tower).unwrap();
    assert_eq!(
        gear.place,
        Place::Rack {
            rack: room.rack,
            unit: 30
        }
    );
    assert_eq!(gear.shelf, Some(id("rack_shelf/fixed_1u")));
    assert_eq!(spares(&room, "rack_shelf/fixed_1u"), 0);
}

#[test]
fn a_shelf_is_bought_loose_for_the_store() {
    let mut world = World::new("eu");
    let cash = world.game().company().cash;
    world.part("rack_shelf/fixed_1u", 2);
    assert!(world.game().company().cash < cash);
    world.settle();
    assert_eq!(count_of(&world, "rack_shelf/fixed_1u"), 2);
}
