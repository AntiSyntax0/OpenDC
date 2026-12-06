//! Cabling many things at once, and A and B feeds.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use opendc_sim::plant::{
    BulkPlan, BulkRequest, CableChange, Choice, DeviceState, End, Facing, LinkSpec, Need, Place,
};
use opendc_sim::{Command, CommandError as E, GameState};

/// The usual room with a second panel and a second power strip, which has no
/// circuit yet.
struct Sides {
    room: Room,
    panel_b: u32,
    pdu_b: u32,
}

fn sides() -> Sides {
    let mut room = room("na");
    room.world.part("panel/na_100", 1);
    room.world.part("pdu/na_120v_20a", 1);
    room.world.settle();
    let panel_b = room.world.all("panel/na_100")[1];
    let pdu_b = room.world.all("pdu/na_120v_20a")[1];
    room.world
        .lay("power_overhead", &run_of((22, 29), (22, 30)));
    room.world.place(
        panel_b,
        Place::Wall {
            tile: (22, 29),
            side: Facing::NegY,
        },
    );
    let items = room.world.game().plant().plan_mount(
        &room.world.registry,
        room.world.game().campus(),
        room.rack,
        &[pdu_b],
        &[],
    );
    room.world.apply(Command::Install { items });
    room.world.settle();
    Sides {
        room,
        panel_b,
        pdu_b,
    }
}

/// Pulls every power cord in the room.
fn unplug_cords(world: &mut World) {
    let cords: Vec<u32> = world
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.b, End::Inlet { .. }))
        .map(|(id, _)| id)
        .collect();
    world.apply(Command::Disconnect { links: cords });
}

fn everything(room: &Room, extra: &[u32]) -> BulkRequest {
    let mut gear: BTreeSet<u32> = room
        .world
        .game()
        .plant()
        .mounted(room.rack)
        .map(|g| g.0)
        .collect();
    gear.extend(extra);
    BulkRequest {
        gear,
        power: true,
        network: true,
        ..BulkRequest::default()
    }
}

fn plan(
    world: &World,
    request: &BulkRequest,
    choices: &BTreeMap<Need, Choice>,
    suggest: bool,
) -> BulkPlan {
    let game = world.game();
    game.plant().plan_bulk(
        &world.registry,
        game.campus(),
        game.date(),
        request,
        choices,
        suggest,
    )
}

/// The panel that a power socket draws from.
fn panel_behind(game: &GameState, gear: u32, inlet: u8) -> u32 {
    let plant = game.plant();
    let (_, cord) = plant.link_at(End::Inlet { gear, inlet }).unwrap();
    let pdu = cord.a.gear().unwrap();
    let (_, feed) = plant.link_at(End::Input { pdu }).unwrap();
    feed.a.gear().unwrap()
}

/// Cables the whole rack as suggested.
fn cabled_on_two_sides() -> Sides {
    let mut sides = sides();
    unplug_cords(&mut sides.room.world);
    let request = everything(&sides.room, &[]);
    let found = plan(&sides.room.world, &request, &BTreeMap::new(), true);
    assert!(found.rows.iter().all(|r| r.cable.is_some()), "{found:?}");
    sides.room.world.connect(found.specs());
    sides.room.world.settle();
    sides
}

#[test]
fn the_suggestion_puts_two_supplies_on_two_sides_and_shares_the_load() {
    let sides = cabled_on_two_sides();
    let world = &sides.room.world;
    for &server in &sides.room.servers {
        assert_eq!(panel_behind(world.game(), server, 0), sides.room.panel);
        assert_eq!(panel_behind(world.game(), server, 1), sides.panel_b);
    }
    let request = everything(&sides.room, &[]);
    assert!(
        world
            .game()
            .plant()
            .bulk_needs(&world.registry, &request)
            .is_empty()
    );
    let after = plan(world, &request, &BTreeMap::new(), true);
    let watts: Vec<u32> = after.strips.iter().map(|s| s.watts).collect();
    let sides_of: Vec<Option<u8>> = after.strips.iter().map(|s| s.side).collect();
    assert_eq!(sides_of, [Some(0), Some(1)]);
    // The one switch has a single supply, which is all they differ by.
    let switch = world
        .game()
        .plant()
        .most_watts(&world.registry, sides.room.switch);
    assert!(watts[0].abs_diff(watts[1]) <= switch, "{watts:?}");
}

