//! Looking after the power gear, cables that fail, diggers, the strictest
//! agreement and balancing phases.

mod common;

use common::*;
use opendc_data::defs::Service;
use opendc_sim::business::Event;
use opendc_sim::plant::{
    DeviceState, End, Every, Fault, Job, Kind, LinkSpec, PanelLoad, SWAP_PAUSE_MINUTES,
    VENDOR_FIX_MINUTES,
};
use opendc_sim::{Command, CommandError as E, Complexity, GameState};

/// Cuts every power line for some minutes.
fn cut(game: &mut GameState, minutes: u64) {
    let now = game.tick();
    game.grid_mut()
        .fail_now(&id("provider/brightwater"), Service::Power, now, minutes);
}

fn run(world: &World, game: &mut GameState, minutes: u64) {
    for _ in 0..minutes {
        game.step(&world.registry);
    }
}

fn all_running(world: &World, game: &GameState, servers: &[u32]) -> bool {
    let flow = game.power_flow(&world.registry);
    servers
        .iter()
        .all(|s| flow.devices[s].state == DeviceState::Running)
}

/// A room on a rack UPS, run by one with some technician level.
fn ups_room(complexity: Complexity) -> Room {
    let mut room = room_using(options("na"), "pdu/na_ups_120v");
    if complexity != Complexity::Engineer {
        room.world.apply(Command::SetComplexity { complexity });
    }
    // A day has to pass before the gear starts to age.
    room.world.run(DAY);
    room
}

/// Runs a copy until the technician has no work left.
fn finish_work(world: &World, game: &mut GameState) -> u64 {
    for minute in 0..10 * DAY {
        if game.plant().jobs().next().is_none() {
            return minute;
        }
        game.step(&world.registry);
    }
    panic!("the work never ended");
}

/// Marks a piece of gear as having a fault nobody knows of.
fn spoil(game: &mut GameState, gear: u32) {
    game.plant_mut().spoil(gear);
}

#[test]
fn a_hidden_fault_in_a_battery_shows_when_it_is_needed() {
    let room = ups_room(Complexity::Engineer);
    let (world, pdu) = (room.world, room.pdu);
    let mut sound = world.game().clone();
    let mut worn = world.game().clone();
    spoil(&mut worn, pdu);
    let full = sound.power_flow(&world.registry).circuits[&pdu];
    // Nothing shows while the power is on.
    run(&world, &mut worn, DAY / 4);
    assert!(!worn.plant().item(pdu).unwrap().care.known);
    assert_eq!(
        worn.power_flow(&world.registry).circuits[&pdu].battery_capacity,
        full.battery_capacity
    );
    let lasts = full.battery_capacity / u64::from(full.watts);
    cut(&mut sound, lasts / 2);
    cut(&mut worn, lasts / 2);
    run(&world, &mut sound, lasts / 2);
    run(&world, &mut worn, lasts / 2);
    assert!(all_running(&world, &sound, &room.servers));
    assert!(!all_running(&world, &worn, &room.servers));
    assert!(worn.plant().item(pdu).unwrap().care.known);
    assert!(worn.business().news().any(|n| n.event == Event::GearFault));
}

#[test]
fn a_load_test_finds_a_fault_and_below_the_technician_level_can_drop_the_load() {
    for (complexity, drops) in [
        (Complexity::Technician, false),
        (Complexity::Engineer, true),
    ] {
        let room = ups_room(complexity);
        let (mut world, pdu) = (room.world, room.pdu);
        let command = Command::OrderUpkeep {
            gear: pdu,
            job: Job::Test,
        };
        world.apply(command.clone());
        assert_eq!(world.refused(command), E::UpkeepWaiting);
        let mut game = world.game().clone();
        spoil(&mut game, pdu);
        let mut dropped = false;
        for _ in 0..DAY {
            game.step(&world.registry);
            dropped |= !all_running(&world, &game, &room.servers);
            if game.plant().item(pdu).unwrap().care.known {
                break;
            }
        }
        assert!(game.plant().item(pdu).unwrap().care.known);
        for _ in 0..3 {
            game.step(&world.registry);
            dropped |= !all_running(&world, &game, &room.servers);
        }
        assert_eq!(dropped, drops, "{complexity:?}");
    }
}

