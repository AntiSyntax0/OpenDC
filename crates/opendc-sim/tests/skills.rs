//! A level for each part of the game.

mod common;

use common::*;
use opendc_sim::{Command, CommandError as E, Complexity, Levels, Skill};

fn set(skill: Skill, level: Complexity) -> Command {
    Command::SetLevel { skill, level }
}

#[test]
fn one_area_is_changed_without_the_others() {
    let mut world = World::new("na");
    assert_eq!(world.game().levels(), Levels::all(Complexity::Engineer));
    world.apply(set(Skill::Cooling, Complexity::Expert));
    let levels = world.game().levels();
    assert_eq!(levels.overall(), None);
    for skill in Skill::ALL {
        let expected = if skill == Skill::Cooling {
            Complexity::Expert
        } else {
            Complexity::Engineer
        };
        assert_eq!(world.game().level_of(skill), expected);
    }
    assert_eq!(
        world.refused(set(Skill::Cooling, Complexity::Expert)),
        E::NothingToDo
    );
    // Choosing one level for everything sets all five.
    world.apply(Command::SetComplexity {
        complexity: Complexity::Technician,
    });
    assert_eq!(world.game().levels(), Levels::all(Complexity::Technician));
}

#[test]
fn only_the_chores_mind_bought_tools() {
    let mut room = room("na");
    let kind = room
        .world
        .registry
        .ticket
        .iter()
        .find(|(_, e)| e.spec.automate_fee.is_some())
        .map(|(id, _)| id.clone())
        .unwrap();
    let world = &mut room.world;
    world.apply(Command::SetAutomation { kind, on: true });
    assert_eq!(
        world.refused(set(Skill::Chores, Complexity::Expert)),
        E::ExpertAutomation
    );
    world.apply(set(Skill::Hardware, Complexity::Expert));
    world.apply(set(Skill::Power, Complexity::Expert));
}

#[test]
fn a_new_game_may_begin_with_mixed_levels() {
    let mut options = options("na");
    let levels = Levels::all(Complexity::Engineer).with(Skill::Cooling, Complexity::Expert);
    options.levels = Some(levels);
    let world = World::with(options);
    assert_eq!(world.game().levels(), levels);
}

#[test]
fn a_feeder_on_power_trays_gets_run() {
    use opendc_sim::plant::{End, Facing, LinkSpec, Place};
    let mut options = options("na");
    options.complexity = Complexity::Expert;
    let mut world = World::with(options);
    let line = world
        .game()
        .campus()
        .hookups()
        .find(|(h, _)| world.game().campus().handoff(&world.registry, *h).is_none())
        .map(|(h, _)| h)
        .unwrap();
    let inside = world.game().campus().indoor_end(line).unwrap();
    let ups_at = (23, 31);
    world.lay("power_overhead", &run_of(inside, ups_at));
    world.part("power_unit/ups_20", 1);
    world.settle();
    let ups = world.all("power_unit/ups_20")[0];
    world.place(
        ups,
        Place::Floor {
            tile: ups_at,
            facing: Facing::PosY,
        },
    );
    world.settle();
    world.connect(vec![LinkSpec::new(
        End::Utility { hookup: line },
        End::PowerIn {
            gear: ups,
            input: 0,
        },
        id("cable/feeder"),
    )]);
    world.settle();
    let (_, feeder) = world.game().plant().links().next().unwrap();
    assert!(feeder.installed && !feeder.route.is_empty());
}
