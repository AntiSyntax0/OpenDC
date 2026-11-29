//! Areas: reading part of a site off, changing it round and putting it down
//! again.

mod common;

use std::collections::BTreeSet;

use common::*;
use opendc_data::geom::{Rect, Tile};
use opendc_sim::blueprint::{
    AreaParts, Blueprint, BlueprintFile, BlueprintPlacement, BlueprintTarget, LeftOut,
};
use opendc_sim::plant::{Facing, Kind, Place};
use opendc_sim::{Command, CommandError as E, GameState};

/// The usual room, with money to spare.
fn rich_room() -> Room {
    let mut room = room("na");
    let company = room.world.game().company();
    let amount = company.loan_limit.minus(company.loan);
    room.world.apply_any(Command::TakeLoan { amount });
    // Room to build on beyond the back wall.
    room.world.apply(Command::BuyLand {
        area: Rect::new(16, 16, 16, 10),
    });
    room
}

/// The tiles of the starting room.
fn indoors() -> BTreeSet<Tile> {
    Rect::new(19, 29, 10, 8).tiles().collect()
}

fn captured(game: &GameState, parts: AreaParts) -> Blueprint {
    game.capture_area(&indoors(), parts).unwrap()
}

/// A corner where something of this size fits on bare land of the company's,
/// well clear of what is built.
fn bare_land(game: &GameState, (width, depth): (i32, i32)) -> Tile {
    let campus = game.campus();
    let all = Rect::new(0, 0, campus.width(), campus.height());
    all.tiles()
        .find(|&(x, y)| {
            let around = Rect::new(x - 1, y - 1, width + 2, depth + 2);
            around.fits(campus.width(), campus.height())
                && around.tiles().all(|t| {
                    campus.owns(t) && campus.floor(t).is_none() && campus.tree(t).is_none()
                })
        })
        .expect("the company has room")
}

fn place_at(blueprint: Blueprint, tile: Tile) -> BlueprintPlacement {
    BlueprintPlacement {
        name: "Area".into(),
        blueprint,
        target: BlueprintTarget::Floor {
            tile,
            facing: Facing::PosY,
        },
        pools: Default::default(),
        outside: Default::default(),
    }
}

#[test]
fn an_area_holds_what_is_asked_for() {
    let room = rich_room();
    let game = room.world.game();
    let all = captured(game, AreaParts::default());
    assert!(all.is_area() && all.is_sound());
    assert_eq!(all.floors.len(), 80);
    assert!(!all.walls.is_empty() && !all.trays.is_empty());
    assert_eq!(all.racks.len(), 1);
    assert_eq!(all.fixtures.len(), 1);
    assert_eq!(all.extent(), (10, 8));
    // The rack and the panel are where they were within the room.
    assert_eq!(
        (all.racks[0].x, all.racks[0].y),
        (RACK_A.0 - 19, RACK_A.1 - 29)
    );
    assert_eq!(
        (all.fixtures[0].x, all.fixtures[0].y),
        (PANEL.0 - 19, PANEL.1 - 29)
    );
    // Only the floor.
    let none = AreaParts {
        walls: false,
        trays: false,
        shelves: false,
        racks: false,
        cables: false,
        panels: false,
        backup: false,
        ..AreaParts::default()
    };
    let floor = captured(game, none);
    assert!(floor.walls.is_empty() && floor.racks.is_empty() && floor.cables.is_empty());
    assert_eq!(floor.floors.len(), 80);
    // Only racks gives an ordinary blueprint of racks.
    let racks = AreaParts {
        floor: false,
        ..AreaParts {
            racks: true,
            cables: true,
            ..none
        }
    };
    let racks = captured(game, racks);
    assert!(!racks.is_area());
    assert_eq!((racks.racks[0].x, racks.racks[0].y), (0, 0));
    // And nothing at all gives nothing.
    let nothing = AreaParts {
        floor: false,
        ..none
    };
    assert!(game.capture_area(&indoors(), nothing).is_none());
}

#[test]
fn turning_four_times_and_mirroring_twice_change_nothing() {
    let room = rich_room();
    let area = captured(room.world.game(), AreaParts::default());
    let mut turned = area.clone();
    turned.turn_area();
    assert_ne!(turned, area);
    assert_eq!(turned.extent(), (8, 10));
    assert!(turned.is_sound());
    for _ in 0..3 {
        turned.turn_area();
    }
    assert_eq!(turned, area);
    let mut mirrored = area.clone();
    mirrored.mirror_area();
    assert_ne!(mirrored, area);
    assert_eq!(mirrored.extent(), (10, 8));
    mirrored.mirror_area();
    assert_eq!(mirrored, area);
}

#[test]
fn repeats_share_the_wall_between_them() {
    let room = rich_room();
    let area = captured(room.world.game(), AreaParts::default());
    let two = area.repeated(2, true, 0).unwrap();
    assert_eq!(two.extent(), (20, 8));
    assert_eq!(two.racks.len(), 2);
    assert_eq!(two.fixtures.len(), 2);
    assert_eq!(two.cables.len(), area.cables.len() * 2);
    assert!(two.walls.len() < area.walls.len() * 2);
    let apart = area.repeated(2, false, 2).unwrap();
    assert_eq!(apart.extent(), (10, 18));
    assert_eq!(apart.walls.len(), area.walls.len() * 2);
}

