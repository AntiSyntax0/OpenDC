//! Difficulties, and the technician and expert levels of complexity.

mod common;

use common::*;
use opendc_data::defs::SlotKind;
use opendc_sim::plant::{DeviceState, End, Facing, LinkSpec, Place, Placement};
use opendc_sim::server::{Design, complete, report, risks};
use opendc_sim::{Command, CommandError as E, Complexity, Difficulty, Money, NewGame};

fn with(difficulty: Difficulty, complexity: Complexity) -> NewGame {
    NewGame {
        failure_percent: difficulty.failure_percent(),
        late_percent: difficulty.late_percent(),
        terms: difficulty.terms(),
        complexity,
        levels: None,
        ..options("na")
    }
}

fn switch_price(world: &World) -> Money {
    world
        .game()
        .quote(
            &world.registry,
            &Command::OrderParts {
                part: id("switch/gig_24"),
                length_m: 0,
                count: 1,
            },
        )
        .cost
}

#[test]
fn difficulty_changes_what_parts_cost_and_clients_think_things_are_worth() {
    let [easy, normal, hard] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard]
        .map(|d| World::with(with(d, Complexity::Engineer)));
    let list = switch_price(&normal);
    assert_eq!(switch_price(&easy).cents(), list.cents() * 85 / 100);
    assert_eq!(switch_price(&hard).cents(), list.cents() * 115 / 100);
    let worth = |w: &World| {
        w.game()
            .business()
            .market_worth(Money::from_units(100))
            .cents()
    };
    assert_eq!(
        [worth(&easy), worth(&normal), worth(&hard)],
        [11_500, 10_000, 8_700]
    );
    assert_eq!(hard.game().difficulty(), Difficulty::Hard);
    assert_eq!(hard.game().business().failure_percent(), 200);
}

#[test]
fn a_sandbox_can_make_everything_affordable_and_unlocked() {
    let mut world = World::with(with(Difficulty::Sandbox, Complexity::Engineer));
    let cash = world.game().company().cash;
    let command = Command::OrderParts {
        part: id("rack/open_42"),
        length_m: 0,
        count: 1,
    };
    assert!(world.game().company().unlimited);
    assert_eq!(world.game().business().unlock_reputation(), u32::MAX);
    // More than there is in the bank, again and again.
    let costs = world.game().quote(&world.registry, &command).cost;
    world.apply(command);
    assert_eq!(world.game().company().cash, cash.minus(costs));
}

#[test]
fn a_technician_cables_what_is_mounted() {
    let mut world = World::with(with(Difficulty::Normal, Complexity::Technician));
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 30), (27, 31)],
        kind: id("shelving/steel"),
    });
    world.lay("power_overhead", &run_of(PANEL, RACK_A));
    let uplink = world
        .game()
        .campus()
        .hookups()
        .find(|(h, _)| world.game().campus().handoff(&world.registry, *h).is_some())
        .map(|(h, _)| h)
        .unwrap();
    let inside = world.game().campus().indoor_end(uplink).unwrap();
    world.lay("data_overhead", &run_of(inside, RACK_A));
    world.run(DAY);
    for part in [
        "rack/open_42",
        "panel/na_100",
        "pdu/na_120v_20a",
        "switch/gig_24",
        "switch/wren_r4",
    ] {
        world.part(part, 1);
    }
    world.apply(Command::OrderServers {
        name: "Web".into(),
        design: web(&world.registry),
        count: 2,
    });
    world.settle();
    let rack = world.all("rack/open_42")[0];
    let panel = world.all("panel/na_100")[0];
    let pdu = world.all("pdu/na_120v_20a")[0];
    let switch = world.all("switch/gig_24")[0];
    let router = world.all("switch/wren_r4")[0];
    let servers = world.servers();
    world
        .session
        .issue(
            &world.registry,
            Command::Install {
                items: vec![Placement {
                    gear: rack,
                    place: Place::Floor {
                        tile: RACK_A,
                        facing: Facing::PosY,
                    },
                }],
            },
        )
        .unwrap();
    // The panel goes up last, and the strip waits for it.
    let items = world.game().plant().plan_mount(
        &world.registry,
        world.game().campus(),
        rack,
        &[servers[0], servers[1], switch, router, pdu],
        &[],
    );
    world
        .session
        .issue(&world.registry, Command::Install { items })
        .unwrap();
    world
        .session
        .issue(
            &world.registry,
            Command::Install {
                items: vec![Placement {
                    gear: panel,
                    place: Place::Wall {
                        tile: PANEL,
                        side: Facing::NegY,
                    },
                }],
            },
        )
        .unwrap();
    world.run(DAY);
    world.settle();
    let flow = world.game().power_flow(&world.registry);
    assert!(flow.circuits[&pdu].live, "{flow:?}");
    let network = world.game().network(&world.registry);
    for &server in &servers {
        assert!(flow.running(server));
        assert_eq!(flow.devices[&server].live_inlets, 2);
        assert!(network.online.contains_key(&server), "{network:?}");
    }
    assert!(world.game().plant().link_at(End::Input { pdu }).is_some());
    // The router is on the line and the switch hangs off it.
    assert_eq!(network.toward[&router].1, None);
    assert_eq!(network.toward[&switch].1, Some(router));
}

