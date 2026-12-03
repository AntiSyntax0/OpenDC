//! Accelerator cards, and the clients who ask for them.

mod common;

use common::*;
use opendc_sim::business::{PlanTerms, fit, going_rate, terms_from_template};
use opendc_sim::{Command, CommandError as E};

fn template(world: &World, name: &str, pool: Option<u32>) -> PlanTerms {
    let mut terms = terms_from_template(&world.registry, &id(&format!("plan_template/{name}")))
        .unwrap_or_else(|| panic!("no template {name}"));
    terms.pool = pool;
    terms
}

fn pool(world: &mut World, name: &str, system: &str) -> u32 {
    world.apply(Command::CreatePool {
        name: name.into(),
        system: id(&format!("os/{system}")),
    });
    world.game().business().pools().last().unwrap().number
}

#[test]
fn cards_decide_which_servers_can_be_sold_whole() {
    let mut room = room_serving(options("na"), "pdu/na_120v_20a", "inference");
    let servers = room.servers.clone();
    let world = &mut room.world;
    let pool = pool(world, "Cards", "pane_server");
    for &gear in &servers {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    world.run(DAY / 4);
    let business = world.game().business();
    let member = business
        .members()
        .find(|&(g, _)| g == servers[0])
        .unwrap()
        .1;
    assert!(member.ai > 0, "{member:?}");
    let mut size = template(world, "dedicated_starter", None).size;
    size.ai_score = member.ai;
    assert!(business.suits_dedicated(servers[0], &size));
    size.ai_score = member.ai + 1;
    assert!(!business.suits_dedicated(servers[0], &size));
}

#[test]
fn a_server_with_no_cards_cannot_carry_any_score() {
    let mut room = room("na");
    let servers = room.servers.clone();
    let world = &mut room.world;
    let pool = pool(world, "Plain", "pane_server");
    world.apply(Command::AssignServer {
        gear: servers[0],
        pool: Some(pool),
    });
    world.run(DAY / 4);
    let mut size = template(world, "dedicated_starter", None).size;
    size.cores = 1;
    size.memory_gb = 1;
    size.ssd_gb = 1;
    size.ai_score = 0;
    assert!(world.game().business().suits_dedicated(servers[0], &size));
    size.ai_score = 1;
    assert!(!world.game().business().suits_dedicated(servers[0], &size));
}

#[test]
fn a_plan_with_cards_costs_more_and_is_topped_up_on_request() {
    let mut world = World::new("na");
    let mut plain = template(&world, "dedicated_starter", None);
    plain.upgrades.ai_100_cents = 0;
    let mut cards = plain.clone();
    cards.size.ai_score = 500;
    let base = going_rate(&world.registry, &plain).cents();
    let more = going_rate(&world.registry, &cards).cents();
    assert!(more > base, "{more} {base}");
    // Someone who wants cards cannot be sold a plan that has none, unless
    // the plan offers to add them.
    let mut need = plain.size;
    need.ai_score = 300;
    assert!(fit(&world.registry, &plain, &need).is_none());
    let mut offering = plain.clone();
    offering.upgrades.ai_100_cents = 5000;
    let topped = fit(&world.registry, &offering, &need).expect("offered");
    assert_eq!(topped.size.ai_score, 300);
    assert_eq!(topped.price.cents(), offering.price.cents() + 3 * 5000);
    // A plan with more than enough cards is cut down to what is wanted, for
    // less, or sold whole if it may not be cut.
    let sold = fit(&world.registry, &cards, &need).expect("enough");
    assert_eq!(sold.size.ai_score, 300);
    assert!(sold.price < cards.price);
    cards.sell_smaller = false;
    let whole = fit(&world.registry, &cards, &need).expect("enough");
    assert_eq!(whole.size.ai_score, 500);
    // Only whole servers have cards.
    let pool = pool(&mut world, "Cards", "pane_server");
    let mut ok = template(&world, "dedicated_starter", Some(pool));
    ok.size.ai_score = 500;
    world.apply(Command::SavePlan {
        number: None,
        terms: Box::new(ok),
        keep_old_prices: false,
    });
    let pool = world.game().business().pools().last().unwrap().number;
    let mut vps = template(&world, "vps_small", Some(pool));
    vps.size.ai_score = 100;
    let refused = world.refused(Command::SavePlan {
        number: None,
        terms: Box::new(vps),
        keep_old_prices: false,
    });
    assert!(matches!(refused, E::BadPlan | E::WrongPool), "{refused:?}");
}

#[test]
fn ai_clients_are_in_the_base_game() {
    let registry = registry();
    for name in ["segment/ml_startups", "segment/ai_labs"] {
        let segment = &registry.segment[&id(name)].spec;
        for want in &segment.wants {
            assert!(want.sizes.iter().all(|s| s.ai_score > 0), "{name}");
        }
    }
    // Training labs want the fast port, and a great deal of data.
    let labs = &registry.segment[&id("segment/ai_labs")].spec.wants[0];
    assert!(
        labs.sizes
            .iter()
            .all(|s| s.port_mbps >= 25_000 && s.hdd_gb >= 32_000)
    );
}