#[test]
fn a_server_on_both_sides_outlives_the_loss_of_either() {
    let sides = cabled_on_two_sides();
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    let feed = |world: &World, pdu| world.game().plant().link_at(End::Input { pdu }).unwrap().0;
    let a = feed(&world, sides.room.pdu);
    let b = feed(&world, sides.pdu_b);
    let states = |world: &World| {
        let flow = world.game().power_flow(&world.registry);
        servers
            .iter()
            .map(|s| flow.devices[s].state)
            .collect::<Vec<_>>()
    };
    world.run(30);
    assert_eq!(states(&world), [DeviceState::Running; 2]);
    for (lost, kept) in [(a, b), (b, a)] {
        world.apply(Command::SwitchBreaker {
            link: lost,
            on: false,
        });
        // No restart: they never lost power.
        assert_eq!(states(&world), [DeviceState::Running; 2]);
        world.run(30);
        assert_eq!(states(&world), [DeviceState::Running; 2]);
        let flow = world.game().power_flow(&world.registry);
        assert!(servers.iter().all(|s| flow.devices[s].live_inlets == 1));
        world.apply(Command::SwitchBreaker {
            link: lost,
            on: true,
        });
        assert!(world.game().plant().link(kept).unwrap().on);
    }
    for link in [a, b] {
        world.apply(Command::SwitchBreaker { link, on: false });
    }
    assert_eq!(states(&world), [DeviceState::NoPower; 2]);
}

#[test]
fn a_server_with_two_supplies_rides_out_a_lost_feed_or_strip_flat_out() {
    let sides = cabled_on_two_sides();
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    // Flat out, so that the supply that is left has to carry it all.
    for &gear in &servers {
        world.apply(Command::SetLoadTest { gear, on: true });
    }
    world.run(30);
    let states = |world: &World| {
        let flow = world.game().power_flow(&world.registry);
        servers
            .iter()
            .map(|s| (flow.devices[s].state, flow.devices[s].live_inlets))
            .collect::<Vec<_>>()
    };
    assert_eq!(states(&world), [(DeviceState::Running, 2); 2]);
    let drawn = |world: &World| {
        let flow = world.game().power_flow(&world.registry);
        servers.iter().map(|s| flow.devices[s].watts).sum::<u32>()
    };
    let both = drawn(&world);
    // The B side's circuit is pulled out.
    let (feed_b, _) = world
        .game()
        .plant()
        .link_at(End::Input { pdu: sides.pdu_b })
        .unwrap();
    world.apply(Command::Disconnect {
        links: vec![feed_b],
    });
    assert_eq!(states(&world), [(DeviceState::Running, 1); 2]);
    world.run(60);
    assert_eq!(states(&world), [(DeviceState::Running, 1); 2]);
    // One supply carries what two did, give or take what it wastes.
    assert!(drawn(&world).abs_diff(both) * 20 <= both, "{both}");
    // Then the whole strip is taken out, cords and all.
    world.apply(Command::Remove {
        gear: vec![sides.pdu_b],
    });
    world.run(60);
    assert_eq!(states(&world), [(DeviceState::Running, 1); 2]);
    // The A side going too stops them.
    let (feed_a, _) = world
        .game()
        .plant()
        .link_at(End::Input {
            pdu: sides.room.pdu,
        })
        .unwrap();
    world.apply(Command::Disconnect {
        links: vec![feed_a],
    });
    assert_eq!(states(&world), [(DeviceState::NoPower, 0); 2]);
}

#[test]
fn what_the_player_chooses_stays_and_the_rest_goes_around_it() {
    let mut sides = sides();
    unplug_cords(&mut sides.room.world);
    let request = everything(&sides.room, &[]);
    let world = &sides.room.world;
    let first = plan(world, &request, &BTreeMap::new(), true);
    let server = sides.room.servers[0];
    let need = Need::Cord {
        gear: server,
        inlet: 0,
    };
    // Another outlet than the one suggested.
    let game = world.game();
    let targets = game.plant().bulk_targets(
        &world.registry,
        game.campus(),
        game.date(),
        &request,
        &first,
        need,
    );
    let suggested = first.rows.iter().find(|r| r.need == need).unwrap();
    let suggested = suggested.cable.as_ref().unwrap().0.clone();
    assert!(targets.contains(&suggested));
    let other = targets.last().unwrap().clone();
    assert_ne!(other, suggested);
    let left_out = Need::Cord {
        gear: sides.room.servers[1],
        inlet: 1,
    };
    let choices = BTreeMap::from([
        (need, Choice::Run(other.clone())),
        (left_out, Choice::LeaveOut),
    ]);
    let found = plan(world, &request, &choices, true);
    let specs = found.specs();
    assert_eq!(specs.len(), first.specs().len() - 1);
    assert!(specs.contains(&other));
    sides.room.world.connect(specs);
}