#[test]
fn a_technician_gets_chores_done_for_nothing() {
    let world = World::with(with(Difficulty::Normal, Complexity::Technician));
    let (kind, _) = world
        .registry
        .ticket
        .iter()
        .find(|(_, t)| t.spec.automate_fee.is_some())
        .unwrap();
    let business = world.game().business();
    assert!(business.is_automated(&world.registry, kind));
    assert!(!business.bought_automation(kind));
}

#[test]
fn the_expert_level_has_no_tools_and_waits_for_them_to_go() {
    let mut room = room("na");
    let (kind, _) = room
        .world
        .registry
        .ticket
        .iter()
        .find(|(_, t)| t.spec.automate_fee.is_some())
        .map(|(id, t)| (id.clone(), t))
        .unwrap();
    let world = &mut room.world;
    let tools = |on| Command::SetAutomation {
        kind: kind.clone(),
        on,
    };
    let to = |complexity| Command::SetComplexity { complexity };
    world.apply(tools(true));
    assert_eq!(world.refused(to(Complexity::Expert)), E::ExpertAutomation);
    world.apply(tools(false));
    world.apply(to(Complexity::Expert));
    assert_eq!(world.game().levels().overall(), Some(Complexity::Expert));
    assert_eq!(world.refused(tools(true)), E::ExpertByHand);
    assert_eq!(world.refused(to(Complexity::Expert)), E::NothingToDo);
    world.apply(to(Complexity::Engineer));
}

#[test]
fn the_design_helper_finishes_a_bare_board_without_risks() {
    let world = World::new("na");
    let date = world.game().date();
    for (name, entry) in &world.registry.server_design {
        let bare = Design::new(entry.spec.chassis.clone(), entry.spec.board.clone());
        let design = complete(&world.registry, &bare, date, 1000)
            .unwrap_or_else(|| panic!("no way to finish {name}"));
        let report = report(&world.registry, &design);
        assert!(report.complete(), "{name}: {report:?}");
        assert_eq!(risks(&world.registry, &design).count(), 0, "{name}");
    }
}

