//! Selling: pools, plans, clients, colocation, tickets and money.

mod common;

use common::*;
use opendc_data::Id;
use opendc_data::geom::Rect;
use opendc_sim::business::{
    ClientState, Event, Oversell, PlanTerms, Priority, buy_chance, commit_for, fit, going_rate,
    terms_from_template,
};
use opendc_sim::plant::{
    DeviceState, End, Kind, LinkSpec, MANAGEMENT_VLAN, Place, VlanFault, VlanPurpose,
};
use opendc_sim::{Command, CommandError as E, Complexity, Money, Skill};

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

fn sell(world: &mut World, terms: PlanTerms) -> u32 {
    world.apply(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    world.game().business().plans().last().unwrap().number
}

fn active(world: &World) -> usize {
    world
        .game()
        .business()
        .clients()
        .filter(|c| c.state == ClientState::Active)
        .count()
}

/// A room selling virtual servers and web hosting from one server each.
fn selling() -> Room {
    selling_with(options("na"))
}

fn selling_with(options: opendc_sim::NewGame) -> Room {
    let mut room = room_with(options);
    let servers = room.servers.clone();
    let world = &mut room.world;
    let vps = pool(world, "Virtual", "trestle");
    let web = pool(world, "Web", "porchlight");
    world.apply(Command::SetOversell {
        pool: vps,
        oversell: Oversell {
            cpu: 300,
            memory: 100,
            disk: 150,
        },
    });
    for (server, pool) in [(servers[0], vps), (servers[1], web)] {
        world.apply(Command::AssignServer {
            gear: server,
            pool: Some(pool),
        });
    }
    for name in ["vps_small", "vps_medium"] {
        let terms = template(world, name, Some(vps));
        sell(world, terms);
    }
    let terms = template(world, "web_10", Some(web));
    sell(world, terms);
    room
}

#[test]
fn people_buy_less_the_dearer_it_is() {
    assert_eq!(buy_chance(20), 98);
    assert_eq!(buy_chance(100), 72);
    assert_eq!(buy_chance(160), 0);
    assert_eq!(buy_chance(1000), 0);
    let mut last = 100;
    for price in 0..200 {
        let chance = buy_chance(price);
        assert!(chance <= last);
        last = chance;
    }
}

#[test]
fn ready_made_plans_are_priced_near_the_going_rate() {
    let world = World::new("na");
    for id in world.registry.plan_template.keys() {
        let terms = terms_from_template(&world.registry, id).unwrap();
        let ratio = terms.price.cents() * 100 / going_rate(&world.registry, &terms).cents();
        assert!((85..=115).contains(&ratio), "{id}: {ratio}%");
    }
}

#[test]
fn plans_need_a_pool_that_runs_the_right_system() {
    let mut world = World::new("na");
    let web = pool(&mut world, "Web", "porchlight");
    let save = |terms: PlanTerms| Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    };
    let none = template(&world, "vps_small", None);
    assert_eq!(world.refused(save(none)), E::NeedsPool);
    let wrong = template(&world, "vps_small", Some(web));
    assert_eq!(world.refused(save(wrong)), E::WrongPool);
    let mut empty = template(&world, "colo_1u", None);
    empty.size.watts = 0;
    assert_eq!(world.refused(save(empty)), E::BadPlan);
    let plan = template(&world, "web_10", Some(web));
    sell(&mut world, plan);
    assert_eq!(
        world.refused(Command::DeletePool { pool: web }),
        E::PoolInUse
    );
}

#[test]
fn clients_sign_up_start_and_pay() {
    let mut room = selling();
    let world = &mut room.world;
    world.run(20 * DAY);
    let business = world.game().business();
    let clients = active(world);
    assert!(
        clients >= 5,
        "only {clients}: {:?}",
        business.news().count()
    );
    assert!(business.monthly_sales() > Money::from_units(40));
    let day = world.game().history().last().unwrap().ledger;
    assert!(day.sales > Money::ZERO, "{day:?}");
    assert!(day.power > Money::ZERO, "{day:?}");
    assert!(business.traffic().internet.peak_kbps > 0);
    // Nobody is sold more than there is room for.
    for (gear, _) in business.members() {
        let room = business.room_on(&world.registry, gear);
        let taken = business.taken_on(&world.registry, gear);
        assert!(taken.memory_mb <= room.memory_mb);
        assert!(taken.cpu_milli <= room.cpu_milli);
        assert!(taken.ssd_gb <= room.ssd_gb);
    }
}

#[test]
fn cables_that_work_as_one_split_the_traffic() {
    let mut room = selling();
    let (server, switch) = (room.servers[0], room.switch);
    let world = &mut room.world;
    world.apply(Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Expert,
    });
    world.connect(vec![LinkSpec::new(
        End::Net {
            gear: server,
            port: 1,
        },
        End::Net {
            gear: switch,
            port: 5,
        },
        id("cable/cat6"),
    )]);
    world.settle();
    let both: Vec<u32> = [0, 5]
        .into_iter()
        .map(|port| {
            let end = End::Net { gear: switch, port };
            world.game().plant().link_at(end).unwrap().0
        })
        .collect();
    world.apply(Command::GroupCables {
        links: both.clone(),
    });
    world.run(10 * DAY);
    let loads = &world.game().business().traffic().links;
    let [a, b] = [loads[&both[0]], loads[&both[1]]];
    assert!(a.peak_kbps > 0 && b.peak_kbps > 0, "{a:?} {b:?}");
    assert!(a.kbps.abs_diff(b.kbps) <= 1, "{a:?} {b:?}");
}