#[test]
fn a_repair_costs_money_and_puts_it_right() {
    let room = ups_room(Complexity::Engineer);
    let (world, pdu) = (room.world, room.pdu);
    let mut game = world.game().clone();
    spoil(&mut game, pdu);
    let command = Command::OrderUpkeep {
        gear: pdu,
        job: Job::Repair,
    };
    let quote = game.quote(&world.registry, &command);
    assert_eq!(quote.error, None);
    assert_eq!(
        quote.cost,
        game.upkeep_cost(&world.registry, pdu, Job::Repair)
    );
    assert!(quote.cost.cents() > 0);
    game.apply(&world.registry, &command).unwrap();
    assert_eq!(game.business().today().upkeep, quote.cost);
    finish_work(&world, &mut game);
    let care = game.plant().item(pdu).unwrap().care;
    assert!(!care.faulty && !care.known);
}

#[test]
fn servicing_comes_round_on_its_schedule_and_can_be_switched_off() {
    let room = ups_room(Complexity::Engineer);
    let (mut world, pdu) = (room.world, room.pdu);
    world.apply(Command::SetUpkeep {
        gear: pdu,
        every: Every::Monthly,
    });
    let mut game = world.game().clone();
    let first = game.plant().item(pdu).unwrap().care.serviced.unwrap();
    run(&world, &mut game, 32 * DAY);
    let next = game.plant().item(pdu).unwrap().care.serviced.unwrap();
    assert!(next > first + 29 * DAY, "{first} {next}");
    assert!(
        !game
            .plant()
            .upkeep_overdue(&world.registry, pdu, game.tick())
    );
    world.apply(Command::SetUpkeep {
        gear: pdu,
        every: Every::Off,
    });
    let mut game = world.game().clone();
    run(&world, &mut game, 120 * DAY);
    assert_eq!(game.plant().item(pdu).unwrap().care.serviced, Some(first));
}

#[test]
fn a_service_contract_costs_a_fee_and_sends_a_vendor() {
    let room = ups_room(Complexity::Engineer);
    let (mut world, pdu) = (room.world, room.pdu);
    assert_eq!(world.game().contract_fees(&world.registry).cents(), 0);
    world.apply(Command::SetServiceContract {
        gear: pdu,
        on: true,
    });
    let fee = world.game().contract_fees(&world.registry);
    assert!(fee.cents() > 0);
    let mut game = world.game().clone();
    spoil(&mut game, pdu);
    // The vendor comes once it is known of, which the test sees to.
    game.apply(
        &world.registry,
        &Command::OrderUpkeep {
            gear: pdu,
            job: Job::Test,
        },
    )
    .unwrap();
    finish_work(&world, &mut game);
    run(&world, &mut game, VENDOR_FIX_MINUTES + 2);
    assert!(!game.plant().item(pdu).unwrap().care.faulty);
    assert!(
        game.business()
            .news()
            .any(|n| n.event == Event::VendorFixed)
    );
    assert!(game.plant().jobs().next().is_none());
    run(&world, &mut game, 2 * DAY);
    let paid: i64 = game.history().map(|d| d.ledger.upkeep.cents()).sum();
    assert!(paid > 0, "{paid}");
}

#[test]
fn the_technician_level_services_and_repairs_by_itself() {
    let room = ups_room(Complexity::Technician);
    let (world, pdu) = (room.world, room.pdu);
    let mut game = world.game().clone();
    spoil(&mut game, pdu);
    game.plant_mut().reveal_for_test(pdu);
    run(&world, &mut game, DAY);
    assert!(!game.plant().item(pdu).unwrap().care.faulty);
}