#[test]
fn an_expert_cannot_order_a_risky_server() {
    let mut world = World::with(with(Difficulty::Sandbox, Complexity::Expert));
    // Take one stick of memory from a ready-made design, so that a processor
    // is left with uneven channels.
    let preset = &world.registry.server_design[&id("server_design/compute")].spec;
    let base = Design::from_preset(&world.registry, preset).unwrap();
    let risky = base
        .parts()
        .iter()
        .filter(|f| f.slot.kind == SlotKind::Memory)
        .find_map(|fit| {
            let mut design = base.clone();
            design.remove(fit.slot);
            (report(&world.registry, &design).complete()
                && risks(&world.registry, &design).count() > 0)
                .then_some(design)
        })
        .expect("a missing module is a risk");
    let order = Command::OrderServers {
        name: "Hot".into(),
        design: risky,
        count: 1,
    };
    assert_eq!(world.refused(order.clone()), E::RiskyDesign);
    world.apply(Command::SetComplexity {
        complexity: Complexity::Engineer,
    });
    world.apply(order);
}

/// Four two-processor servers flat out are too much for a 15 A breaker at
/// 120 V.
#[test]
fn a_technicians_breaker_comes_back_with_something_switched_off() {
    let mut world = World::with(NewGame {
        complexity: Complexity::Technician,
        levels: None,
        ..with(Difficulty::Sandbox, Complexity::Technician)
    });
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 30), (27, 31)],
        kind: id("shelving/steel"),
    });
    world.lay("power_overhead", &run_of(PANEL, RACK_A));
    world.run(DAY);
    for part in ["rack/open_42", "panel/na_100", "pdu/na_120v_20a"] {
        world.part(part, 1);
    }
    let preset = &world.registry.server_design[&id("server_design/compute")].spec;
    let design = Design::from_preset(&world.registry, preset).unwrap();
    world.apply(Command::OrderServers {
        name: "Node".into(),
        design,
        count: 4,
    });
    world.settle();
    let rack = world.all("rack/open_42")[0];
    let panel = world.all("panel/na_100")[0];
    let pdu = world.all("pdu/na_120v_20a")[0];
    let servers = world.servers();
    let issue = |world: &mut World, command| {
        world.session.issue(&world.registry, command).unwrap();
    };
    for (gear, place) in [
        (
            rack,
            Place::Floor {
                tile: RACK_A,
                facing: Facing::PosY,
            },
        ),
        (
            panel,
            Place::Wall {
                tile: PANEL,
                side: Facing::NegY,
            },
        ),
    ] {
        let items = vec![Placement { gear, place }];
        issue(&mut world, Command::Install { items });
    }
    let mut gear = servers.clone();
    gear.push(pdu);
    let items =
        world
            .game()
            .plant()
            .plan_mount(&world.registry, world.game().campus(), rack, &gear, &[]);
    issue(&mut world, Command::Install { items });
    world.run(DAY);
    world.settle();
    let (feed, link) = world.game().plant().link_at(End::Input { pdu }).unwrap();
    // The largest breaker the strip may have is chosen, so fit a smaller one.
    let (a, b, cable) = (link.a, link.b, link.cable.clone());
    issue(&mut world, Command::Disconnect { links: vec![feed] });
    let mut spec = LinkSpec::new(a, b, cable);
    spec.breaker = Some(id("breaker/na_15a_1p"));
    issue(&mut world, Command::Connect { links: vec![spec] });
    world.run(DAY);
    world.settle();
    issue(
        &mut world,
        Command::SetLoadTest {
            gear: rack,
            on: true,
        },
    );
    world.run(DAY);
    let shed = |world: &World| {
        servers
            .iter()
            .filter(|&&s| world.game().plant().item(s).unwrap().shed)
            .count()
    };
    let flow = world.game().power_flow(&world.registry);
    let running = servers.iter().filter(|&&s| flow.running(s)).count();
    assert!(flow.circuits[&pdu].live, "{flow:?}");
    assert!(shed(&world) >= 1 && running >= 1, "{flow:?}");
    assert_eq!(shed(&world) + running, 4);
    assert!(
        servers
            .iter()
            .any(|s| flow.devices[s].state == DeviceState::Shed)
    );
    // Leaving the level switches everything back on.
    issue(
        &mut world,
        Command::SetComplexity {
            complexity: Complexity::Engineer,
        },
    );
    assert_eq!(shed(&world), 0);
}