#[test]
fn with_no_suggestions_nothing_is_run_until_it_is_chosen() {
    let mut sides = sides();
    unplug_cords(&mut sides.room.world);
    let request = everything(&sides.room, &[]);
    let world = &sides.room.world;
    let found = plan(world, &request, &BTreeMap::new(), false);
    assert!(!found.rows.is_empty());
    assert!(found.specs().is_empty());
    let need = Need::Feed { pdu: sides.pdu_b };
    let game = world.game();
    let targets = game.plant().bulk_targets(
        &world.registry,
        game.campus(),
        game.date(),
        &request,
        &found,
        need,
    );
    // Free places on both panels, to choose the phase by.
    for panel in [sides.room.panel, sides.panel_b] {
        assert!(targets.iter().any(|s| s.a.gear() == Some(panel)));
    }
    let breakers = game.plant().bulk_alternatives(
        &world.registry,
        game.campus(),
        game.date(),
        &request,
        &found,
        need,
        &targets[0],
    );
    assert!(breakers.len() > 1);
}

#[test]
fn only_the_picked_strips_and_switches_are_used() {
    let mut sides = sides();
    unplug_cords(&mut sides.room.world);
    let mut request = everything(&sides.room, &[]);
    request.strips = BTreeSet::from([sides.room.pdu]);
    let found = plan(&sides.room.world, &request, &BTreeMap::new(), true);
    let from: BTreeSet<u32> = found
        .specs()
        .iter()
        .filter(|s| matches!(s.b, End::Inlet { .. }))
        .map(|s| s.a.gear().unwrap())
        .collect();
    assert_eq!(from, BTreeSet::from([sides.room.pdu]));
}

#[test]
fn two_choices_of_one_port_are_a_problem_for_the_second() {
    let mut sides = sides();
    unplug_cords(&mut sides.room.world);
    let request = everything(&sides.room, &[]);
    let [one, two] = [0, 1].map(|i| Need::Cord {
        gear: sides.room.servers[i],
        inlet: 0,
    });
    let spec = |need: Need| {
        let Need::Cord { gear, inlet } = need else {
            unreachable!()
        };
        LinkSpec::new(
            End::Outlet {
                pdu: sides.room.pdu,
                outlet: 0,
            },
            End::Inlet { gear, inlet },
            id("cable/cord_c13"),
        )
    };
    let choices = BTreeMap::from([(one, Choice::Run(spec(one))), (two, Choice::Run(spec(two)))]);
    let found = plan(&sides.room.world, &request, &choices, true);
    let problem = |need| found.rows.iter().find(|r| r.need == need).unwrap().problem;
    assert_eq!(problem(one), None);
    assert_eq!(problem(two), Some(E::PortTaken));
}

#[test]
fn recabling_happens_all_at_once_or_not_at_all() {
    let sides = cabled_on_two_sides();
    let mut world = sides.room.world;
    let server = sides.room.servers[0];
    let end = End::Inlet {
        gear: server,
        inlet: 0,
    };
    let (old, cord) = {
        let (n, l) = world.game().plant().link_at(end).unwrap();
        (n, LinkSpec::new(l.a, l.b, l.cable.clone()))
    };
    let mut wrong = cord.clone();
    wrong.cable = id("cable/cord_c19");
    let error = world.refused(change(old, wrong));
    assert_eq!(error, E::WrongInlet);
    world.apply(change(old, cord));
    // Nothing comes out until the new cable is there to go in.
    assert!(world.game().plant().link(old).unwrap().works());
    assert!(world.game().plant().being_replaced_by(old).is_some());
    let again = LinkSpec::new(end, end, id("cable/cord_c13"));
    assert_eq!(world.refused(change(old, again)), E::UpkeepWaiting);
    world.settle();
    let plant = world.game().plant();
    assert!(plant.link(old).is_none());
    assert!(plant.staged().next().is_none());
    assert!(plant.link_at(end).unwrap().1.installed);
}

