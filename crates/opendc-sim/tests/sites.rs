//! Several sites under one company.

mod common;

use common::*;
use opendc_sim::{Command, CommandError as E, GameState};

fn place(name: &str) -> opendc_data::Id {
    id(&format!("place/{name}"))
}

fn buy(world: &mut World, name: &str) {
    world.apply(Command::BuySite {
        place: place(name),
        name: format!("Branch {name}"),
    });
}

#[test]
fn a_new_game_has_one_site() {
    let world = World::new("na");
    let sites = world.game().sites();
    assert_eq!(sites.count(), 1);
    assert_eq!(sites.active(), 0);
}

#[test]
fn buying_a_plot_costs_by_region_and_adds_a_site() {
    let mut world = World::new("na");
    let registry = registry();
    let cash = world.game().company().cash;
    let cheap = world.game().plot_price(&registry, &place("us_wy")).unwrap();
    let dear = world.game().plot_price(&registry, &place("us_ny")).unwrap();
    assert!(cheap < dear, "land in Wyoming costs less than in New York");
    buy(&mut world, "us_wy");
    assert_eq!(world.game().sites().count(), 2);
    assert_eq!(world.game().company().cash, cash.minus(cheap));
    // Buying does not switch.
    assert_eq!(world.game().sites().active(), 0);
}

#[test]
fn a_site_in_germany_has_european_mains_and_its_own_climate() {
    let mut world = World::new("na");
    let registry = registry();
    buy(&mut world, "eu_de");
    world.apply(Command::SwitchSite { site: 1 });
    let game = world.game();
    assert_eq!(game.plant().region(), &id("region/eu"));
    assert_eq!(game.plant().place(), Some(&place("eu_de")));
    // January in Frankfurt is cold, and the first site is in the other
    // region's climate.
    let in_germany = game.outside_temperature(&registry);
    world.apply(Command::SwitchSite { site: 0 });
    let at_home = world.game().outside_temperature(&registry);
    assert_ne!(in_germany, at_home);
}

#[test]
fn every_site_runs_every_minute() {
    let mut world = World::new("na");
    buy(&mut world, "us_va");
    let day = world.game().day_number();
    world.run(2 * DAY);
    assert_eq!(world.game().day_number(), day + 2);
    world.apply(Command::SwitchSite { site: 1 });
    // The other site kept pace with the clock: its weather and the
    // business's days moved on.
    assert_eq!(world.game().business().day(), 2);
}

#[test]
fn cannot_buy_in_an_unknown_place_or_switch_to_a_missing_site() {
    let mut world = World::new("na");
    assert_eq!(
        world.refused(Command::BuySite {
            place: place("nowhere"),
            name: "Void".into()
        }),
        E::UnknownPlace
    );
    assert_eq!(
        world.refused(Command::SwitchSite { site: 9 }),
        E::UnknownSite
    );
}

#[test]
fn the_state_with_two_sites_is_deterministic() {
    fn play() -> u64 {
        let mut world = World::new("na");
        buy(&mut world, "us_tx");
        world.run(3 * DAY);
        GameState::hash(world.game())
    }
    assert_eq!(play(), play());
}
