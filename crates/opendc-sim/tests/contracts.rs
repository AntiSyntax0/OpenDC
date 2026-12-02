//! The job board, bidding, hosting under an agreement and batch work.

mod common;

use common::*;
use opendc_data::defs::ContractKind;
use opendc_sim::business::{BACKUP_CHANGE_PERCENT, ContractState, Event, Offer, Source};
use opendc_sim::{Command, CommandError as E, Complexity, Money, Skill};

/// A room whose two servers make one pool.
fn selling(system: &str) -> (Room, u32) {
    let mut room = room("na");
    let servers = room.servers.clone();
    let world = &mut room.world;
    let pool = pool(world, "Work", system);
    for gear in servers {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    // The systems install.
    world.run(DAY / 4);
    (room, pool)
}

fn pool(world: &mut World, name: &str, system: &str) -> u32 {
    world.apply(Command::CreatePool {
        name: name.into(),
        system: id(&format!("os/{system}")),
    });
    world.game().business().pools().last().unwrap().number
}

/// Leaves only one kind of job to be posted, for anyone to see, and waits for
/// one.
fn only(world: &mut World, template: &str) -> Offer {
    let wanted = id(&format!("contract/{template}"));
    world.registry.contract.retain(|name, _| *name == wanted);
    world
        .registry
        .contract
        .get_mut(&wanted)
        .unwrap()
        .spec
        .min_reputation = 0;
    // What was posted before goes.
    let old: Vec<u32> = world
        .game()
        .business()
        .offers()
        .iter()
        .filter(|o| o.job.template != wanted)
        .map(|o| o.number)
        .collect();
    for offer in old {
        world.apply(Command::DeclineOffer { offer });
    }
    for _ in 0..30 * 24 {
        if let Some(offer) = world.game().business().offers().first() {
            return offer.clone();
        }
        world.run(60);
    }
    panic!("nothing was posted");
}

fn events(world: &World) -> Vec<Event> {
    world.game().business().news().map(|n| n.event).collect()
}

fn run_until(world: &mut World, most: u64, done: impl Fn(&World) -> bool) {
    for _ in 0..most / 10 {
        if done(world) {
            return;
        }
        world.run(10);
    }
    panic!("it never happened: {:?}", events(world));
}

#[test]
fn the_board_fills_at_once_with_what_a_small_name_may_see() {
    let mut world = World::new("na");
    assert!(world.game().business().offers().is_empty());
    world.run(60);
    let business = world.game().business();
    assert!(!business.offers().is_empty());
    for offer in business.offers() {
        let spec = &world.registry.contract[&offer.job.template].spec;
        assert!(spec.min_reputation <= business.reputation());
        assert_eq!(offer.source, Source::Board);
        assert!(offer.job.pay > Money::ZERO);
        assert_eq!(offer.job.kind, spec.kind);
    }
}

#[test]
fn hosting_sets_room_aside_pays_by_the_day_and_costs_to_walk_away_from() {
    let (mut room, pool) = selling("trestle");
    let server = room.servers[0];
    let world = &mut room.world;
    let offer = only(world, "few_machines");
    let web = pool_with_wrong_role(world);
    assert_eq!(
        world.refused(Command::AcceptOffer {
            offer: offer.number,
            pool: web,
            backup: false,
        }),
        E::WrongPool
    );
    // There is no storage pool to keep copies in.
    assert_eq!(
        world.refused(Command::AcceptOffer {
            offer: offer.number,
            pool,
            backup: true,
        }),
        E::NoBackupPool
    );
    let sold = |world: &World| {
        let business = world.game().business();
        business
            .pool_figures(&world.registry, world.game().plant(), pool)
            .1
    };
    assert_eq!(sold(world).memory_mb, 0);
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool,
        backup: false,
    });
    let contract = world.game().business().contracts().next().unwrap().clone();
    assert_eq!(contract.state, ContractState::Setup);
    assert_eq!(contract.placed(), usize::from(offer.job.units));
    let each = u64::from(offer.job.size.memory_gb) * 1024;
    assert_eq!(sold(world).memory_mb, each * u64::from(offer.job.units));
    assert_eq!(
        world.refused(Command::AssignServer {
            gear: server,
            pool: None,
        }),
        E::ServerInUse
    );
    assert_eq!(world.refused(Command::DeletePool { pool }), E::PoolInUse);
    world.run(DAY * 3);
    let business = world.game().business();
    let contract = business.contracts().next().unwrap();
    assert_eq!(contract.state, ContractState::Active);
    assert_eq!(contract.downtime(), 0);
    let paid: Money = world
        .game()
        .history()
        .fold(Money::ZERO, |sum, d| sum.plus(d.ledger.contracts));
    // Two or three days at a thirtieth or so of a month.
    assert!(
        paid > Money::from_cents(offer.job.pay.cents() / 20),
        "{paid:?}"
    );
    assert!(
        paid < Money::from_cents(offer.job.pay.cents() / 7),
        "{paid:?}"
    );
    let number = contract.number;
    let fee = business.exit_fee(number);
    assert!(fee > Money::ZERO);
    let cash = world.game().company().cash;
    world
        .session
        .issue(
            &world.registry,
            Command::CancelContract { contract: number },
        )
        .unwrap();
    assert_eq!(cash.minus(world.game().company().cash), fee);
    assert!(world.game().business().contracts().next().is_none());
    assert!(events(world).contains(&Event::JobCancelled));
    assert_eq!(sold(world).memory_mb, 0);
    let account = world.game().business().account(&offer.job.client).unwrap();
    assert_eq!(account.failed, 1);
    assert!(account.regard < 500);
}

