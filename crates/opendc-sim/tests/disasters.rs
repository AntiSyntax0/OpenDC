//! Natural disasters, insurance and safeguards.

mod common;

use common::*;
use opendc_data::defs::Hazard;
use opendc_sim::business::Event;
use opendc_sim::{Command, CommandError as E, GameState};

/// A game in Florida, where hurricanes are common.
fn florida() -> World {
    let mut options = options("na");
    options.place = Some(id("place/us_fl"));
    World::with(options)
}

/// Runs a hurricane of the given size from now, and the day or so after.
fn after_hurricane(game: &GameState, registry: &opendc_data::Registry, severity: u8) -> GameState {
    let mut game = game.clone();
    let now = game.tick();
    game.disasters_mut()
        .bring_now(Hazard::Hurricane, severity, now + 1, 120);
    for _ in 0..200 {
        game.step(registry);
    }
    game
}

#[test]
fn a_place_on_the_map_sets_the_mains_and_the_weather() {
    let world = florida();
    assert_eq!(world.game().plant().place(), Some(&id("place/us_fl")));
    let registry = registry();
    // January in Orlando is much warmer than the usual of the whole region.
    let orlando = world.game().outside_temperature(&registry);
    let elsewhere = World::new("na").game().outside_temperature(&registry);
    assert!(orlando > elsewhere, "{orlando} against {elsewhere}");
}

#[test]
fn a_hurricane_costs_money_and_is_in_the_news() {
    let world = florida();
    let cash = world.game().company().cash;
    let game = after_hurricane(world.game(), &world.registry, 2);
    assert!(game.company().cash < cash);
    let news: Vec<_> = game.business().news().map(|n| n.event).collect();
    assert!(news.contains(&Event::DisasterStruck), "{news:?}");
    assert!(news.contains(&Event::DisasterOver), "{news:?}");
    let past = game.disasters().past();
    assert_eq!(past.len(), 1);
    assert_eq!(past[0].hazard, Hazard::Hurricane);
    assert!(past[0].bill.cents() > 0);
    assert_eq!(past[0].insured.cents(), 0);
}

#[test]
fn insurance_pays_part_and_costs_a_premium() {
    let mut world = florida();
    let plain = after_hurricane(world.game(), &world.registry, 2);
    world.apply(Command::SetInsurance {
        policy: Some(id("policy/full")),
    });
    assert!(world.game().disaster_fees(&world.registry).cents() > 0);
    let insured = after_hurricane(world.game(), &world.registry, 2);
    let past = insured.disasters().past()[0];
    assert!(past.insured.cents() > 0);
    assert_eq!(
        past.insured.cents(),
        past.bill.cents() * 85 / 100,
        "full cover pays 85%"
    );
    // What is paid out is not lost.
    assert!(
        insured.company().cash
            > plain
                .company()
                .cash
                .minus(world.game().disaster_fees(&world.registry))
    );
}

#[test]
fn a_safeguard_cuts_the_bill() {
    let mut world = florida();
    let bare = after_hurricane(world.game(), &world.registry, 3);
    world.apply(Command::BuildSafeguard {
        safeguard: id("safeguard/storm_shutters"),
    });
    assert_eq!(
        world.game().protection(&world.registry, Hazard::Hurricane),
        55
    );
    let guarded = after_hurricane(world.game(), &world.registry, 3);
    assert!(guarded.disasters().past()[0].bill < bare.disasters().past()[0].bill);
    // A second one of the same is refused.
    assert_eq!(
        world.refused(Command::BuildSafeguard {
            safeguard: id("safeguard/storm_shutters")
        }),
        E::NothingToDo
    );
}

#[test]
fn a_hurricane_takes_the_power_line_down() {
    use opendc_data::defs::Service;
    let world = florida();
    let mut game = world.game().clone();
    let now = game.tick();
    game.disasters_mut()
        .bring_now(Hazard::Hurricane, 1, now + 1, 120);
    game.step(&world.registry);
    game.step(&world.registry);
    let down = game.campus().hookups().any(|(n, h)| {
        h.active
            .as_ref()
            .is_some_and(|a| a.service == Service::Power)
            && game.campus().line_down(n)
    });
    assert!(down, "the power line should be out");
}