#[test]
fn many_cables_are_replaced_as_one_job() {
    let sides = cabled_on_two_sides();
    let mut world = sides.room.world;
    let cables: Vec<u32> = world
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.a, End::Net { .. }))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(cables.len(), 3);
    let twice = vec![cables[0], cables[0]];
    let error = world.refused(Command::ReplaceCables { links: twice });
    assert_eq!(error, E::UpkeepWaiting);
    world.apply(Command::ReplaceCables {
        links: cables.clone(),
    });
    assert_eq!(world.game().plant().jobs().count(), 1);
    assert!(
        cables
            .iter()
            .all(|&c| world.game().plant().replacing_cable(c))
    );
    world.settle();
    assert!(
        cables
            .iter()
            .all(|&c| !world.game().plant().replacing_cable(c))
    );
}

#[test]
fn redoing_moves_cables_and_keeps_those_with_nowhere_else_to_go() {
    let mut sides = sides();
    // As the room begins, both supplies of each server are on one strip.
    let feed = plan(
        &sides.room.world,
        &BulkRequest {
            gear: BTreeSet::from([sides.pdu_b]),
            power: true,
            ..BulkRequest::default()
        },
        &BTreeMap::new(),
        true,
    );
    sides.room.world.connect(feed.specs());
    sides.room.world.settle();
    let mut request = everything(&sides.room, &[]);
    request.redo = true;
    let found = plan(&sides.room.world, &request, &BTreeMap::new(), true);
    assert_eq!(found.replaces.len(), found.specs().len());
    assert!(!found.replaces.is_empty());
    let server = sides.room.servers[0];
    // One that is left out keeps the cable it has.
    let need = Need::Cord {
        gear: server,
        inlet: 1,
    };
    let choices = BTreeMap::from([(need, Choice::LeaveOut)]);
    let kept = plan(&sides.room.world, &request, &choices, true);
    let (stays, _) = sides
        .room
        .world
        .game()
        .plant()
        .link_at(End::Inlet {
            gear: server,
            inlet: 1,
        })
        .unwrap();
    assert!(!kept.replaces.values().any(|&c| c == stays));
    let command = kept.command().unwrap();
    let quote = sides
        .room
        .world
        .game()
        .quote(&sides.room.world.registry, &command);
    assert_eq!(quote.error, None);
    // With no suggestions, nothing comes out until something is chosen.
    let by_hand = plan(&sides.room.world, &request, &BTreeMap::new(), false);
    assert!(by_hand.replaces.is_empty());
    assert!(by_hand.command().is_none());
    assert!(by_hand.rows.iter().any(|r| r.need == need));
    sides.room.world.apply(found.command().unwrap());
    sides.room.world.settle();
    let game = sides.room.world.game();
    for &server in &sides.room.servers {
        assert_ne!(panel_behind(game, server, 0), panel_behind(game, server, 1));
    }
    // Asking again finds nothing to change.
    let again = plan(&sides.room.world, &request, &BTreeMap::new(), true);
    assert_eq!(again.command(), None, "{:?}", again.specs());
}

#[test]
fn many_cables_can_be_changed_to_another_sort() {
    let sides = cabled_on_two_sides();
    let world = &sides.room.world;
    let cables: Vec<u32> = world
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.a, End::Net { .. }))
        .map(|(id, _)| id)
        .collect();
    let game = world.game();
    // Copper sockets take no direct attach cable, and copper is there now.
    for cable in ["cable/dac_10g", "cable/cat6"] {
        let swaps = game
            .plant()
            .bulk_swap(&world.registry, game.campus(), &cables, &id(cable));
        assert!(swaps.iter().all(|s| s.1.is_none()), "{cable}: {swaps:?}");
    }
}

fn change(old: u32, link: LinkSpec) -> Command {
    Command::Recable {
        changes: vec![CableChange {
            link,
            replaces: Some(old),
        }],
    }
}

fn cable_on(world: &World, end: End) -> (u32, LinkSpec) {
    let (number, link) = world.game().plant().link_at(end).unwrap();
    let mut spec = LinkSpec::new(link.a, link.b, link.cable.clone());
    spec.modules.clone_from(&link.modules);
    (number, spec)
}

/// Passes time until every job is done, calling `look` after each minute, and
/// returns how many minutes that took.
fn watch(world: &mut World, mut look: impl FnMut(&World)) -> u64 {
    for minute in 0..20 * DAY {
        if world.game().plant().jobs().next().is_none() {
            return minute;
        }
        world.run(1);
        look(world);
    }
    panic!(
        "never done: {:?}",
        world.game().plant().jobs().collect::<Vec<_>>()
    );
}