fn pool_with_wrong_role(world: &mut World) -> u32 {
    pool(world, "Sites", "porchlight")
}

#[test]
fn a_contract_with_no_room_is_withdrawn() {
    let mut world = World::new("na");
    let pool = pool(&mut world, "Empty", "trestle");
    let offer = only(&mut world, "few_machines");
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool,
        backup: false,
    });
    let before = world.game().business().reputation();
    world.run(DAY * 7);
    assert!(world.game().business().contracts().next().is_none());
    assert!(events(&world).contains(&Event::JobWithdrawn));
    assert!(world.game().business().reputation() < before);
}

#[test]
fn a_missed_agreement_costs_credits() {
    let (mut room, pool) = selling("trestle");
    let (pdu, feed) = (room.pdu, room.panel);
    let world = &mut room.world;
    let offer = only(world, "few_machines");
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool,
        backup: false,
    });
    world.run(DAY);
    let breaker = world
        .game()
        .plant()
        .links()
        .find(|(_, l)| l.breaker.is_some())
        .map(|(n, _)| n)
        .unwrap();
    let _ = (pdu, feed);
    // Half a day in the dark, with a standard agreement's seven hours.
    world.apply(Command::SwitchBreaker {
        link: breaker,
        on: false,
    });
    world.run(DAY / 2);
    assert!(
        world
            .game()
            .business()
            .contracts()
            .next()
            .unwrap()
            .downtime()
            >= 11 * 60
    );
    world.apply(Command::SwitchBreaker {
        link: breaker,
        on: true,
    });
    world.run(DAY * 32);
    assert!(
        events(world).contains(&Event::SlaMissed),
        "{:?}",
        events(world)
    );
    let credits: Money = world
        .game()
        .history()
        .fold(Money::ZERO, |sum, d| sum.plus(d.ledger.credits));
    assert_eq!(credits, Money::from_cents(offer.job.pay.cents() * 10 / 100));
}

