//! Management controllers, servers that hang, parts that die and what it
//! takes to change them.

mod common;

use common::*;
use opendc_sim::business::{Event, Lost};
use opendc_sim::plant::{
    Component, DUST_LIMIT, End, LinkSpec, MEMORY_ERRORS, SAG_ERRORS, Task, management_port,
};
use opendc_sim::{Command, Complexity, GameState, NewGame};

/// The shared room with servers whose boards have a controller on a port of
/// its own.
fn managed_room(options: NewGame) -> Room {
    room_serving(options, "pdu/na_120v_20a", "compute")
}

/// A game in which servers hang and parts die within weeks.
fn unlucky() -> NewGame {
    NewGame {
        failure_percent: 20_000,
        ..options("na")
    }
}

fn controller(world: &World, server: u32) -> End {
    let gear = world.game().plant().item(server).unwrap();
    End::Net {
        gear: server,
        port: management_port(&world.registry, &gear.kind).unwrap(),
    }
}

/// Cables a server's management controller to a free port of the switch.
fn cable_controller(room: &mut Room, server: u32, switch_port: u16) {
    let from = controller(&room.world, server);
    let to = End::Net {
        gear: room.switch,
        port: switch_port,
    };
    let spec = LinkSpec::new(from, to, id("cable/cat6"));
    room.world.connect(vec![spec]);
    room.world.settle();
    room.world.run(20);
}

fn online(world: &World, gear: u32) -> bool {
    let plant = world.game().plant();
    let power = plant.power_flow(&world.registry, world.game().campus());
    plant
        .network(&world.registry, world.game().campus(), &power)
        .online
        .contains_key(&gear)
}

fn managed(game: &GameState, gear: u32) -> bool {
    game.plant().item(gear).unwrap().health.managed
}

/// Puts a server in a pool, which is where it can hang.
fn pooled(room: &mut Room, server: u32) {
    room.world.apply(Command::CreatePool {
        name: "Virtual".into(),
        system: id("os/trestle"),
    });
    let pool = room.world.game().business().pools().last().unwrap().number;
    room.world.apply(Command::AssignServer {
        gear: server,
        pool: Some(pool),
    });
}

fn told(world: &World, server: u32, event: Event) -> bool {
    let name = &world.game().plant().item(server).unwrap().name;
    let news = world.game().business().news();
    news.into_iter()
        .any(|n| n.event == event && &n.client == name)
}

/// Runs a few minutes at a time until something is so.
fn until(world: &mut World, days: u64, done: impl Fn(&World) -> bool) -> bool {
    for _ in 0..days * DAY / 5 {
        if done(world) {
            return true;
        }
        world.run(5);
    }
    done(world)
}

#[test]
fn a_cable_to_a_switch_reaches_the_controller_and_carries_nothing_else() {
    let mut room = managed_room(options("na"));
    let server = room.servers[0];
    room.world.run(20);
    assert!(!managed(room.world.game(), server));
    cable_controller(&mut room, server, 5);
    assert!(managed(room.world.game(), server));
    assert!(!managed(room.world.game(), room.servers[1]));
    let plant = room.world.game().plant();
    let own = plant.management_only(&room.world.registry, controller(&room.world, server));
    // Without its other cable a server with a port for its controller alone is
    // offline, and its controller still answers.
    let data = plant
        .link_at(End::Net {
            gear: server,
            port: 0,
        })
        .map(|(n, _)| n)
        .unwrap();
    assert!(own, "this board has a port of its own");
    room.world.apply(Command::Disconnect { links: vec![data] });
    room.world.run(20);
    assert!(!online(&room.world, server));
    assert!(managed(room.world.game(), server));
}

#[test]
fn the_technician_level_cables_controllers_by_itself() {
    let mut room = managed_room(options("na"));
    // The cables cost money, as they do for anyone.
    room.world.apply_any(Command::SetComplexity {
        complexity: Complexity::Technician,
    });
    room.world.settle();
    room.world.run(20);
    for &server in &room.servers.clone() {
        let end = controller(&room.world, server);
        assert!(room.world.game().plant().link_at(end).is_some());
        assert!(managed(room.world.game(), server));
        assert!(online(&room.world, server));
    }
}

#[test]
fn a_hung_server_waits_for_the_technician() {
    let mut room = managed_room(unlucky());
    let server = room.servers[0];
    pooled(&mut room, server);
    let hung = |w: &World| w.game().plant().item(server).unwrap().health.hung;
    assert!(until(&mut room.world, 100, hung));
    assert!(told(&room.world, server, Event::ServerHung));
    assert!(!online(&room.world, server));
    let waiting = room.world.game().plant().jobs().next().unwrap();
    assert_eq!(waiting.tasks[0].0, Task::Restart(server));
    assert!(until(&mut room.world, 3, |w| !hung(w)));
}

