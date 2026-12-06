//! The ways to begin: each sets up at every difficulty and level, and has
//! what it promises.

mod common;

use common::*;
use opendc_data::Registry;
use opendc_sim::business::ClientState;
use opendc_sim::plant::{Kind, Place};
use opendc_sim::{Complexity, Difficulty, GameState, NewGame};

fn options_for(start: &str, region: &str, difficulty: Difficulty, level: Complexity) -> NewGame {
    NewGame {
        start: id(&format!("start/{start}")),
        failure_percent: difficulty.failure_percent(),
        late_percent: difficulty.late_percent(),
        terms: difficulty.terms(),
        complexity: level,
        ..options(region)
    }
}

fn begin(registry: &Registry, start: &str, region: &str) -> GameState {
    let options = options_for(start, region, Difficulty::Normal, Complexity::Engineer);
    GameState::new(registry, &options).unwrap()
}

fn active_clients(game: &GameState) -> usize {
    let clients = game.business().clients();
    clients.filter(|c| c.state == ClientState::Active).count()
}

fn servers(game: &GameState) -> Vec<u32> {
    let gear = game.plant().gear();
    gear.filter(|(_, g)| matches!(g.kind, Kind::Server { .. }))
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn every_start_sets_up_at_every_difficulty_and_level() {
    let registry = registry();
    let ids: Vec<String> = registry.start.keys().map(|i| i.name().to_owned()).collect();
    assert!(ids.len() >= 6, "{ids:?}");
    for start in &ids {
        for region in ["na", "eu"] {
            for difficulty in Difficulty::ALL {
                for level in Complexity::ALL {
                    let options = options_for(start, region, difficulty, level);
                    let game = GameState::new(&registry, &options);
                    let game = game.unwrap_or_else(|e| {
                        panic!("{start} in {region}, {difficulty:?}, {level:?}: {e}")
                    });
                    // What is fitted is in place and running.
                    let online = game.network(&registry).online;
                    for server in servers(&game) {
                        assert!(online.contains_key(&server), "{start} {level:?}");
                    }
                    let clients = game.business().clients().count();
                    assert_eq!(active_clients(&game), clients, "{start} {level:?}");
                }
            }
        }
    }
}

#[test]
fn the_furnished_starts_keep_running_through_their_first_day() {
    for start in ["rival", "colo"] {
        for level in Complexity::ALL {
            let mut world = World::with(options_for(start, "na", Difficulty::Normal, level));
            let signed = active_clients(world.game());
            world.run(DAY);
            let game = world.game();
            let online = game.network(&world.registry).online;
            let up = servers(game)
                .iter()
                .filter(|s| online.contains_key(s))
                .count();
            // A fault may have taken one down, but not the site.
            assert!(up + 2 >= servers(game).len(), "{start} {level:?}");
            assert!(active_clients(game) + 1 >= signed, "{start} {level:?}");
            assert!(game.business().monthly_sales().cents() > 0, "{start}");
        }
    }
}

#[test]
fn the_bought_out_rival_has_old_gear_clients_and_trouble() {
    let registry = registry();
    let game = begin(&registry, "rival", "eu");
    // Clients who came with it, already paying.
    assert_eq!(active_clients(&game), 11);
    assert!(game.business().pools().len() == 2);
    let servers = servers(&game);
    assert_eq!(servers.len(), 8);
    // Drives that have run for years, and dusty servers.
    let plant = game.plant();
    for &server in &servers {
        let drives = plant.drives_in(&registry, server);
        assert!(!drives.is_empty());
        for (slot, _) in drives {
            assert!(plant.drive_wear(server, slot).hours >= 1100 * 24);
        }
        assert!(plant.item(server).unwrap().health.dust > 0);
    }
    // Faults on their way.
    let health = |n: usize| plant.item(servers[n]).unwrap().health;
    assert!(health(0).failing.is_some());
    assert!(health(5).unseen_errors != 0);
    let (slot, _) = plant.drives_in(&registry, servers[3])[0];
    assert!(plant.drive_wear(servers[3], slot).failing());
    assert_eq!(plant.failed_cables().count(), 1);
    let worn = plant
        .gear()
        .filter(|(_, g)| matches!(g.kind, Kind::Cooler(_)))
        .filter(|(_, g)| g.care.wear > opendc_sim::plant::WEAR_DUE)
        .count();
    assert_eq!(worn, 1);
    // Bought with a loan, and the setup cost nothing more.
    let company = game.company();
    assert_eq!(company.loan.cents(), 60_000 * 100);
    assert_eq!(company.cash.cents(), (15_000 + 60_000) * 100);
}

#[test]
fn the_colocation_building_has_suites_and_tenants() {
    let registry = registry();
    let game = begin(&registry, "colo", "na");
    assert_eq!(active_clients(&game), 8);
    let business = game.business();
    assert_eq!(business.colo_racks().count(), 5);
    // Every tenant's own hardware is racked in their space and online.
    let online = game.network(&registry).online;
    for client in business.clients() {
        assert!(!client.spans.is_empty());
        let theirs: Vec<u32> = game
            .plant()
            .client_gear(client.number)
            .map(|(g, _)| g)
            .collect();
        assert_eq!(theirs.len(), usize::from(client.boxes));
        for gear in theirs {
            assert!(online.contains_key(&gear));
            let place = game.plant().item(gear).unwrap().place;
            assert!(matches!(place, Place::Rack { .. }));
        }
    }
    // The suites are walled off inside the building.
    let walls = game.campus().walls().count();
    let shell = 2 * (20 + 14);
    assert!(walls > shell + 10, "{walls}");
    assert_eq!(game.company().cash.cents(), (30_000 + 120_000) * 100);
}

#[test]
fn the_cold_site_is_in_a_cold_place_with_slow_deliveries_and_few_people() {
    let registry = registry();
    let north = begin(&registry, "north_shed", "na");
    assert_eq!(north.plant().place(), Some(&id("place/ca_mb")));
    let iceland = begin(&registry, "north_shed", "eu");
    assert_eq!(iceland.plant().place(), Some(&id("place/eu_is")));
    assert_eq!(iceland.plant().region(), &id("region/eu"));
    let back_room = begin(&registry, "starter_room", "na");
    assert_eq!(north.shop().delivery_percent(), 160);
    assert_eq!(north.shop().hurried(1000), 1600);
    assert_eq!(back_room.shop().hurried(1000), 1000);
    let few = north.business().candidates(&registry).len();
    let usual = back_room.business().candidates(&registry).len();
    assert!(few < usual, "{few} {usual}");
    // Colder than the back room's region all winter.
    let climate = &registry.place[&id("place/ca_mb")].spec.climate;
    assert!(climate.month_tenths[0] < -100);
    // It has a disaster or two to fear, as a place on the map does.
    assert!(north.sites().list()[0].place.is_some());
}

#[test]
fn the_rooftop_is_small_expensive_and_busy() {
    let registry = registry();
    let roof = begin(&registry, "rooftop", "na");
    assert_eq!(roof.plant().place(), Some(&id("place/us_ny")));
    let back_room = begin(&registry, "starter_room", "na");
    assert!(roof.campus().owned_tiles() < back_room.campus().owned_tiles() / 4);
    assert!(roof.campus().power_percent() > 100);
    assert!(roof.campus().land_price() > back_room.campus().land_price());
    assert!(roof.business().leads_percent() > 100);
}

#[test]
fn a_furnished_start_is_the_same_from_the_same_seed() {
    let registry = registry();
    let options = options_for("rival", "na", Difficulty::Hard, Complexity::Expert);
    let a = GameState::new(&registry, &options).unwrap();
    let b = GameState::new(&registry, &options).unwrap();
    assert_eq!(a.hash(), b.hash());
    let other = NewGame {
        seed: options.seed + 1,
        ..options
    };
    let c = GameState::new(&registry, &other).unwrap();
    assert_ne!(a.hash(), c.hash());
}

#[test]
fn a_start_with_a_city_of_its_own_takes_its_prices() {
    let registry = registry();
    let roof = begin(&registry, "rooftop", "eu");
    let london = &registry.place[&id("place/eu_gb")].spec;
    assert_eq!(roof.campus().power_percent(), london.power_percent);
}