#[test]
fn batch_work_runs_on_idle_servers_draws_power_and_pays_a_bonus_for_haste() {
    let (mut room, pool) = selling("trestle");
    let world = &mut room.world;
    let offer = only(world, "render");
    assert_eq!(offer.job.kind, ContractKind::Batch);
    let idle = world.game().power_flow(&world.registry).panel_watts();
    let network = world.game().network(&world.registry);
    let rate = world.game().business().idle_compute(
        &world.registry,
        world.game().plant(),
        &network,
        pool,
        4,
    );
    // Two web servers with nothing else to do.
    assert_eq!(rate, 124);
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool,
        backup: false,
    });
    world.run(61);
    let busy = world.game().power_flow(&world.registry).panel_watts();
    assert!(busy > idle + 50, "{idle} then {busy}");
    let contract = world.game().business().contracts().next().unwrap();
    assert!(contract.done > 0);
    assert_eq!(contract.last_hour, 124);
    run_until(world, DAY * 6, |w| {
        w.game().business().contracts().next().is_none()
    });
    assert!(events(world).contains(&Event::JobDone));
    world.run(DAY);
    let paid: Money = world
        .game()
        .history()
        .fold(Money::ZERO, |sum, d| sum.plus(d.ledger.contracts));
    assert!(paid >= offer.job.pay, "{paid:?} of {:?}", offer.job.pay);
    let rested = world.game().power_flow(&world.registry).panel_watts();
    assert_eq!(rested, idle);
}

#[test]
fn batch_work_that_cannot_be_done_is_called_off() {
    let mut world = World::new("na");
    let pool = pool(&mut world, "Empty", "trestle");
    let offer = only(&mut world, "render");
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool,
        backup: false,
    });
    world.run(u64::from(offer.job.hours) * 60 + 120);
    assert!(events(&world).contains(&Event::JobLate));
    world.run(37 * 60);
    assert!(events(&world).contains(&Event::JobFailed));
    assert!(world.game().business().contracts().next().is_none());
}

#[test]
fn bigger_jobs_are_bid_for() {
    let (mut room, pool) = selling("trestle");
    let world = &mut room.world;
    let offer = only(world, "machine_cluster");
    assert!(offer.biddable);
    assert_eq!(
        world.refused(Command::AcceptOffer {
            offer: offer.number,
            pool,
            backup: false,
        }),
        E::MustBid
    );
    let bid = |percent| Command::BidOffer {
        offer: offer.number,
        percent,
        pool,
        backup: false,
    };
    assert_eq!(world.refused(bid(75)), E::BadBid);
    assert_eq!(world.refused(bid(103)), E::BadBid);
    let client = offer.job.client.clone();
    let business = world.game().business();
    assert!(business.bid_chance(&client, 80) > business.bid_chance(&client, 100));
    assert!(business.bid_chance(&client, 100) > business.bid_chance(&client, 130));
    world.apply(bid(80));
    assert_eq!(world.refused(bid(80)), E::BidPending);
    assert_eq!(world.refused(Command::DeletePool { pool }), E::PoolInUse);
    world.run(31 * 60);
    assert!(world.game().business().offer(offer.number).is_none());
    // At a chance of better than nine in ten, this seed wins.
    assert!(
        events(world).contains(&Event::BidWon),
        "{:?}",
        events(world)
    );
    let contract = world.game().business().contracts().next().unwrap();
    assert_eq!(contract.job.pay.cents(), offer.job.pay.cents() * 80 / 100);
}

#[test]
fn contracts_survive_a_replay() {
    let (mut room, pool) = selling("trestle");
    let world = &mut room.world;
    world.run(60);
    let offer = world
        .game()
        .business()
        .offers()
        .iter()
        .find(|o| !o.biddable)
        .unwrap()
        .number;
    let _ = world.session.issue(
        &world.registry,
        Command::AcceptOffer {
            offer,
            pool,
            backup: false,
        },
    );
    world.run(DAY * 5);
    let replayed = world.session.replay().run(&world.registry).unwrap();
    assert_eq!(replayed.hash(), world.game().hash());
}