#[test]
fn a_server_with_clients_stays_in_its_pool() {
    let mut room = selling();
    let server = room.servers[0];
    let world = &mut room.world;
    world.run(10 * DAY);
    assert!(world.game().business().occupied(server));
    let out = Command::AssignServer {
        gear: server,
        pool: None,
    };
    assert_eq!(world.refused(out), E::ServerInUse);
}

#[test]
fn turning_a_client_away_and_dropping_one() {
    let mut room = selling();
    let world = &mut room.world;
    let plans: Vec<_> = world.game().business().plans().to_vec();
    for plan in plans {
        let mut terms = plan.terms;
        terms.approval = true;
        world.apply(Command::SavePlan {
            number: Some(plan.number),
            terms: Box::new(terms),
            keep_old_prices: false,
        });
    }
    let first = |world: &World| world.game().business().clients().next().map(|c| c.number);
    for _ in 0..20 * DAY {
        if first(world).is_some() {
            break;
        }
        world.run(1);
    }
    let client = first(world).expect("somebody asks");
    let state = |world: &World, n| world.game().business().client(n).map(|c| c.state);
    assert_eq!(state(world, client), Some(ClientState::Requested));
    world.apply(Command::AnswerRequest {
        client,
        accept: true,
    });
    world.run(DAY);
    assert_eq!(state(world, client), Some(ClientState::Active));
    let before = world.game().business().reputation();
    world.apply(Command::DropClient { client });
    assert_eq!(state(world, client), None);
    assert!(world.game().business().reputation() < before);
}

#[test]
fn outages_upset_clients() {
    let mut room = selling();
    let world = &mut room.world;
    world.run(15 * DAY);
    let mood = |world: &World| {
        let clients: Vec<u32> = world
            .game()
            .business()
            .clients()
            .filter(|c| c.state == ClientState::Active)
            .map(|c| u32::from(c.satisfaction))
            .collect();
        clients.iter().sum::<u32>() / clients.len().max(1) as u32
    };
    let before = mood(world);
    // Cut the power at the panel.
    let feed = world
        .game()
        .plant()
        .links()
        .find(|(_, l)| l.breaker.is_some())
        .map(|(n, _)| n)
        .unwrap();
    world.apply(Command::SwitchBreaker {
        link: feed,
        on: false,
    });
    // Two midnights, so at least one whole day without service is judged.
    world.run(2 * DAY);
    assert!(
        mood(world) < before.saturating_sub(100),
        "{before} {}",
        mood(world)
    );
    // Nobody pays for a day without service.
    world.run(DAY);
    assert_eq!(
        world.game().history().last().unwrap().ledger.sales,
        Money::ZERO
    );
}

#[test]
fn colocation_gear_arrives_and_is_racked_and_cabled() {
    let mut room = room("na");
    let rack = room.rack;
    let world = &mut room.world;
    world.apply(Command::SetColoRack { rack, on: true });
    for name in ["colo_1u", "colo_2u"] {
        let mut terms = template(world, name, None);
        // Cheap enough to be snapped up.
        terms.price = Money::from_cents(terms.price.cents() * 7 / 10);
        terms.limit = 1;
        sell(world, terms);
    }
    world.run(30 * DAY);
    let business = world.game().business();
    assert!(
        active(world) >= 1,
        "{:?}",
        business.clients().collect::<Vec<_>>()
    );
    let client = business
        .clients()
        .find(|c| c.state == ClientState::Active)
        .unwrap();
    let gear: Vec<_> = world.game().plant().client_gear(client.number).collect();
    assert_eq!(gear.len(), usize::from(client.boxes));
    let network = world.game().network(&world.registry);
    for (number, item) in &gear {
        assert!(matches!(item.place, Place::Rack { .. }) && item.installed);
        assert!(network.online.contains_key(number));
        assert!(matches!(item.kind, Kind::Client(_)));
    }
    let (number, theirs) = (client.number, gear[0].0);
    let all: Vec<u32> = gear.iter().map(|(id, _)| *id).collect();
    // Their space cannot be sold from under them, nor their gear fiddled with.
    assert_eq!(
        world.refused(Command::SetColoRack { rack, on: false }),
        E::RackRented
    );
    assert_eq!(
        world.refused(Command::SetLoadTest {
            gear: theirs,
            on: true
        }),
        E::ClientEquipment
    );
    assert_eq!(
        world.refused(Command::Remove { gear: vec![theirs] }),
        E::ClientEquipment
    );
    let cabled = |world: &World| {
        let links = world.game().plant().links();
        links
            .flat_map(|(_, l)| [l.a.gear(), l.b.gear()])
            .flatten()
            .filter(|id| all.contains(id))
            .count()
    };
    assert!(cabled(world) >= all.len() * 2);
    world.apply(Command::DropClient { client: number });
    assert_eq!(world.game().plant().client_gear(number).count(), 0);
    // Their cables are pulled out with their gear.
    assert_eq!(cabled(world), 0);
}