#[test]
fn a_controller_restarts_a_hung_server_at_once() {
    let mut room = managed_room(unlucky());
    let server = room.servers[0];
    cable_controller(&mut room, server, 5);
    pooled(&mut room, server);
    let restarted = |w: &World| told(w, server, Event::RemoteRestart);
    assert!(until(&mut room.world, 100, |w| {
        assert!(!w.game().plant().item(server).unwrap().health.hung);
        restarted(w)
    }));
}

#[test]
fn a_dead_supply_is_found_in_the_morning_and_changed_from_the_spares() {
    let mut room = managed_room(unlucky());
    let server = room.servers[0];
    let health = move |w: &World| w.game().plant().item(server).unwrap().health;
    assert!(until(&mut room.world, 300, |w| health(w).dead_psus != 0));
    // One supply carries it.
    let dead = health(&room.world).dead_psus;
    if dead.count_ones() == 1 {
        assert!(online(&room.world, server));
    }
    assert!(until(&mut room.world, 2, |w| health(w).unseen_psus == 0));
    assert!(told(&room.world, server, Event::SupplyFailed));
    // At this level nothing orders a spare by itself.
    let socket = dead.trailing_zeros() as u8;
    let gear = room.world.game().plant().item(server).unwrap();
    let psu =
        opendc_sim::plant::psus_of(&room.world.registry, &gear.kind)[usize::from(socket)].clone();
    room.world.apply(Command::OrderParts {
        part: psu,
        length_m: 0,
        count: 4,
    });
    assert!(until(&mut room.world, 30, |w| !health(w).psu_dead(socket)));
    assert!(told(&room.world, server, Event::PartReplaced));
}

#[test]
fn a_controller_gives_notice_before_a_part_dies() {
    let mut room = managed_room(unlucky());
    let server = room.servers[0];
    cable_controller(&mut room, server, 5);
    let health = move |w: &World| w.game().plant().item(server).unwrap().health;
    assert!(until(&mut room.world, 300, |w| health(w).failing.is_some()));
    let failing = health(&room.world).failing.unwrap();
    assert!(failing.days_left >= 3);
    assert!(!health(&room.world).dead(failing.part));
    let event = if matches!(failing.part, Component::Psu(_)) {
        Event::SupplyFailing
    } else {
        Event::FanFailing
    };
    assert!(told(&room.world, server, event));
    // A fan comes out of the technician's box, so it is changed in time.
    if failing.part == Component::Fan {
        assert!(until(&mut room.world, 3, |w| {
            assert!(!health(w).dead_fan);
            health(w).failing.is_none()
        }));
    }
}

#[test]
fn what_a_case_cannot_swap_live_takes_the_server_down() {
    let room = managed_room(options("na"));
    let (plant, registry) = (room.world.game().plant(), &room.world.registry);
    let server = room.servers[0];
    // This server's case lets everything be changed while it runs.
    for part in [None, Some(Component::Psu(0)), Some(Component::Fan)] {
        assert!(plant.changes_live(registry, server, part), "{part:?}");
    }
    let cheap = &registry.chassis[&id("chassis/q104")].spec.item;
    assert!(cheap.hot_swap_drives && !cheap.hot_swap_psus && !cheap.hot_swap_fans);
    let tower = &registry.chassis[&id("chassis/q408")].spec.item;
    assert!(!tower.hot_swap_drives && !tower.hot_swap_psus && !tower.hot_swap_fans);
}

#[test]
fn every_board_with_a_shared_controller_has_a_second_port() {
    let registry = registry();
    for (id, board) in &registry.motherboard {
        let board = &board.spec.item;
        if board.management == Some(opendc_data::defs::Management::Shared) {
            let ports: u8 = board.onboard_nics.iter().map(|n| n.count).sum();
            assert!(ports > 1, "{id}");
        }
    }
}

#[test]
fn a_shared_controller_answers_on_the_second_port() {
    let mut room = room_serving(options("na"), "pdu/na_120v_20a", "used_host");
    let server = room.servers[0];
    let end = controller(&room.world, server);
    assert_eq!(
        end,
        End::Net {
            gear: server,
            port: 1
        }
    );
    assert!(
        !room
            .world
            .game()
            .plant()
            .management_only(&room.world.registry, end)
    );
    cable_controller(&mut room, server, 5);
    assert!(managed(room.world.game(), server));
    assert!(online(&room.world, server));
}

#[test]
fn a_board_without_a_controller_has_nothing_to_cable() {
    let room = room("na");
    let gear = room.world.game().plant().item(room.servers[0]).unwrap();
    assert_eq!(management_port(&room.world.registry, &gear.kind), None);
}