#[test]
fn an_area_is_built_again_elsewhere() {
    let mut room = rich_room();
    for turns in 0..2 {
        let corner_of_room = Rect::new(19, 29, 6, 4).tiles().collect();
        let mut area = room
            .world
            .game()
            .capture_area(&corner_of_room, AreaParts::default())
            .unwrap();
        if turns > 0 {
            area.turn_area();
            area.mirror_area();
        }
        let corner = bare_land(room.world.game(), area.extent());
        let placement = place_at(area.clone(), corner);
        let look = room.world.game().look_at_blueprint(
            &room.world.registry,
            &placement,
            None,
            Some(false),
        );
        assert_eq!(look.error, None);
        // Only what leaves the area may be left behind.
        for (what, why) in &look.preview.left_out {
            assert!(matches!(what, LeftOut::Cable { .. }), "{what:?} {why:?}");
        }
        room.world.apply(Command::PlaceBlueprint {
            placement: Box::new(placement),
            plan: None,
            carry: Some(false),
        });
        room.world.settle();
        room.world.run(DAY);
        assert_eq!(room.world.game().plans().count(), 0);
        let (w, d) = area.extent();
        let tiles = Rect::new(corner.0, corner.1, w, d).tiles().collect();
        let copy = room
            .world
            .game()
            .capture_area(&tiles, AreaParts::default())
            .unwrap();
        let sorted = |mut b: Blueprint| {
            b.walls.sort_by_key(|w| (w.x, w.y, w.axis));
            b.trays.sort_by_key(|t| (t.x, t.y, t.kind.clone()));
            b.floors.sort_by_key(|t| (t.x, t.y));
            b
        };
        let (built, wanted) = (sorted(copy), sorted(area));
        assert_eq!(built.floors, wanted.floors);
        assert_eq!(built.walls, wanted.walls);
        assert_eq!(built.trays, wanted.trays);
        assert_eq!(built.fixtures, wanted.fixtures);
        assert_eq!(built.racks.len(), 1);
        assert_eq!(built.racks[0].units, wanted.racks[0].units);
        assert_eq!(built.racks[0].facing, wanted.racks[0].facing);
        assert_eq!(
            built.cables.len(),
            wanted.cables.len() - look.preview.left_out.len(),
            "{:?}",
            look.preview.left_out
        );
    }
}

#[test]
fn what_cannot_go_down_is_listed_and_the_rest_can_be() {
    let room = rich_room();
    let area = captured(room.world.game(), AreaParts::default());
    // Over the room itself, shifted: the rack's new spot is free floor, but
    // part of it is off the company's land or taken.
    let placement = place_at(area, (21, 29));
    let look =
        room.world
            .game()
            .look_at_blueprint(&room.world.registry, &placement, None, Some(false));
    assert_eq!(look.error, None, "{:?}", look.preview.left_out);
    assert!(!look.preview.left_out.is_empty());
    assert!(look.review.is_some());
    // Far off the company's land, nothing can be built now, but all of it
    // can be planned.
    let campus = room.world.game().campus();
    let far = (1, 1);
    assert!(!campus.owns(far));
    let area = captured(room.world.game(), AreaParts::default());
    let placement = place_at(area, far);
    let now =
        room.world
            .game()
            .look_at_blueprint(&room.world.registry, &placement, None, Some(false));
    assert_eq!(now.error, Some(E::NotYourLand));
    let planned = room
        .world
        .game()
        .look_at_blueprint(&room.world.registry, &placement, None, None);
    assert_eq!(planned.error, None);
}

#[test]
fn an_area_keeps_through_its_file() {
    let room = rich_room();
    let area = captured(room.world.game(), AreaParts::default());
    let file = BlueprintFile::new("Room", area.clone());
    assert_eq!(file.format, 2);
    let text = file.to_text().unwrap();
    assert_eq!(BlueprintFile::parse(&text).unwrap(), file);
    let racks = room.world.game().capture_blueprint(&[room.rack]).unwrap();
    let file = BlueprintFile::new("Rack", racks);
    assert_eq!(file.format, 1);
    assert_eq!(
        BlueprintFile::parse(&file.to_text().unwrap()).unwrap(),
        file
    );
}

#[test]
fn only_racks_in_a_part_of_the_area_are_taken() {
    let room = rich_room();
    let tiles = [RACK_A].into_iter().collect();
    let one = room
        .world
        .game()
        .capture_area(&tiles, AreaParts::default())
        .unwrap();
    assert_eq!(one.floors.len(), 1);
    assert_eq!(one.racks.len(), 1);
    assert!(one.fixtures.is_empty());
    // The panel is outside it now.
    assert!(one.outside().next().is_some());
    assert!(matches!(
        room.world.game().plant().item(room.rack).unwrap().kind,
        Kind::Rack(_)
    ));
    assert!(matches!(
        room.world.game().plant().item(room.rack).unwrap().place,
        Place::Floor { .. }
    ));
}
