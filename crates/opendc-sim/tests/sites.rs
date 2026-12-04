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

fn in_place(name: &str) -> World {
    let mut options = options("na");
    options.place = Some(place(name));
    options.terms.unlimited_money = true;
    World::with(options)
}

#[test]
fn a_link_between_sites_costs_by_distance() {
    let mut world = in_place("us_va");
    let registry = registry();
    buy(&mut world, "us_ny");
    buy(&mut world, "eu_de");
    let (near_install, near_monthly) = world.game().link_price(&registry, 0, 1).unwrap();
    let (far_install, far_monthly) = world.game().link_price(&registry, 0, 2).unwrap();
    assert!(near_install < far_install && near_monthly < far_monthly);
    let cash = world.game().company().cash;
    world.apply(Command::LinkSites { a: 2, b: 0 });
    assert_eq!(world.game().sites().links().len(), 1);
    assert_eq!(world.game().company().cash, cash.minus(far_install));
    assert_eq!(
        world.refused(Command::LinkSites { a: 0, b: 2 }),
        E::NothingToDo
    );
    world.apply(Command::UnlinkSites { a: 0, b: 2 });
    assert!(world.game().sites().links().is_empty());
}

#[test]
fn links_cost_a_little_every_day() {
    let mut world = in_place("us_va");
    buy(&mut world, "eu_de");
    world.apply(Command::LinkSites { a: 0, b: 1 });
    let cash = world.game().company().cash;
    world.run(DAY);
    assert!(world.game().company().cash < cash);
}

#[test]
fn a_site_reports_whether_it_is_serving() {
    let mut world = in_place("us_va");
    buy(&mut world, "us_tx");
    world.run(5);
    assert!(world.game().sites().serving(0));
    assert!(world.game().sites().serving(1));
}

#[test]
fn clients_have_a_home_on_the_map() {
    let registry = registry();
    let mut rng = opendc_sim::Rng::new(5, 5);
    let here = place("us_fl");
    let mut near = 0;
    for _ in 0..200 {
        let home = opendc_sim::geo::roll_home(&registry, Some(&here), &mut rng).unwrap();
        if registry.place[&home].spec.country == "US" {
            near += 1;
        }
    }
    assert!(near > 80, "most clients are in the same country: {near}");
}

#[test]
fn places_pay_tax_at_their_own_rate() {
    let cheap = registry().place[&place("eu_ie")].spec.tax_percent;
    let dear = registry().place[&place("eu_de")].spec.tax_percent;
    assert!(cheap < dear);
}

#[test]
fn staff_can_be_sent_to_another_site_and_arrive_later() {
    let mut world = in_place("us_va");
    buy(&mut world, "eu_de");
    world.apply(Command::Hire {
        role: id("staff/technician"),
    });
    let who = world.game().business().staff()[0].number;
    let cash = world.game().company().cash;
    world.apply(Command::TransferStaff {
        employee: who,
        to: 1,
    });
    assert!(world.game().business().staff().is_empty());
    assert!(world.game().company().cash < cash);
    assert_eq!(world.game().sites().transit().len(), 1);
    world.run(2 * DAY);
    assert!(world.game().sites().transit().is_empty());
    world.apply(Command::SwitchSite { site: 1 });
    assert_eq!(world.game().business().staff().len(), 1);
}

#[test]
fn nobody_can_be_sent_to_the_site_they_are_at() {
    let mut world = in_place("us_va");
    world.apply(Command::Hire {
        role: id("staff/technician"),
    });
    let who = world.game().business().staff()[0].number;
    assert_eq!(
        world.refused(Command::TransferStaff {
            employee: who,
            to: 0
        }),
        E::UnknownSite
    );
}