/// Two servers sold whole, to shoppers who come thick and fast and ask much.
/// `insisting` is how many in a hundred insist on a management controller.
fn renting(insisting: u8, cabled: bool) -> Room {
    let mut room = managed_room(options("na"));
    if cabled {
        for (i, server) in room.servers.clone().into_iter().enumerate() {
            cable_controller(&mut room, server, 5 + i as u16);
        }
    }
    for entry in room.world.registry.segment.values_mut() {
        let segment = &mut entry.spec;
        segment.min_reputation = 0;
        segment.tickets_milli = 200_000;
        for want in &mut segment.wants {
            want.leads_milli *= 40;
            want.management_percent = insisting;
        }
    }
    let world = &mut room.world;
    world.apply(Command::CreatePool {
        name: "Whole".into(),
        system: id("os/bare_handover"),
    });
    let pool = world.game().business().pools()[0].number;
    for server in room.servers.clone() {
        world.apply(Command::AssignServer {
            gear: server,
            pool: Some(pool),
        });
    }
    for name in ["dedicated_starter", "dedicated_pro"] {
        let template = id(&format!("plan_template/{name}"));
        let mut terms =
            opendc_sim::business::terms_from_template(&world.registry, &template).unwrap();
        terms.pool = Some(pool);
        world.apply(Command::SavePlan {
            number: None,
            terms: Box::new(terms),
            keep_old_prices: false,
        });
    }
    room
}

#[test]
fn those_who_insist_on_a_controller_only_take_servers_that_have_one_cabled() {
    let mut room = renting(100, false);
    assert!(until(&mut room.world, 90, |w| {
        let business = w.game().business();
        assert_eq!(business.clients().count(), 0);
        business.lost().any(|(why, _)| why == Lost::NoManagement)
    }));
    let mut room = renting(100, true);
    assert!(until(&mut room.world, 90, |w| {
        w.game().business().clients().count() > 0
    }));
    let business = room.world.game().business();
    assert!(business.clients().all(|c| c.terms.needs_management));
}

#[test]
fn console_work_is_done_from_the_desk_only_through_a_controller() {
    for cabled in [false, true] {
        let mut room = renting(0, cabled);
        // The first request that needs the console.
        let console = |w: &World| {
            w.game()
                .business()
                .tickets()
                .iter()
                .find(|t| w.registry.ticket[&t.kind].spec.console)
                .map(|t| t.hands_on)
        };
        assert!(until(&mut room.world, 120, |w| console(w).is_some()));
        assert_eq!(console(&room.world), Some(!cabled), "cabled: {cabled}");
    }
}

#[test]
fn dust_builds_up_and_is_cleaned_out_by_the_technician() {
    let mut room = managed_room(unlucky());
    let server = room.servers[0];
    cable_controller(&mut room, server, 5);
    let dust = move |w: &World| w.game().plant().item(server).unwrap().health.dust;
    let before = dust(&room.world);
    assert!(until(&mut room.world, 90, |w| dust(w) >= DUST_LIMIT));
    assert!(dust(&room.world) > before);
    assert!(told(&room.world, server, Event::Dusty));
    let wanting = |w: &World| {
        w.game()
            .plant()
            .item(server)
            .unwrap()
            .health
            .wanting()
            .any(|p| p == Component::Dust)
    };
    assert!(wanting(&room.world));
    // The technician comes and cleans it out, which costs nothing but time.
    assert!(until(&mut room.world, 5, |w| dust(w) < DUST_LIMIT / 2));
    assert!(!wanting(&room.world) || dust(&room.world) >= DUST_LIMIT);
}

/// Errors that start in a server with a controller on the network are known at
/// once, and the technician changes the part, which is paid for.
fn errors_are_changed(bit: u8, part: Component) {
    let mut room = managed_room(unlucky());
    let server = room.servers[0];
    cable_controller(&mut room, server, 5);
    pooled(&mut room, server);
    let managed = |w: &World| w.game().plant().item(server).unwrap().health.managed;
    assert!(until(&mut room.world, 5, managed));
    let mut game = room.world.game().clone();
    game.plant_mut().give_errors(server, bit);
    assert!(game.plant().item(server).unwrap().health.known_dead(part));
    let cash = game.company().cash;
    let registry = &room.world.registry;
    for _ in 0..10 * DAY {
        game.step(registry);
        if game.plant().item(server).unwrap().health.errors & bit == 0 {
            break;
        }
    }
    assert_eq!(game.plant().item(server).unwrap().health.errors & bit, 0);
    assert!(game.company().cash < cash);
}

#[test]
fn memory_errors_are_found_and_the_memory_is_changed() {
    errors_are_changed(MEMORY_ERRORS, Component::Memory);
}

#[test]
fn a_sagging_supply_is_found_and_changed() {
    errors_are_changed(SAG_ERRORS, Component::Sag);
}