#[test]
fn copies_go_to_another_pool_and_save_the_day() {
    let mut options = options("na");
    options.failure_percent = 0;
    let mut room = room_with(options);
    let (first, second) = (room.servers[0], room.servers[1]);
    let world = &mut room.world;
    let main = pool(world, "Main", "cistern");
    let copies = pool(world, "Copies", "cistern");
    world.apply(Command::AssignServer {
        gear: first,
        pool: Some(main),
    });
    world.apply(Command::AssignServer {
        gear: second,
        pool: Some(copies),
    });
    // The web servers have no spinning disks, so ask for solid state.
    let wanted = id("contract/offsite_copies");
    let size = &mut world.registry.contract.get_mut(&wanted).unwrap().spec.size;
    (size.hdd_gb, size.ssd_gb) = (0, 40);
    world.run(DAY / 4);
    let offer = only(world, "offsite_copies");
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool: main,
        backup: true,
    });
    world.run(DAY);
    let contract = world.game().business().contracts().next().unwrap();
    assert_eq!(contract.state, ContractState::Active, "{contract:?}");
    for unit in &contract.places {
        assert_eq!(unit.host, Some(first));
        assert_eq!(unit.backup, Some((second, 40, true)));
    }
    assert!(world.game().business().occupied(second));
    // At the expert level of the network the copies go over it each night.
    assert!(world.game().business().backup_jobs().is_empty());
    let hour = Command::SetBackupHour { hour: 4 };
    assert_eq!(world.refused(hour.clone()), E::NetworkNotExpert);
    world.apply(Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Expert,
    });
    world.apply(hour);
    let started = |world: &World| !world.game().business().backup_jobs().is_empty();
    run_until(world, DAY * 2, started);
    assert_eq!((world.game().tick() % DAY) / 60, 4);
    let job = world.game().business().backup_jobs()[0];
    assert_eq!((job.from, job.to), (first, second));
    let units = world
        .game()
        .business()
        .contracts()
        .next()
        .unwrap()
        .places
        .len() as u64;
    assert_eq!(job.nightly_mb, 40 * units * BACKUP_CHANGE_PERCENT * 10);
    assert_eq!(job.port_mbps, 1000);
    assert!(job.kbps > 0 && job.kbps <= 1_000_000, "{job:?}");
    // It passes through the switch between the two.
    let switch = room.switch;
    let load = world.game().business().traffic().devices[&switch];
    assert!(load.kbps >= job.kbps * 2, "{load:?} {job:?}");
}

#[test]
fn whole_servers_go_to_one_tenant_and_are_wiped_afterwards() {
    let (mut room, pool) = selling("pane_server");
    let servers = room.servers.clone();
    let world = &mut room.world;
    let wanted = id("contract/own_machines");
    let spec = &mut world.registry.contract.get_mut(&wanted).unwrap().spec;
    spec.bid = false;
    spec.units = [2, 2];
    spec.size.cores = 4;
    spec.size.memory_gb = 16;
    spec.size.ssd_gb = 200;
    let offer = only(world, "own_machines");
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool,
        backup: false,
    });
    world.run(DAY);
    let business = world.game().business();
    let contract = business.contracts().next().unwrap();
    assert_eq!(contract.state, ContractState::Active, "{contract:?}");
    for &gear in &servers {
        assert_eq!(business.contract_units_on(gear), 1);
        assert!(!business.suits_dedicated(gear, &offer.job.size));
    }
    // Nothing is left over for batch work.
    let network = world.game().network(&world.registry);
    let idle = business.idle_compute(&world.registry, world.game().plant(), &network, pool, 0);
    assert_eq!(idle, 0);
    let number = contract.number;
    world
        .session
        .issue(
            &world.registry,
            Command::CancelContract { contract: number },
        )
        .unwrap();
    for gear in servers {
        assert!(world.game().business().member(gear).unwrap().install_left > 0);
    }
}