/// A game with some clients, to run on from a copy.
fn with_clients() -> (opendc_sim::GameState, opendc_data::Registry, Vec<u32>) {
    let mut room = selling();
    room.world.run(40 * DAY);
    let numbers: Vec<u32> = room
        .world
        .game()
        .business()
        .clients()
        .filter(|c| c.state == ClientState::Active)
        .map(|c| c.number)
        .collect();
    assert!(numbers.len() >= 2, "{numbers:?}");
    (
        room.world.game().clone(),
        room.world.registry.clone(),
        numbers,
    )
}

fn news(game: &opendc_sim::GameState, event: Event) -> usize {
    game.business().news().filter(|n| n.event == event).count()
}

fn days(game: &mut opendc_sim::GameState, registry: &opendc_data::Registry, n: u64) {
    for _ in 0..n * DAY {
        game.step(registry);
    }
}

#[test]
fn an_attack_without_filtering_slows_everyone_and_a_null_route_spares_the_rest() {
    let (mut game, registry, clients) = with_clients();
    let target = clients[0];
    game.business_mut().pretend_attack(target, 800, 2);
    let network = game.network(&registry);
    let reach = game.business().reach(game.plant(), &registry, &network);
    assert_eq!(reach.down, Some(target));
    assert!(reach.slows_all);
    // Only the owner of the address can cut it off, and only while attacked.
    assert_eq!(
        game.apply(
            &registry,
            &Command::SetNullRoute {
                client: clients[1],
                on: true
            }
        )
        .unwrap_err(),
        E::NotUnderAttack
    );
    game.apply(
        &registry,
        &Command::SetNullRoute {
            client: target,
            on: true,
        },
    )
    .unwrap();
    let network = game.network(&registry);
    let reach = game.business().reach(game.plant(), &registry, &network);
    assert_eq!(reach.down, Some(target));
    assert!(!reach.slows_all);
    assert_eq!(
        game.apply(
            &registry,
            &Command::SetNullRoute {
                client: target,
                on: true
            }
        )
        .unwrap_err(),
        E::NothingToDo
    );
    // It runs its length, and is told.
    let told = news(&game, Event::AttackEnded);
    days(&mut game, &registry, 2);
    assert_ne!(game.business().attack().map(|a| a.client), Some(target));
    assert!(news(&game, Event::AttackEnded) > told);
}

#[test]
fn filtering_is_paid_for_by_the_day_and_kept_to_the_levels() {
    let (mut game, registry, clients) = with_clients();
    let client = clients[0];
    let filter = Command::SetFiltered { client, on: true };
    game.apply(&registry, &filter).unwrap();
    assert!(game.business().is_filtered(client));
    assert_eq!(game.apply(&registry, &filter).unwrap_err(), E::NothingToDo);
    // The same day without it comes to a day's fee more.
    let mut free = game.clone();
    free.apply(&registry, &Command::SetFiltered { client, on: false })
        .unwrap();
    days(&mut game, &registry, 1);
    days(&mut free, &registry, 1);
    let paid = free.company().cash.cents() - game.company().cash.cents();
    assert_eq!(paid, opendc_sim::business::FILTER_FEE_CENTS_A_DAY);
    game.apply(&registry, &Command::SetFiltered { client, on: false })
        .unwrap();
    assert!(!game.business().is_filtered(client));
    game.apply(
        &registry,
        &Command::SetLevel {
            skill: Skill::Network,
            level: Complexity::Technician,
        },
    )
    .unwrap();
    assert_eq!(
        game.apply(&registry, &filter).unwrap_err(),
        E::NetworkNotEngineer
    );
}

#[test]
fn a_hole_that_is_not_closed_is_used_and_a_patch_costs_a_restart() {
    let (mut game, registry, _) = with_clients();
    let switch = game
        .plant()
        .gear()
        .find(|(_, g)| g.kind.is_switch() && g.installed)
        .map(|(id, _)| id)
        .expect("a switch");
    let number = game.business_mut().pretend_hole(3);
    assert_eq!(
        game.plant().open_holes(switch, game.business().holes()),
        [number]
    );
    // Patching closes it, and the switch restarts.
    game.apply(&registry, &Command::PatchDevice { gear: switch })
        .unwrap();
    assert!(game.plant().item(switch).unwrap().restart > 0);
    assert!(
        game.plant()
            .open_holes(switch, game.business().holes())
            .is_empty()
    );
    assert_eq!(
        game.apply(&registry, &Command::PatchDevice { gear: switch })
            .unwrap_err(),
        E::NothingToDo
    );
    let before = game.business().reputation();
    days(&mut game, &registry, 4);
    assert_eq!(news(&game, Event::Breach), 0);
    assert!(game.business().holes().is_empty());
    // Another goes unpatched, with nothing in front of the switches.
    game.business_mut().pretend_hole(1);
    days(&mut game, &registry, 2);
    assert_eq!(news(&game, Event::Breach), 1);
    assert!(game.business().reputation() < before);
}