fn all_running(world: &World, servers: &[u32]) {
    let flow = world.game().power_flow(&world.registry);
    for server in servers {
        assert_eq!(
            flow.devices[server].state,
            DeviceState::Running,
            "at {}",
            world.game().tick()
        );
    }
}

/// How many of the servers' power sockets have a cord that gets through.
fn cords_at_work(world: &World, server: u32) -> usize {
    world
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.b, End::Inlet { gear, .. } if gear == server) && l.works())
        .count()
}

#[test]
fn moving_to_two_sides_never_leaves_a_server_without_power() {
    // As the room begins, both supplies of each server are on one strip, and
    // the second strip has no circuit yet.
    let mut sides = sides();
    let mut request = everything(&sides.room, &[sides.pdu_b]);
    request.redo = true;
    request.network = false;
    let found = plan(&sides.room.world, &request, &BTreeMap::new(), true);
    assert!(
        found
            .rows
            .iter()
            .any(|r| matches!(r.need, Need::Feed { .. })),
        "{found:?}"
    );
    assert!(!found.replaces.is_empty());
    let servers = sides.room.servers.clone();
    let world = &mut sides.room.world;
    world.run(30);
    all_running(world, &servers);
    world.apply(found.command().unwrap());
    watch(world, |world| {
        all_running(world, &servers);
        for &server in &servers {
            assert!(cords_at_work(world, server) >= 1, "{}", world.game().tick());
        }
    });
    for &server in &servers {
        assert_ne!(
            panel_behind(world.game(), server, 0),
            panel_behind(world.game(), server, 1)
        );
    }
}

#[test]
fn two_cords_that_trade_places_leave_each_server_a_supply() {
    let sides = cabled_on_two_sides();
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    world.run(30);
    let [one, two] = [0, 1].map(|i| {
        let end = End::Inlet {
            gear: servers[i],
            inlet: 0,
        };
        cable_on(&world, end)
    });
    let mut first = one.1.clone();
    first.a = two.1.a;
    let mut second = two.1.clone();
    second.a = one.1.a;
    world.apply(Command::Recable {
        changes: vec![
            CableChange {
                link: first.clone(),
                replaces: Some(one.0),
            },
            CableChange {
                link: second.clone(),
                replaces: Some(two.0),
            },
        ],
    });
    watch(&mut world, |world| all_running(world, &servers));
    assert_eq!(cable_on(&world, first.b).1.a, first.a);
    assert_eq!(cable_on(&world, second.b).1.a, second.a);
}

#[test]
fn two_network_cables_that_trade_places_are_out_only_for_a_moment() {
    let sides = cabled_on_two_sides();
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    let ends: Vec<(u32, LinkSpec)> = servers
        .iter()
        .map(|&server| {
            let (number, _) = world
                .game()
                .plant()
                .links()
                .find(|(_, l)| {
                    [l.a, l.b]
                        .iter()
                        .any(|e| matches!(e, End::Net { gear, .. } if *gear == server))
                })
                .unwrap();
            let link = world.game().plant().link(number).unwrap();
            (number, LinkSpec::new(link.a, link.b, link.cable.clone()))
        })
        .collect();
    let port = |spec: &LinkSpec| {
        let at_switch = |e: &End| e.gear() == Some(sides.room.switch);
        if at_switch(&spec.a) { spec.a } else { spec.b }
    };
    let moved = |spec: &LinkSpec, to: End| {
        let mut spec = spec.clone();
        if spec.a.gear() == Some(sides.room.switch) {
            spec.a = to;
        } else {
            spec.b = to;
        }
        spec
    };
    let changes = vec![
        CableChange {
            link: moved(&ends[0].1, port(&ends[1].1)),
            replaces: Some(ends[0].0),
        },
        CableChange {
            link: moved(&ends[1].1, port(&ends[0].1)),
            replaces: Some(ends[1].0),
        },
    ];
    world.apply(Command::Recable { changes });
    let mut out = [0u32; 2];
    watch(&mut world, |world| {
        for (i, &server) in servers.iter().enumerate() {
            let linked = world.game().plant().links().any(|(_, l)| {
                l.works()
                    && [l.a, l.b]
                        .iter()
                        .any(|e| matches!(e, End::Net { gear, .. } if *gear == server))
            });
            out[i] += u32::from(!linked);
        }
    });
    world.run(5);
    assert!(out.iter().all(|&m| (1..=12).contains(&m)), "{out:?}");
}