#[test]
fn a_failed_network_cable_takes_its_link_with_it_until_replaced() {
    let room = room("na");
    let (mut world, servers) = (room.world, room.servers);
    let server = servers[0];
    let cable = world
        .game()
        .plant()
        .links()
        .find(|(_, l)| matches!(l.a, End::Net { gear, .. } if gear == server))
        .map(|(n, _)| n)
        .unwrap();
    let mut game = world.game().clone();
    let now = game.tick();
    game.plant_mut().break_cable(cable, false, now);
    let flow = game.power_flow(&world.registry);
    assert!(!game.network(&world.registry).online.contains_key(&server));
    let why = game
        .plant()
        .why_offline(&world.registry, game.campus(), &flow, server);
    assert_eq!(why.fault, Fault::DeadCable);
    game.apply(&world.registry, &Command::ReplaceCable { link: cable })
        .unwrap();
    assert!(game.plant().replacing_cable(cable));
    finish_work(&world, &mut game);
    assert!(game.network(&world.registry).online.contains_key(&server));
    assert_eq!(game.plant().failed_cables().count(), 0);
    // A good one can be changed too, which cuts it briefly.
    world.apply_any(Command::ReplaceCable { link: cable });
    let mut cut_for = 0;
    for _ in 0..10 * DAY {
        world.run(1);
        let down = !world
            .game()
            .network(&world.registry)
            .online
            .contains_key(&server);
        cut_for += u64::from(down);
        if world.game().plant().jobs().next().is_none() && !down {
            break;
        }
    }
    assert!(
        (1..=u64::from(SWAP_PAUSE_MINUTES)).contains(&cut_for),
        "{cut_for}"
    );
}

#[test]
fn a_flapping_link_comes_and_goes() {
    let room = room("na");
    let world = room.world;
    let server = room.servers[0];
    let mut game = world.game().clone();
    let cable = game
        .plant()
        .links()
        .find(|(_, l)| matches!(l.a, End::Net { gear, .. } if gear == server))
        .map(|(n, _)| n)
        .unwrap();
    let now = game.tick();
    game.plant_mut().break_cable(cable, true, now);
    let mut up = 0;
    for _ in 0..60 {
        game.step(&world.registry);
        up += u32::from(game.network(&world.registry).online.contains_key(&server));
    }
    assert!((40..60).contains(&up), "{up}");
}

#[test]
fn a_test_tells_a_bad_cable_from_a_good_one() {
    let room = room("na");
    let world = room.world;
    let mut game = world.game().clone();
    let cables: Vec<u32> = game.plant().links().map(|(n, _)| n).take(2).collect();
    let now = game.tick();
    game.plant_mut().break_cable(cables[0], false, now);
    for &link in &cables {
        game.apply(&world.registry, &Command::TestCable { link })
            .unwrap();
    }
    finish_work(&world, &mut game);
    let good = |link| game.plant().link(link).unwrap().checked.unwrap().good;
    assert!(!good(cables[0]) && good(cables[1]));
}

#[test]
fn the_technician_level_replaces_failed_cables_by_itself() {
    let mut room = room("na");
    room.world.apply(Command::SetComplexity {
        complexity: Complexity::Technician,
    });
    let world = room.world;
    let mut game = world.game().clone();
    let cable = game.plant().links().map(|(n, _)| n).next().unwrap();
    let now = game.tick();
    game.plant_mut().break_cable(cable, false, now);
    run(&world, &mut game, 5 * DAY);
    assert_eq!(game.plant().failed_cables().count(), 0);
}

#[test]
fn a_failed_feeder_leaves_its_input_dead() {
    let room = room("na");
    let (mut world, panel) = (room.world, room.panel);
    world.connect(vec![LinkSpec::new(
        End::Utility { hookup: 1 },
        End::PowerIn {
            gear: panel,
            input: 0,
        },
        id("cable/feeder"),
    )]);
    world.settle();
    let mut game = world.game().clone();
    let feeder = game
        .plant()
        .links()
        .find(|(_, l)| matches!(l.a, End::Utility { .. }))
        .map(|(n, _)| n)
        .unwrap();
    let now = game.tick();
    game.plant_mut().break_cable(feeder, false, now);
    assert!(!game.power_flow(&world.registry).panels[0].live);
}