#[test]
fn the_technician_has_holes_closed_out_of_sight() {
    let (mut game, registry, _) = with_clients();
    game.apply(
        &registry,
        &Command::SetLevel {
            skill: Skill::Network,
            level: Complexity::Technician,
        },
    )
    .unwrap();
    game.business_mut().pretend_hole(3);
    days(&mut game, &registry, 4);
    assert_eq!(news(&game, Event::Breach), 0);
    assert!(game.business().holes().is_empty());
    let switch = game
        .plant()
        .gear()
        .find(|(_, g)| g.kind.is_switch())
        .map(|(id, _)| id)
        .unwrap();
    assert_eq!(
        game.apply(&registry, &Command::PatchDevice { gear: switch })
            .unwrap_err(),
        E::NetworkNotEngineer
    );
}

#[test]
fn abuse_that_nothing_stops_costs_standing_until_the_client_is_cut_off() {
    let (mut game, registry, clients) = with_clients();
    let client = clients[0];
    game.business_mut().pretend_abuse(client);
    let before = game.business().reputation();
    days(&mut game, &registry, 2);
    assert!(game.business().reputation() <= before);
    days(&mut game, &registry, 4);
    assert!(game.business().client(client).is_none());
    assert!(game.business().abuse().all(|(c, _)| c != client));
}

#[test]
fn a_client_kept_apart_is_moved_into_a_vlan_of_their_own() {
    let mut room = room("na");
    let rack = room.rack;
    let world = &mut room.world;
    world.apply(Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Technician,
    });
    world.apply(Command::SetColoRack { rack, on: true });
    let mut terms = template(world, "colo_1u", None);
    terms.price = Money::from_cents(terms.price.cents() * 7 / 10);
    terms.limit = 1;
    sell(world, terms);
    // A client comes when one does, and has their gear racked and cabled.
    let mut client = None;
    for _ in 0..120 {
        world.run(DAY);
        let found = world
            .game()
            .business()
            .clients()
            .find(|c| c.state == ClientState::Active)
            .map(|c| c.number);
        let racked = found.is_some_and(|n| world.game().plant().client_gear(n).next().is_some());
        if racked {
            client = found;
            break;
        }
    }
    let client = client.expect("a colocation client");
    let theirs: Vec<u32> = world
        .game()
        .plant()
        .client_gear(client)
        .map(|(id, _)| id)
        .collect();
    assert_eq!(
        world.refused(Command::SetClientVlan { client, vlan: None }),
        E::NetworkNotEngineer
    );
    let online = |world: &World| {
        let network = world.game().network(&world.registry);
        theirs.iter().all(|g| network.online.contains_key(g))
    };
    assert!(online(world));
    // The move to the engineer gives them one, and nothing goes off.
    world.apply(Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Engineer,
    });
    let own = world.game().business().client(client).unwrap().vlan;
    let own = own.expect("their own VLAN");
    let made = world.game().plant().vlan(own).unwrap();
    assert_eq!(made.purpose, VlanPurpose::Client);
    world.run(30);
    assert!(online(world));
    let network = world.game().network(&world.registry);
    assert!(network.leaks.is_empty(), "{:?}", network.leaks);
    assert_eq!(network.vlan_of[&theirs[0]], own);
    // In another VLAN than theirs, they are off.
    world.apply(Command::SetClientVlan { client, vlan: None });
    world.run(10);
    assert!(!online(world));
    let fault = world.game().network(&world.registry).vlan_faults[&theirs[0]];
    assert_eq!(fault, VlanFault::Wrong { has: own, wants: 1 });
    world.apply(Command::SetClientVlan {
        client,
        vlan: Some(own),
    });
    world.run(10);
    assert!(online(world));
    assert_eq!(
        world.refused(Command::SetClientVlan {
            client,
            vlan: Some(MANAGEMENT_VLAN)
        }),
        E::UnknownVlan
    );
    assert_eq!(
        world.refused(Command::SetClientVlan {
            client,
            vlan: Some(99)
        }),
        E::UnknownVlan
    );
}

#[test]
fn automation_costs_a_fee_and_priorities_are_kept() {
    let mut world = World::new("na");
    let kind: Id = id("ticket/reboot");
    let cash = world.game().company().cash;
    world.apply(Command::SetAutomation {
        kind: kind.clone(),
        on: true,
    });
    assert_eq!(
        cash.minus(world.game().company().cash),
        Money::from_units(400)
    );
    world.apply(Command::SetTicketPriority {
        kind: kind.clone(),
        priority: Priority::High,
    });
    assert_eq!(world.game().business().priority(&kind), Priority::High);
    assert_eq!(
        world.refused(Command::SetAutomation {
            kind: id("ticket/console"),
            on: true
        }),
        E::CannotAutomate
    );
}

#[test]
fn unpaid_bills_cut_the_utilities_off_until_paid() {
    let mut world = World::new("na");
    // Spend everything, then let the fees mount.
    spend_almost_all(&mut world);
    for _ in 0..200 {
        if world.game().campus().suspended() {
            break;
        }
        world.run(DAY);
    }
    assert!(world.game().campus().suspended());
    assert!(world.game().business().days_in_debt() >= 28);
    let amount = Money::from_units(5000);
    world
        .session
        .issue(&world.registry, Command::TakeLoan { amount })
        .unwrap();
    world.run(60);
    assert!(!world.game().campus().suspended());
}

