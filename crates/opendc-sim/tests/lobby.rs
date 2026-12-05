//! The lobby: a marked room, its amenities and the tour score.

mod common;

use common::*;
use opendc_sim::business::{FULL_SCORE, MOST_TOUR_POINTS};
use opendc_sim::{Command, CommandError as E};

fn score(world: &World) -> u32 {
    let game = world.game();
    let site = (game.plant(), game.campus());
    game.business()
        .tour_score(&world.registry, site, game.tick())
}

#[test]
fn amenities_in_the_marked_room_make_the_tour_score() {
    let mut room = room("na");
    let world = &mut room.world;
    for (tiles, kind) in [
        (vec![(20, 34)], "shelving/lobby_desk"),
        (vec![(21, 34), (22, 34)], "shelving/plant_pot"),
    ] {
        world.apply(Command::LayShelving {
            along_y: false,
            tiles,
            kind: id(kind),
        });
    }
    world.settle();
    // Nothing counts until a room is marked.
    assert_eq!(score(world), 0);
    world.apply_any(Command::SetLobby {
        tile: Some((20, 34)),
    });
    assert_eq!(world.game().business().lobby(), Some((20, 34)));
    assert_eq!(score(world), 30 + 2 * 10);
    let game = world.game();
    let site = (game.plant(), game.campus());
    let points = game
        .business()
        .tour_points(&world.registry, site, game.tick());
    assert_eq!(points, 50 * MOST_TOUR_POINTS / FULL_SCORE);
    // A tile that is no room cannot be marked.
    assert_eq!(
        world.refused(Command::SetLobby {
            tile: Some((500, 500))
        }),
        E::NothingToDo
    );
    world.apply_any(Command::SetLobby { tile: None });
    assert_eq!(score(world), 0);
}

#[test]
fn amenities_cost_upkeep_by_the_day() {
    let mut room = room("na");
    let world = &mut room.world;
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(20, 34)],
        kind: id("shelving/lounge_sofa"),
    });
    world.settle();
    world.run(2 * DAY);
    let day = world.game().history().last().unwrap().ledger;
    assert!(day.lab > opendc_sim::Money::ZERO, "{day:?}");
}