#[test]
fn a_digger_cuts_one_line_and_it_comes_back() {
    let room = room("na");
    let world = room.world;
    let mut game = world.game().clone();
    let power = game
        .campus()
        .hookups()
        .find(|(_, h)| h.service() == Service::Power)
        .map(|(n, _)| n)
        .unwrap();
    let now = game.tick();
    game.grid_mut().cut_now(power, now + 1, 30);
    run(&world, &mut game, 2);
    assert!(game.grid().is_cut(power) && game.campus().line_down(power));
    assert!(game.business().news().any(|n| n.event == Event::LineCut));
    run(&world, &mut game, 40);
    assert!(!game.grid().is_cut(power) && !game.campus().line_down(power));
}

/// The circuit of a room: its cable and pole space.
fn circuit(game: &GameState) -> (u32, u8) {
    game.plant()
        .links()
        .find_map(|(n, l)| match l.a {
            End::Breaker { slot, .. } => Some((n, slot)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_circuit_can_be_moved_to_another_place_with_a_short_break() {
    let room = room("na");
    let (mut world, panel) = (room.world, room.panel);
    let (link, slot) = circuit(world.game());
    assert_eq!(
        world.refused(Command::MoveCircuit { link, slot }),
        E::NothingToDo
    );
    assert_eq!(
        world.refused(Command::MoveCircuit { link, slot: 200 }),
        E::NoSlot
    );
    let to = slot + 7;
    world.apply(Command::MoveCircuit { link, slot: to });
    assert_eq!(circuit(world.game()), (link, to));
    assert!(!all_running(&world, world.game(), &room.servers));
    world.run(DAY);
    assert!(all_running(&world, world.game(), &room.servers));
    // The phase it now draws on is the place's.
    let flow = world.game().power_flow(&world.registry);
    let phases = flow.panel(panel).unwrap().phase_ma;
    assert!(phases[usize::from(to % 3)] > 0);
    assert!(flow.panel(panel).unwrap().imbalance_percent() > 100);
}

#[test]
fn new_breakers_go_where_the_phases_are_lightest() {
    let room = room("na");
    let (world, panel) = (room.world, room.panel);
    let (_, slot) = circuit(world.game());
    let next = world
        .game()
        .plant()
        .balanced_slot(&world.registry, panel, 1)
        .unwrap();
    assert_ne!(next % 3, slot % 3);
    let strips = world
        .game()
        .plant()
        .gear()
        .filter(|(_, g)| matches!(g.kind, Kind::Panel(_)))
        .count();
    assert_eq!(strips, 1);
}

#[test]
fn the_strictest_agreement_is_for_those_with_a_name() {
    let registry = registry();
    let critical = &registry.sla[&id("sla/critical")].spec;
    assert_eq!(critical.uptime_bp, 9999);
    assert!(critical.min_reputation >= 500);
    for (tier, sla) in &registry.sla {
        if *tier != id("sla/critical") {
            assert_eq!(sla.spec.min_reputation, 0, "{tier}");
        }
    }
}

#[test]
fn only_a_loaded_and_lopsided_panel_is_badly_unbalanced() {
    let panel = |phase_ma| PanelLoad {
        panel: 1,
        live: true,
        watts: 0,
        phase_ma,
        rating_ma: 100_000,
    };
    assert!(!panel([50_000, 48_000, 52_000]).unbalanced());
    assert!(panel([60_000, 30_000, 30_000]).unbalanced());
    // Too little drawn for it to matter.
    assert!(!panel([20_000, 0, 0]).unbalanced());
    assert_eq!(panel([60_000, 30_000, 30_000]).imbalance_percent(), 50);
}