/// Buys land until there is next to no money left.
fn spend_almost_all(world: &mut World) {
    let (width, height) = {
        let campus = world.game().campus();
        (campus.width(), campus.height())
    };
    for size in [8, 4, 2, 1] {
        for y in (0..height).step_by(size as usize) {
            for x in (0..width).step_by(size as usize) {
                let command = Command::BuyLand {
                    area: Rect {
                        x,
                        y,
                        width: size,
                        height: size,
                    },
                };
                if world
                    .game()
                    .quote(&world.registry, &command)
                    .error
                    .is_none()
                {
                    world.apply(command);
                }
            }
        }
    }
    let left = world.game().company().cash;
    assert!(left < Money::from_units(200), "{left}");
}

#[test]
fn selling_is_the_same_every_time() {
    let run = || {
        let mut room = selling();
        room.world.run(40 * DAY);
        let replay = room.world.session.replay();
        let again = replay.run(&room.world.registry).expect("replays");
        assert_eq!(again.hash(), room.world.game().hash());
        room.world.game().hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn a_plan_is_cut_down_or_topped_up_to_suit() {
    let world = World::new("na");
    let plan = template(&world, "vps_medium", None);
    let mut need = plan.size;
    need.traffic_gb = 2000;
    let less = fit(&world.registry, &plan, &need).unwrap();
    assert_eq!(less.size.traffic_gb, 2000);
    assert!(less.price < plan.price);
    need.traffic_gb = 4500;
    need.memory_gb = 6;
    let more = fit(&world.registry, &plan, &need).unwrap();
    assert_eq!((more.size.memory_gb, more.size.traffic_gb), (6, 5000));
    let extra = 2 * plan.upgrades.memory_gb_cents + 2 * plan.upgrades.traffic_tb_cents;
    assert_eq!(more.price.cents(), plan.price.cents() + extra);
    // Without either option it is all or nothing.
    let mut strict = plan.clone();
    strict.sell_smaller = false;
    strict.upgrades = Default::default();
    assert!(fit(&world.registry, &strict, &need).is_none());
    need = plan.size;
    need.traffic_gb = 2000;
    let whole = fit(&world.registry, &strict, &need).unwrap();
    assert_eq!(whole, strict);
}

#[test]
fn backups_with_nowhere_to_go_do_not_cost_the_sale() {
    // The room has no storage pool, though both plans offer backups.
    let mut room = selling();
    let world = &mut room.world;
    world.run(30 * DAY);
    let business = world.game().business();
    assert!(business.clients().all(|c| c.backup.is_none()));
    assert!(business.without_backups() > 0 || business.clients().any(|c| c.need != c.terms.size),);
}

#[test]
#[ignore = "prints the early economy"]
fn print_economy() {
    let mut room = selling();
    for month in 1..=4 {
        room.world.run(30 * DAY);
        let b = room.world.game().business();
        println!(
            "month {month}: clients {} sales/mo {} rep {} lost {:?} ledger {:?}",
            active(&room.world),
            b.monthly_sales(),
            b.reputation(),
            b.lost().collect::<Vec<_>>(),
            b.months()
                .next_back()
                .map(|m| (m.ledger.income(), m.ledger.net()))
        );
    }
    println!("cash {}", room.world.game().company().cash);
}

#[test]
fn burstable_plans_and_allowances_suit_the_right_people() {
    let world = World::new("na");
    let burst = template(&world, "vps_burst", None);
    let medium = template(&world, "vps_medium", None);
    // 100 Mb/s flat for thirty days is 32.4 TB, and half of that is a fair
    // allowance for a committed rate that bursts.
    assert_eq!(commit_for(16_200), 100);
    let mut need = burst.size;
    need.commit_mbps = 0;
    need.traffic_gb = 3000;
    let sold = fit(&world.registry, &burst, &need).unwrap();
    assert_eq!((sold.size.commit_mbps, sold.size.traffic_gb), (20, 0));
    assert!(sold.price < burst.price);
    need = medium.size;
    need.traffic_gb = 0;
    need.commit_mbps = 50;
    assert!(fit(&world.registry, &medium, &need).is_none());
}

#[test]
fn a_ticket_answered_right_closes_and_a_wrong_answer_makes_work() {
    let mut room = selling();
    let world = &mut room.world;
    let answerable = |world: &World| {
        let business = world.game().business();
        let found = business
            .tickets()
            .iter()
            .find(|t| t.case(&world.registry).is_some());
        found.map(|t| (t.number, t.client, t.left))
    };
    let mut hours = 0;
    let (number, client, left) = loop {
        if let Some(found) = answerable(world) {
            break found;
        }
        world.run(60);
        hours += 1;
        assert!(hours < 24 * 90, "no ticket came");
    };
    let mood = |world: &World| world.game().business().client(client).unwrap().satisfaction;
    // Try the answers in turn until one closes it.
    let before = mood(world);
    let mut wrong = 0;
    for choice in 0..3 {
        world.apply(Command::AnswerTicket {
            ticket: number,
            choice,
        });
        let tickets = world.game().business().tickets();
        let Some(ticket) = tickets.iter().find(|t| t.number == number) else {
            break;
        };
        wrong += 1;
        assert!(ticket.left > left);
        assert_ne!(ticket.tried & (1 << choice), 0);
        let again = Command::AnswerTicket {
            ticket: number,
            choice,
        };
        assert_eq!(world.refused(again), E::NothingToDo);
    }
    assert!(wrong <= 2);
    assert!(
        world
            .game()
            .business()
            .tickets()
            .iter()
            .all(|t| t.number != number)
    );
    if wrong > 0 {
        assert!(mood(world) < before);
    }
}

/// A room whose clients miss every monthly payment.
fn selling_to_late_payers() -> Room {
    let mut options = options("na");
    options.late_percent = u16::MAX;
    selling_with(options)
}

fn behind(world: &World) -> Option<u32> {
    let clients = world.game().business().clients();
    clients
        .filter(|c| c.state == ClientState::Active && c.arrears.is_some())
        .map(|c| c.number)
        .next()
}

fn until_someone_is_behind(world: &mut World) -> u32 {
    for _ in 0..120 {
        if let Some(number) = behind(world) {
            return number;
        }
        world.run(DAY);
    }
    panic!("nobody fell behind");
}

fn happened(world: &World, event: Event) -> bool {
    world.game().business().news().any(|n| n.event == event)
}

#[test]
fn only_late_clients_can_be_suspended() {
    let mut room = selling();
    let world = &mut room.world;
    world.run(20 * DAY);
    let number = world.game().business().clients().next().unwrap().number;
    let command = Command::SuspendClient {
        client: number,
        suspend: true,
    };
    assert_eq!(world.refused(command), E::NotOverdue);
    // With nobody ever late, months go by without arrears.
    world.run(60 * DAY);
    assert!(
        world
            .game()
            .business()
            .clients()
            .all(|c| c.arrears.is_none())
    );
}

#[test]
fn suspended_clients_owe_late_fees_but_no_more_service() {
    let mut room = selling_to_late_payers();
    let world = &mut room.world;
    let number = until_someone_is_behind(world);
    world.apply(Command::SuspendClient {
        client: number,
        suspend: true,
    });
    let client = world.game().business().client(number).unwrap();
    assert_eq!(client.state, ClientState::Suspended);
    let (owed, fee) = (client.arrears.unwrap().owed, client.late_fee());
    // At least the payment that failed.
    assert!(owed > Money::ZERO && fee > Money::ZERO);
    for day in 1..=21 {
        world.run(DAY);
        let Some(client) = world.game().business().client(number) else {
            break;
        };
        if client.state != ClientState::Suspended {
            break;
        }
        let weeks = day / 7;
        let expected = Money::from_cents(owed.cents() + weeks * fee.cents());
        assert_eq!(client.arrears.unwrap().owed, expected, "day {day}");
    }
}

#[test]
fn auto_suspend_cuts_off_and_most_pay_up() {
    let mut room = selling_to_late_payers();
    let world = &mut room.world;
    world.apply(Command::SetAutoSuspend { months: Some(1) });
    assert_eq!(world.game().business().auto_suspend(), Some(1));
    for months in [Some(1), Some(4), Some(0)] {
        assert_eq!(
            world.refused(Command::SetAutoSuspend { months }),
            E::NothingToDo
        );
    }
    for _ in 0..200 {
        world.run(DAY);
        for client in world.game().business().clients() {
            if let Some(arrears) = client.arrears
                && client.state == ClientState::Active
            {
                assert!(arrears.days < 30 || arrears.spared);
            }
        }
        if happened(world, Event::Suspended) && happened(world, Event::PaidUp) {
            return;
        }
    }
    panic!("auto-suspend never led to payment");
}

#[test]
fn a_restored_client_is_left_alone() {
    let mut room = selling_to_late_payers();
    let world = &mut room.world;
    let number = until_someone_is_behind(world);
    for suspend in [true, false] {
        world.apply(Command::SuspendClient {
            client: number,
            suspend,
        });
    }
    let client = world.game().business().client(number).unwrap();
    assert_eq!(client.state, ClientState::Active);
    assert!(client.arrears.unwrap().spared);
}

#[test]
fn a_suspended_colocation_clients_machines_are_switched_off_until_they_are_back() {
    let mut options = options("na");
    options.late_percent = u16::MAX;
    let mut room = room_with(options);
    let rack = room.rack;
    let world = &mut room.world;
    // The technician cables their machines up, so that they stay.
    world.apply(Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Technician,
    });
    world.apply(Command::SetColoRack { rack, on: true });
    let mut terms = template(world, "colo_1u", None);
    terms.price = Money::from_cents(terms.price.cents() * 7 / 10);
    sell(world, terms);
    // A colocation client with their machines racked, who falls behind.
    let mut found = None;
    for _ in 0..200 {
        world.run(DAY);
        let business = world.game().business();
        found = business
            .clients()
            .filter(|c| c.state == ClientState::Active && c.arrears.is_some())
            .map(|c| c.number)
            .find(|&n| {
                let plant = world.game().plant();
                let mut theirs = plant.client_gear(n).peekable();
                theirs.peek().is_some() && theirs.all(|(_, g)| g.installed)
            });
        if found.is_some() {
            break;
        }
    }
    let client = found.expect("a colocation client behind on payment");
    let theirs: Vec<u32> = world
        .game()
        .plant()
        .client_gear(client)
        .map(|(id, _)| id)
        .collect();
    let states = |world: &World| {
        let flow = world.game().power_flow(&world.registry);
        theirs
            .iter()
            .map(|g| flow.devices[g].state)
            .collect::<Vec<_>>()
    };
    assert!(states(world).iter().all(|&s| s == DeviceState::Running));
    world.apply(Command::SuspendClient {
        client,
        suspend: true,
    });
    assert!(happened(world, Event::MachinesOff));
    assert!(states(world).iter().all(|&s| s == DeviceState::SwitchedOff));
    world.run(60);
    assert!(states(world).iter().all(|&s| s == DeviceState::SwitchedOff));
    let flow = world.game().power_flow(&world.registry);
    assert!(theirs.iter().all(|g| flow.devices[g].watts == 0));
    // Back on, they start up again.
    world.apply(Command::SuspendClient {
        client,
        suspend: false,
    });
    assert!(happened(world, Event::MachinesOn));
    world.run(1);
    assert!(states(world).iter().all(|&s| s == DeviceState::Booting));
    world.run(60);
    assert!(states(world).iter().all(|&s| s == DeviceState::Running));
}

#[test]
fn every_name_is_used_before_any_comes_round_again() {
    let mut room = selling();
    let world = &mut room.world;
    let mut seen = std::collections::BTreeMap::new();
    for _ in 0..200 {
        world.run(DAY);
        for client in world.game().business().clients() {
            seen.entry(client.number)
                .or_insert_with(|| (client.segment.clone(), client.name.clone()));
        }
    }
    let mut given: std::collections::BTreeMap<_, Vec<_>> = Default::default();
    for (segment, name) in seen.into_values() {
        given.entry(segment).or_default().push(name);
    }
    assert!(!given.is_empty());
    for (segment, names) in given {
        let all = world.registry.segment[&segment].spec.names.len();
        let first: std::collections::BTreeSet<_> = names.iter().take(all).collect();
        assert_eq!(first.len(), names.len().min(all), "{segment}");
    }
}

/// Runs a room that sells managed virtual servers for forty days, and says
/// whether maintenance was asked for, and whether leaving it ever took a
/// system down.
fn managed_for_forty_days(by_hand: bool) -> (bool, bool) {
    let mut room = selling();
    let world = &mut room.world;
    let managed = id("addon/managed");
    let plans: Vec<(u32, PlanTerms)> = world
        .game()
        .business()
        .plans()
        .iter()
        .map(|p| (p.number, p.terms.clone()))
        .collect();
    for (number, mut terms) in plans {
        terms.addons.push(opendc_sim::business::PlanAddon {
            addon: managed.clone(),
            price: Money::from_cents(100),
        });
        world.apply(Command::SavePlan {
            number: Some(number),
            terms: Box::new(terms),
            keep_old_prices: false,
        });
    }
    if by_hand {
        world.apply(Command::SetDeskByHand { on: true });
    }
    let patching = id("ticket/patching");
    let (mut asked, mut down) = (false, false);
    for _ in 0..40 * 24 {
        world.run(60);
        let business = world.game().business();
        for ticket in business.tickets().iter().filter(|t| t.kind == patching) {
            asked = true;
            // Maintenance is planned, so it has its three days even though
            // managed clients are otherwise owed twice as soon.
            assert_eq!(ticket.due - ticket.opened, 72 * 60);
        }
        down |= business.clients().any(|c| c.unpatched > 0);
    }
    (asked, down)
}

#[test]
fn managed_systems_need_maintenance_and_go_down_without_it() {
    assert_eq!(managed_for_forty_days(false), (true, false));
    assert_eq!(managed_for_forty_days(true), (true, true));
}

#[test]
fn nvme_does_for_slower_space_but_not_the_reverse() {
    let world = World::new("na");
    let plan = |name| template(&world, name, None);
    let (turbo, plain) = (plan("vps_nvme"), plan("vps_medium"));
    let mut need = turbo.size;
    // NVMe wanted: only a plan that has it, or sells it, will do.
    assert!(fit(&world.registry, &turbo, &need).is_some());
    need.cores = 2;
    need.memory_gb = 4;
    need.nvme_gb = 80;
    need.traffic_gb = 2000;
    assert!(fit(&world.registry, &plain, &need).is_none());
    // Solid state wanted: NVMe does for it.
    need.nvme_gb = 0;
    need.ssd_gb = 80;
    let sold = fit(&world.registry, &turbo, &need).unwrap();
    assert!(sold.size.nvme_gb >= 80);
    // Hard disk space wanted: a plan of its own sells it for less.
    need.ssd_gb = 0;
    need.hdd_gb = 500;
    let bulk = fit(&world.registry, &plan("vps_hdd"), &need).unwrap();
    assert_eq!(bulk.size.hdd_gb, 500);
    assert!(going_rate(&world.registry, &bulk) < going_rate(&world.registry, &turbo));
}

#[test]
fn every_new_service_has_software_and_can_be_sold() {
    let mut world = World::new("na");
    for (plan, system) in [
        ("game_small", "stockade"),
        ("mail_10", "letterbox"),
        ("object_500", "silo"),
        ("db_25", "rookery"),
    ] {
        let number = pool(&mut world, plan, system);
        let terms = template(&world, plan, Some(number));
        sell(&mut world, terms);
    }
}

#[test]
fn each_day_remembers_what_it_used_and_whether_clients_were_served() {
    let mut room = selling();
    let world = &mut room.world;
    // Short enough that no drive wears out in this world.
    world.run(18 * 24 * 60);
    let used: Vec<_> = world.game().history().filter_map(|d| d.usage).collect();
    assert_eq!(used.len(), world.game().history().count());
    let last = used.last().unwrap();
    assert!(last.watts > 0 && last.power_percent > 0);
    assert!(last.internet_kbps > 0);
    let (owed, down) = world.game().service_record();
    assert!(owed > 0);
    assert_eq!(down, 0);
    // A server pulled out of use shows as downtime.
    let server = room.servers[0];
    let world = &mut room.world;
    let cables: Vec<u32> = world
        .game()
        .plant()
        .links()
        .filter(|(_, l)| l.a.gear() == Some(server) || l.b.gear() == Some(server))
        .map(|(number, _)| number)
        .collect();
    world.apply(Command::Disconnect { links: cables });
    world.run(24 * 60);
    assert!(world.game().service_record().1 > 0);
}

#[test]
fn the_hours_kept_add_up_to_the_days() {
    let mut room = room("na");
    let world = &mut room.world;
    // Everything earned since the start, by the books.
    let earned = |world: &World| {
        let game = world.game();
        let days = game.history().map(|d| d.ledger.net());
        days.fold(game.business().today().net(), Money::plus)
    };
    let to_the_hour = 60 - world.game().tick() % 60;
    world.run(to_the_hour);
    let before = earned(world);
    // Over two midnights.
    world.run(2 * DAY);
    let game = world.game();
    let hours: Vec<_> = game.business().hours().copied().collect();
    let sum = hours[hours.len() - 48..]
        .iter()
        .fold(Money::ZERO, |sum, h| sum.plus(h.net));
    assert_eq!(sum, earned(world).minus(before));
    assert!(sum != Money::ZERO);
    let pue = hours.last().unwrap().pue.unwrap();
    assert!((100..400).contains(&pue), "{pue}");
    assert_eq!(hours.last().unwrap().cash, game.company().cash);
}

#[test]
fn the_outlook_agrees_with_the_weather() {
    let mut room = room("na");
    let (low, high) = room.world.game().outlook(&room.world.registry, 1);
    assert!(low < high);
    // Tomorrow afternoon is as warm as forecast.
    let tick = room.world.game().tick();
    let to_three = DAY - tick % DAY + 15 * 60;
    room.world.run(to_three);
    let now = room.world.game().outside_temperature(&room.world.registry);
    assert_eq!(now, high);
}

#[test]
fn a_client_lost_to_a_rival_can_be_won_back() {
    let mut room = selling();
    let world = &mut room.world;
    let mut lost = None;
    for _ in 0..40 {
        world.run(10 * DAY);
        if let Some(gone) = world.game().business().departed().first() {
            lost = Some(gone.clone());
            break;
        }
    }
    let lost = lost.expect("somebody left in 400 days");
    assert!(lost.days_left > 0);
    let before = world.game().business().clients().count();
    let command = Command::WinBack {
        number: lost.number,
        discount: 30,
    };
    // Too deep a discount is not allowed.
    assert_eq!(
        world.refused(Command::WinBack {
            number: lost.number,
            discount: 31,
        }),
        E::NothingToDo
    );
    match world.game_mut_try(command) {
        // There was no room, and the offer stands.
        Err(E::NoRoom) => {
            assert!(
                world
                    .game()
                    .business()
                    .departed()
                    .iter()
                    .any(|d| d.number == lost.number)
            );
        }
        Err(other) => panic!("{other:?}"),
        // Taken up or turned down, the offer is spent.
        Ok(()) => {
            assert!(
                !world
                    .game()
                    .business()
                    .departed()
                    .iter()
                    .any(|d| d.number == lost.number)
            );
            assert!(world.game().business().clients().count() >= before);
        }
    }
}

#[test]
fn approval_modes_hold_or_accept_new_orders() {
    use opendc_sim::business::{Approval, ApprovalMode};
    let mut room = selling();
    let world = &mut room.world;
    let manual = Approval {
        mode: ApprovalMode::Manual,
        ..*world.game().business().approval()
    };
    assert_eq!(*world.game().business().approval(), Approval::default());
    world.apply(Command::SetApproval { approval: manual });
    let waiting = |world: &World| {
        world
            .game()
            .business()
            .clients()
            .filter(|c| c.state == ClientState::Requested)
            .count()
    };
    for _ in 0..20 * DAY {
        if waiting(world) > 0 {
            break;
        }
        world.run(1);
    }
    assert!(waiting(world) > 0, "orders wait in manual mode");
    // Back to accepting everything takes the waiting orders on.
    world.apply(Command::SetApproval {
        approval: Approval::default(),
    });
    assert_eq!(waiting(world), 0);
}