#[test]
fn a_waiting_change_can_be_called_off_or_overtaken() {
    let sides = cabled_on_two_sides();
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    let end = End::Inlet {
        gear: servers[0],
        inlet: 0,
    };
    let (old, cord) = cable_on(&world, end);
    let spares = |world: &World| world.game().plant().spares().map(|(_, n)| n).sum::<u32>();

    // Its ports are spoken for.
    world.apply(change(old, cord.clone()));
    let new = world.game().plant().being_replaced_by(old).unwrap();
    assert!(!world.game().plant().port_free(end));

    // Called off: what is in stays, and the parts are spares.
    world.apply(Command::Disconnect { links: vec![new] });
    world.settle();
    assert!(world.game().plant().link(old).unwrap().works());
    assert!(world.game().plant().staged().next().is_none());
    let after_one = spares(&world);
    assert!(after_one >= 1);

    // The old one pulled by hand: the new one still goes in.
    world.apply(change(old, cord.clone()));
    world.apply(Command::Disconnect { links: vec![old] });
    assert_eq!(
        world.refused(Command::Connect {
            links: vec![cord.clone()]
        }),
        E::PortTaken
    );
    world.settle();
    assert!(world.game().plant().link_at(end).unwrap().1.works());

    // The equipment taken out: the change goes with it.
    let (old, cord) = cable_on(&world, end);
    world.apply(change(old, cord));
    world.apply(Command::Remove {
        gear: vec![servers[0]],
    });
    assert!(world.game().plant().staged().next().is_none());
    world.settle();
}

#[test]
fn both_supplies_of_a_server_are_never_out_at_once_even_with_a_quick_crew() {
    let sides = cabled_on_two_sides();
    let server = sides.room.servers[0];
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    for _ in 0..3 {
        world.apply(Command::Hire {
            role: id("staff/senior_technician"),
        });
    }
    world.run(30);
    // Each of its two cords moves to a free outlet of the same strip.
    let mut taken = BTreeSet::new();
    let changes = [0, 1].map(|inlet| {
        let end = End::Inlet {
            gear: server,
            inlet,
        };
        let (old, mut link) = cable_on(&world, end);
        let pdu = link.a.gear().unwrap();
        let free = (0..24)
            .map(|outlet| End::Outlet { pdu, outlet })
            .find(|&e| world.game().plant().port_free(e) && !taken.contains(&e))
            .unwrap();
        taken.insert(free);
        link.a = free;
        CableChange {
            link,
            replaces: Some(old),
        }
    });
    world.apply(Command::Recable {
        changes: changes.to_vec(),
    });
    watch(&mut world, |world| {
        all_running(world, &servers);
        assert!(cords_at_work(world, server) >= 1, "{}", world.game().tick());
    });
}

#[test]
fn a_move_never_costs_a_cable_that_a_waiting_change_wanted_the_port_of() {
    let sides = cabled_on_two_sides();
    let servers = sides.room.servers.clone();
    let mut world = sides.room.world;
    // The first server's cord is to move to the outlet the second's is in, and
    // the second's to a free one.
    let [one, two] = [0, 1].map(|i| {
        let end = End::Inlet {
            gear: servers[i],
            inlet: 0,
        };
        cable_on(&world, end)
    });
    let pdu = two.1.a.gear().unwrap();
    let free = (0..24)
        .map(|outlet| End::Outlet { pdu, outlet })
        .find(|&e| world.game().plant().port_free(e))
        .unwrap();
    let mut first = one.1.clone();
    first.a = two.1.a;
    let mut second = two.1.clone();
    second.a = free;
    world.apply(Command::Recable {
        changes: vec![
            CableChange {
                link: first,
                replaces: Some(one.0),
            },
            CableChange {
                link: second,
                replaces: Some(two.0),
            },
        ],
    });
    // The second server moves before either change is made.
    let place = Place::Rack {
        rack: sides.room.rack,
        unit: 20,
    };
    world.apply_any(Command::Move {
        gear: servers[1],
        place,
    });
    assert!(world.game().plant().staged().next().is_none());
    world.settle();
    for (number, end) in [(one.0, one.1.a), (two.0, two.1.a)] {
        let link = world.game().plant().link(number).unwrap();
        assert!(link.installed);
        assert_eq!(link.a, end);
    }
}
