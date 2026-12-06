//! Spare cables, loops, aggregation groups, pairs of switches and routers,
//! and what has no backup.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use opendc_data::geom::{Edge, Rect, Tile};
use opendc_sim::TICKS_PER_DAY;
use opendc_sim::blueprint::{
    AreaParts, Blueprint, BlueprintFile, BlueprintPlacement, BlueprintTarget,
};
use opendc_sim::plant::{
    End, Facing, Fault, Kind, LinkSpec, MANAGEMENT_VLAN, Place, SETTLE_MINUTES, SHARED_VLAN,
    Single, Subnet, Trunk, VlanFault, VlanPurpose,
};
use opendc_sim::{Command, CommandError as E, Complexity, Skill, Terms, decode};

/// The shared room, where routers are needed, with a router on the line and
/// the switch behind it by the router's port 1.
fn routed(level: Complexity) -> (Room, u32) {
    let mut options = options("eu");
    options.terms = Terms {
        router_rule: true,
        unlimited_money: true,
        all_unlocked: true,
        ..options.terms
    };
    // A strip with room for all the equipment.
    let mut room = room_using(options, "pdu/eu_32a");
    set_level(&mut room, level);
    let router = mounted(&mut room, "switch/wren_r4", 30);
    let uplink = End::Uplink {
        hookup: room.uplink,
        port: 0,
    };
    let (line, _) = room.world.game().plant().link_at(uplink).unwrap();
    room.world.apply(Command::Disconnect { links: vec![line] });
    let switch = room.switch;
    join(
        &mut room,
        vec![((router, 0), uplink), ((switch, 23), port(router, 1))],
    );
    (room, router)
}

fn set_level(room: &mut Room, level: Complexity) {
    if room.world.game().level_of(Skill::Network) != level {
        room.world.apply(Command::SetLevel {
            skill: Skill::Network,
            level,
        });
    }
}

/// Buys, mounts and plugs in a switch or router.
fn mounted(room: &mut Room, part: &str, unit: u8) -> u32 {
    room.world.part(part, 1);
    room.world.settle();
    let gear = *room.world.all(part).last().unwrap();
    room.world.place(
        gear,
        Place::Rack {
            rack: room.rack,
            unit,
        },
    );
    room.world.settle();
    let cords = room.world.game().plant().plan_rack_power(
        &room.world.registry,
        room.world.game().campus(),
        room.rack,
    );
    room.world.connect(cords);
    room.world.settle();
    gear
}

fn port(gear: u32, port: u16) -> End {
    End::Net { gear, port }
}

fn join(room: &mut Room, cables: Vec<((u32, u16), End)>) {
    let cables = cables
        .into_iter()
        .map(|((gear, at), far)| LinkSpec::new(port(gear, at), far, id("cable/cat6")))
        .collect();
    room.world.connect(cables);
    room.world.settle();
}

fn cable_at(room: &Room, gear: u32, at: u16) -> u32 {
    room.world.game().plant().link_at(port(gear, at)).unwrap().0
}

fn unplug(room: &mut Room, gear: u32, at: u16) {
    let cable = cable_at(room, gear, at);
    room.world.apply(Command::Disconnect { links: vec![cable] });
}

fn online(room: &Room, gear: u32) -> bool {
    room.world
        .game()
        .network(&room.world.registry)
        .online
        .contains_key(&gear)
}

fn why(room: &Room, gear: u32) -> Fault {
    let game = room.world.game();
    let registry = &room.world.registry;
    let power = game.power_flow(registry);
    game.plant()
        .why_offline(registry, game.campus(), &power, gear)
        .fault
}

#[test]
fn a_technician_gets_both_cables_working_as_one() {
    let (mut room, router) = routed(Complexity::Technician);
    let switch = room.switch;
    join(&mut room, vec![((switch, 22), port(router, 2))]);
    let network = room.world.game().network(&room.world.registry);
    let both = [cable_at(&room, switch, 23), cable_at(&room, switch, 22)];
    let bundle = &network.bundles[&both[0].min(both[1])];
    assert_eq!(bundle.len(), 2);
    assert!(network.standby.is_empty());
    assert!(network.looped.is_empty());
}

#[test]
fn an_engineer_has_one_cable_stand_by() {
    let (mut room, router) = routed(Complexity::Engineer);
    let switch = room.switch;
    join(&mut room, vec![((switch, 22), port(router, 2))]);
    let network = room.world.game().network(&room.world.registry);
    assert!(network.bundles.is_empty());
    assert_eq!(network.standby.len(), 1);
    // The rapid kind takes the spare into use at once.
    unplug(&mut room, switch, 23);
    assert!(online(&room, room.servers[0]));
    room.world.run(1);
    assert!(online(&room, room.servers[0]));
}

#[test]
fn the_classic_kind_takes_a_minute_over_a_spare() {
    let (mut room, router) = routed(Complexity::Engineer);
    let old = mounted(&mut room, "switch/plover_48g", 34);
    join(
        &mut room,
        vec![((old, 0), port(router, 2)), ((old, 1), port(router, 3))],
    );
    room.world.run(2);
    assert!(online(&room, old));
    let network = room.world.game().network(&room.world.registry);
    let used = network.toward[&old].0;
    room.world.apply(Command::Disconnect { links: vec![used] });
    room.world.run(1);
    assert!(!online(&room, old));
    assert_eq!(why(&room, old), Fault::Settling);
    room.world.run(u64::from(SETTLE_MINUTES));
    assert!(online(&room, old));
}

#[test]
fn a_loop_through_a_switch_without_spanning_tree_floods_them_all() {
    let (mut room, _) = routed(Complexity::Engineer);
    let switch = room.switch;
    let budget = mounted(&mut room, "switch/plover_24g", 34);
    join(&mut room, vec![((budget, 0), port(switch, 22))]);
    assert!(online(&room, budget));
    join(&mut room, vec![((budget, 1), port(switch, 21))]);
    let network = room.world.game().network(&room.world.registry);
    assert_eq!(network.looped.len(), 2);
    assert!(!online(&room, switch));
    assert!(!online(&room, room.servers[0]));
    assert_eq!(why(&room, room.servers[0]), Fault::Loop);
    unplug(&mut room, budget, 1);
    assert!(online(&room, room.servers[0]));
}

#[test]
fn a_level_that_would_find_a_loop_is_refused() {
    let (mut room, _) = routed(Complexity::Technician);
    let switch = room.switch;
    let budget = mounted(&mut room, "switch/plover_24g", 34);
    join(
        &mut room,
        vec![
            ((budget, 0), port(switch, 22)),
            ((budget, 1), port(switch, 21)),
        ],
    );
    assert!(online(&room, budget));
    let up = Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Engineer,
    };
    assert_eq!(room.world.refused(up), E::WouldLoop);
}

#[test]
fn an_expert_groups_cables() {
    let (mut room, router) = routed(Complexity::Expert);
    let switch = room.switch;
    join(&mut room, vec![((switch, 22), port(router, 2))]);
    let both = vec![cable_at(&room, switch, 23), cable_at(&room, switch, 22)];
    let one = Command::GroupCables {
        links: vec![both[0]],
    };
    assert_eq!(room.world.refused(one), E::GroupSize);
    let apart = Command::GroupCables {
        links: vec![both[0], cable_at(&room, switch, 0)],
    };
    assert_eq!(room.world.refused(apart), E::GroupApart);
    let group = Command::GroupCables {
        links: both.clone(),
    };
    room.world.apply(group.clone());
    assert_eq!(room.world.refused(group), E::AlreadyGrouped);
    let network = room.world.game().network(&room.world.registry);
    assert_eq!(network.bundles.len(), 2);
    assert!(network.standby.is_empty());
    // The group stays up with one cable gone.
    unplug(&mut room, switch, 23);
    assert!(online(&room, room.servers[0]));
    room.world.apply(Command::UngroupCables {
        links: vec![both[1]],
    });
}

#[test]
fn turning_spanning_tree_off_can_make_a_loop() {
    let (mut room, router) = routed(Complexity::Expert);
    let switch = room.switch;
    join(&mut room, vec![((switch, 22), port(router, 2))]);
    let second = mounted(&mut room, "switch/gig_24", 34);
    join(
        &mut room,
        vec![
            ((second, 0), port(switch, 21)),
            ((second, 1), port(switch, 20)),
        ],
    );
    assert!(online(&room, second));
    room.world.apply(Command::SetSpanningTree {
        gear: second,
        on: false,
    });
    assert!(!online(&room, second));
    assert!(!online(&room, switch));
    // The router is no switch to the loop.
    assert!(online(&room, router));
    room.world.apply(Command::SetSpanningTree {
        gear: second,
        on: true,
    });
    assert!(online(&room, second));
    let server = Command::SetSpanningTree {
        gear: room.servers[0],
        on: false,
    };
    assert_eq!(room.world.refused(server), E::NoSpanningTree);
}

#[test]
fn a_chosen_root_draws_the_traffic_through_it() {
    let (mut room, router) = routed(Complexity::Expert);
    let first = room.switch;
    let second = mounted(&mut room, "switch/gig_24", 34);
    let third = mounted(&mut room, "switch/gig_24", 36);
    // A ring of three, the first and second both on the router.
    join(
        &mut room,
        vec![
            ((second, 23), port(router, 2)),
            ((third, 0), port(first, 22)),
            ((third, 1), port(second, 0)),
            ((first, 21), port(second, 1)),
        ],
    );
    let way =
        |room: &Room, gear: u32| room.world.game().network(&room.world.registry).toward[&gear].1;
    assert_eq!(way(&room, second), Some(router));
    room.world.apply(Command::SetRootSwitch {
        gear: first,
        root: true,
    });
    // Whatever is joined to the root goes by it, as the ring is held shut
    // elsewhere. The second keeps its own line to the router.
    let network = room.world.game().network(&room.world.registry);
    assert!(!network.standby.is_empty());
    assert_eq!(way(&room, third), Some(first));
    room.world.apply(Command::SetRootSwitch {
        gear: third,
        root: true,
    });
    let plant = room.world.game().plant();
    assert!(!plant.item(first).unwrap().tree_root);
    assert!(plant.item(third).unwrap().tree_root);
}

#[test]
fn what_has_no_backup_is_told() {
    let (mut room, router) = routed(Complexity::Technician);
    let switch = room.switch;
    let server = room.servers[0];
    let singles = |room: &Room| {
        let game = room.world.game();
        let registry = &room.world.registry;
        let power = game.power_flow(registry);
        let network = game.network(registry);
        game.plant()
            .single_points(registry, game.campus(), &power, &network, server)
    };
    let uplink_cable = cable_at(&room, switch, 23);
    let found = singles(&room);
    assert!(found.contains(&Single::Cable(uplink_cable)), "{found:?}");
    assert!(found.contains(&Single::Device(switch)));
    assert!(found.contains(&Single::Device(router)));
    assert!(found.iter().any(|s| matches!(s, Single::Provider(_))));
    join(&mut room, vec![((switch, 22), port(router, 2))]);
    let found = singles(&room);
    assert!(!found.contains(&Single::Cable(uplink_cable)), "{found:?}");
    assert!(found.contains(&Single::Device(switch)));
}

fn pair(a: u32, b: u32) -> Command {
    Command::PairDevices { a, b }
}

/// The routed room with two switches that can pair, cabled to each other and
/// to the router.
fn two_switches(level: Complexity) -> (Room, u32, u32, u32) {
    let (mut room, router) = routed(level);
    let a = mounted(&mut room, "switch/aurelian_48g", 34);
    let b = mounted(&mut room, "switch/aurelian_48g", 36);
    join(
        &mut room,
        vec![
            ((a, 40), port(b, 40)),
            ((a, 41), port(router, 2)),
            ((b, 41), port(router, 3)),
        ],
    );
    (room, router, a, b)
}

/// Cuts the power to a device.
fn power_off(room: &mut Room, gear: u32) {
    let cords: Vec<u32> = room
        .world
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.b, End::Inlet { gear: g, .. } if g == gear))
        .map(|(n, _)| n)
        .collect();
    assert!(!cords.is_empty());
    room.world.apply(Command::Disconnect { links: cords });
}

#[test]
fn only_some_switches_pair() {
    let (mut room, router, a, b) = two_switches(Complexity::Expert);
    let plain = room.switch;
    let other = mounted(&mut room, "switch/gig_24", 38);
    join(&mut room, vec![((other, 0), port(plain, 22))]);
    assert_eq!(room.world.refused(pair(plain, other)), E::CannotPair);
    assert_eq!(room.world.refused(pair(a, plain)), E::PairUnfit);
    assert_eq!(room.world.refused(pair(a, router)), E::PairUnfit);
    let lone = mounted(&mut room, "switch/aurelian_48g", 40);
    assert_eq!(room.world.refused(pair(a, lone)), E::PairUnfit);
    room.world.apply(pair(a, b));
    assert_eq!(room.world.refused(pair(b, a)), E::AlreadyPaired);
    room.world.apply(Command::UnpairDevice { gear: b });
    assert!(room.world.game().plant().item(a).unwrap().paired.is_none());
}

#[test]
fn pairs_are_for_experts() {
    let (mut room, _, a, b) = two_switches(Complexity::Engineer);
    assert_eq!(room.world.refused(pair(a, b)), E::NetworkNotExpert);
}

#[test]
fn one_group_can_go_to_both_of_a_pair() {
    let (mut room, router, a, b) = two_switches(Complexity::Expert);
    room.world.apply(pair(a, b));
    let server = room.servers[0];
    unplug(&mut room, server, 0);
    join(
        &mut room,
        vec![((server, 0), port(a, 0)), ((server, 1), port(b, 0))],
    );
    // One cable to each of the pair is one group, and so are their two to
    // the router.
    let down = vec![cable_at(&room, a, 0), cable_at(&room, b, 0)];
    let up = vec![cable_at(&room, a, 41), cable_at(&room, b, 41)];
    for links in [down.clone(), up.clone()] {
        room.world.apply(Command::GroupCables { links });
    }
    let network = room.world.game().network(&room.world.registry);
    assert!(network.looped.is_empty(), "{:?}", network.looped);
    assert!(network.twins.contains(&(a.min(b), a.max(b))));
    for cable in down.iter().chain(&up) {
        assert_eq!(network.bundles[cable].len(), 2, "{:?}", network.bundles);
        assert!(!network.standby.contains(cable));
    }
    assert!(online(&room, server));
    assert!(online(&room, router));
    // Either may stop and the server stays.
    for gone in [a, b] {
        let mut game = room.world.game().clone();
        let cords: Vec<u32> = game
            .plant()
            .links()
            .filter(|(_, l)| matches!(l.b, End::Inlet { gear: g, .. } if g == gone))
            .map(|(n, _)| n)
            .collect();
        let command = Command::Disconnect { links: cords };
        game.apply(&room.world.registry, &command).unwrap();
        assert!(
            game.network(&room.world.registry)
                .online
                .contains_key(&server),
            "{gone}"
        );
    }
    power_off(&mut room, a);
    assert!(online(&room, server));
}

#[test]
fn without_a_pair_two_ways_from_a_server_are_one_and_a_spare() {
    let (mut room, _, a, b) = two_switches(Complexity::Expert);
    let server = room.servers[0];
    unplug(&mut room, server, 0);
    join(
        &mut room,
        vec![((server, 0), port(a, 0)), ((server, 1), port(b, 0))],
    );
    let both = vec![cable_at(&room, a, 0), cable_at(&room, b, 0)];
    let group = Command::GroupCables {
        links: both.clone(),
    };
    assert_eq!(room.world.refused(group), E::GroupApart);
    assert!(online(&room, server));
    power_off(&mut room, a);
    assert!(online(&room, server));
}

/// Has another provider connect the building beside the first, with two
/// ports. Its way to the rack is along the trays already there. Gives its
/// number.
fn another_line(room: &mut Room) -> u32 {
    let campus = room.world.game().campus();
    let first = campus
        .hookups()
        .find(|(n, _)| *n == room.uplink)
        .map(|(_, h)| h.edge)
        .unwrap();
    let before: Vec<u32> = campus.hookups().map(|(n, _)| n).collect();
    room.world.apply(Command::OrderHookup {
        plan: id("utility_plan/palisade_1g"),
        edge: Edge::new(first.x - 2, first.y, first.axis),
        express: true,
    });
    room.world.run(20 * u64::from(TICKS_PER_DAY));
    room.world
        .game()
        .campus()
        .hookups()
        .map(|(n, _)| n)
        .find(|n| !before.contains(n))
        .unwrap()
}

/// A second router with a line of its own, cabled to the room's switch.
fn second_router(room: &mut Room) -> u32 {
    let hookup = another_line(room);
    let router = mounted(room, "switch/wren_r4", 38);
    let line = End::Uplink { hookup, port: 0 };
    let switch = room.switch;
    join(
        room,
        vec![((router, 0), line), ((switch, 22), port(router, 1))],
    );
    router
}

#[test]
fn an_engineers_second_router_takes_a_while_to_take_over() {
    let (mut room, first) = routed(Complexity::Engineer);
    let second = second_router(&mut room);
    room.world.run(2);
    let (server, switch) = (room.servers[0], room.switch);
    let network = room.world.game().network(&room.world.registry);
    let used = network.toward[&switch].1.unwrap();
    assert!([first, second].contains(&used));
    let spare = first + second - used;
    let minutes = room
        .world
        .game()
        .plant()
        .takeover_minutes(&room.world.registry, spare);
    power_off(&mut room, used);
    room.world.run(1);
    assert!(!online(&room, server));
    assert_eq!(why(&room, server), Fault::TakingOver);
    room.world.run(u64::from(minutes) + 1);
    assert!(online(&room, server));
}

#[test]
fn an_experts_second_router_must_be_paired() {
    let (mut room, first) = routed(Complexity::Expert);
    let second = second_router(&mut room);
    room.world.run(2);
    let server = room.servers[0];
    power_off(&mut room, first);
    room.world.run(10);
    assert!(!online(&room, server));
    assert_eq!(why(&room, server), Fault::NotPaired);
    room.world.apply(pair(first, second));
    room.world.run(10);
    assert!(online(&room, server));
}

#[test]
fn a_router_shares_its_lines_and_a_cut_one_carries_nothing() {
    let (mut room, router) = routed(Complexity::Engineer);
    let hookup = another_line(&mut room);
    join(
        &mut room,
        vec![((router, 2), End::Uplink { hookup, port: 0 })],
    );
    let first = cable_at(&room, router, 0);
    let second = cable_at(&room, router, 2);
    let network = room.world.game().network(&room.world.registry);
    let share = network
        .shares
        .iter()
        .find(|s| s.iter().any(|x| x.0 == second))
        .expect("the lines share");
    assert_eq!(share.len(), 2, "{share:?}");
    // An edge router takes two lines.
    let third = LinkSpec::new(
        port(router, 3),
        End::Uplink { hookup, port: 1 },
        id("cable/cat6"),
    );
    let refused = room.world.refused(Command::Connect { links: vec![third] });
    assert_eq!(refused, E::TooManyLines);
    // A line that is cut passes nothing, while the other carries on.
    let mut game = room.world.game().clone();
    let now = game.tick();
    game.grid_mut().cut_now(hookup, now + 1, 60);
    for _ in 0..2 {
        game.step(&room.world.registry);
    }
    let network = game.network(&room.world.registry);
    assert!(network.online.contains_key(&room.servers[0]));
    assert!(network.links.contains_key(&first));
    assert!(!network.links.contains_key(&second));
}

#[test]
fn a_router_filters_some_of_an_attack_and_a_restart_takes_it_away() {
    let (mut room, router) = routed(Complexity::Engineer);
    let server = room.servers[0];
    let registry = room.world.registry.clone();
    let registry = &registry;
    let game = room.world.game();
    let network = game.network(registry);
    // The router is the only device on the way that filters: two gigabits.
    assert_eq!(game.plant().filtering_for(registry, &network, server), 2000);
    assert!(game.plant().is_shielded(registry, &network, server));
    assert!(!game.plant().is_firewall(registry, router));
    // The switch filters nothing, and a router that restarts, nothing either.
    assert_eq!(game.plant().filter_mbps(registry, room.switch), 0);
    room.world.apply(Command::SetNetOs {
        gear: router,
        os: Some(id("net_os/openweft")),
    });
    let game = room.world.game();
    let network = game.network(registry);
    assert_eq!(game.plant().filter_mbps(registry, router), 0);
    assert!(!game.plant().is_shielded(registry, &network, server));
}

fn range(vlan: u16, prefix: u8) -> Option<Subnet> {
    Some(Subnet::of_vlan(vlan, prefix))
}

#[test]
fn address_blocks_are_checked_and_kept_to_the_level() {
    let (mut room, _) = routed(Complexity::Technician);
    let set = |vlan, range| Command::SetVlanRange { vlan, range };
    assert_eq!(
        room.world.refused(set(1, range(1, 24))),
        E::NetworkNotEngineer
    );
    set_level(&mut room, Complexity::Engineer);
    make_vlan(&mut room, 10);
    assert_eq!(room.world.refused(set(77, range(77, 24))), E::UnknownVlan);
    // Not on a boundary, and too big or small.
    let crooked = Some(Subnet {
        net: Subnet::of_vlan(10, 24).net + 1,
        prefix: 24,
    });
    assert_eq!(room.world.refused(set(10, crooked)), E::BadRange);
    assert_eq!(room.world.refused(set(10, range(10, 8))), E::BadRange);
    assert_eq!(room.world.refused(set(10, range(10, 31))), E::BadRange);
    // The engineer takes the block that is given; only the expert moves it.
    let elsewhere = Some(Subnet {
        net: 172 << 24 | 16 << 16,
        prefix: 24,
    });
    assert_eq!(room.world.refused(set(10, elsewhere)), E::NetworkNotExpert);
    room.world.apply(set(10, range(10, 24)));
    assert_eq!(room.world.refused(set(10, range(10, 24))), E::NothingToDo);
    assert_eq!(Subnet::of_vlan(10, 24).octets(), [10, 0, 10, 0]);
    assert_eq!(Subnet::of_vlan(10, 24).room(), 253);
    set_level(&mut room, Complexity::Expert);
    room.world.apply(set(10, elsewhere));
    room.world.apply(set(10, None));
    assert!(room.world.game().plant().range(10).is_none());
}

#[test]
fn machines_beyond_the_addresses_of_a_vlan_are_off() {
    let (mut room, _) = routed(Complexity::Engineer);
    make_vlan(&mut room, 10);
    // Each of the servers goes in the VLAN, which has room for five.
    let (switch, servers) = (room.switch, room.servers.clone());
    let registry = &room.world.registry;
    let mut game = room.world.game().clone();
    let network = game.network(registry);
    for gear in &servers {
        let cable = network.toward[gear].0;
        let End::Net { port, .. } = game.plant().link(cable).unwrap().b else {
            panic!();
        };
        let tag = Command::SetPortVlan {
            gear: switch,
            port,
            vlan: Some(10),
        };
        game.apply(registry, &tag).unwrap();
    }
    // One block of eight is not enough for them all, but it has room for five.
    let small = Command::SetVlanRange {
        vlan: 10,
        range: range(10, 29),
    };
    assert_eq!(Subnet::of_vlan(10, 29).room(), 5);
    game.apply(registry, &small).unwrap();
    let network = game.network(registry);
    let off = servers
        .iter()
        .filter(|g| !network.online.contains_key(g))
        .count();
    assert_eq!(off, servers.len().saturating_sub(5));
    for gear in servers.iter().filter(|g| !network.online.contains_key(g)) {
        assert!(matches!(
            network.vlan_faults[gear],
            VlanFault::NoAddress { vlan: 10, room: 5 }
        ));
    }
    // A bigger block, and they are all back.
    game.apply(
        registry,
        &Command::SetVlanRange {
            vlan: 10,
            range: range(10, 24),
        },
    )
    .unwrap();
    let network = game.network(registry);
    assert!(servers.iter().all(|g| network.online.contains_key(g)));
}

#[test]
fn blocks_that_overlap_cut_off_the_later_vlan_at_the_expert_level() {
    let (mut room, _) = routed(Complexity::Expert);
    make_vlan(&mut room, 10);
    make_vlan(&mut room, 11);
    let (server, switch) = (room.servers[0], room.switch);
    let cable = room.world.game().network(&room.world.registry).toward[&server].0;
    let End::Net { port, .. } = room.world.game().plant().link(cable).unwrap().b else {
        panic!();
    };
    room.world.apply(Command::SetPortVlan {
        gear: switch,
        port,
        vlan: Some(11),
    });
    let set = |vlan, net: u32| Command::SetVlanRange {
        vlan,
        range: Some(Subnet { net, prefix: 24 }),
    };
    room.world.apply(set(10, 10 << 24 | 5 << 8));
    room.world.apply(set(11, 10 << 24 | 6 << 8));
    assert!(online(&room, server));
    room.world.apply(set(11, 10 << 24 | 5 << 8));
    assert!(!online(&room, server));
    assert_eq!(
        room.world.game().network(&room.world.registry).vlan_faults[&server],
        VlanFault::Conflict { vlan: 11, with: 10 }
    );
    assert_eq!(why(&room, server), Fault::AddressClash);
}

/// A VLAN of the client kind, made by the player.
fn make_vlan(room: &mut Room, number: u16) {
    room.world.apply(Command::CreateVlan {
        number,
        name: format!("Client {number}"),
        purpose: VlanPurpose::Client,
    });
}

#[test]
fn vlans_are_made_named_and_unmade() {
    let (mut room, _) = routed(Complexity::Technician);
    let make = |number| Command::CreateVlan {
        number,
        name: "Acme".into(),
        purpose: VlanPurpose::Client,
    };
    assert_eq!(room.world.refused(make(10)), E::NetworkNotEngineer);
    set_level(&mut room, Complexity::Engineer);
    assert_eq!(room.world.refused(make(0)), E::BadVlanNumber);
    assert_eq!(room.world.refused(make(4095)), E::BadVlanNumber);
    assert_eq!(room.world.refused(make(SHARED_VLAN)), E::VlanReserved);
    assert_eq!(room.world.refused(make(MANAGEMENT_VLAN)), E::VlanReserved);
    room.world.apply(make(10));
    assert_eq!(room.world.refused(make(10)), E::VlanTaken);
    room.world.apply(Command::RenameVlan {
        number: 10,
        name: "Beta".into(),
    });
    assert_eq!(room.world.game().plant().vlan(10).unwrap().name, "Beta");
    let bad = Command::RenameVlan {
        number: 10,
        name: " ".into(),
    };
    assert_eq!(room.world.refused(bad), E::InvalidName);
    let (switch, port) = (room.switch, 5);
    let tag = Command::SetPortVlan {
        gear: switch,
        port,
        vlan: Some(10),
    };
    room.world.apply(tag.clone());
    assert_eq!(room.world.refused(tag), E::NothingToDo);
    assert_eq!(room.world.game().plant().port_vlan(switch, port), 10);
    assert_eq!(
        room.world.refused(Command::DeleteVlan { number: 10 }),
        E::VlanInUse
    );
    let unknown = Command::SetPortVlan {
        gear: switch,
        port,
        vlan: Some(77),
    };
    assert_eq!(room.world.refused(unknown), E::UnknownVlan);
    let nowhere = Command::SetPortVlan {
        gear: switch,
        port: 900,
        vlan: None,
    };
    assert_eq!(room.world.refused(nowhere), E::NoSuchPort);
    room.world.apply(Command::SetPortVlan {
        gear: switch,
        port,
        vlan: None,
    });
    room.world.apply(Command::DeleteVlan { number: 10 });
    assert!(room.world.game().plant().vlan(10).is_none());
}

#[test]
fn a_machine_in_the_wrong_vlan_is_off_until_its_port_is_right() {
    let (mut room, _) = routed(Complexity::Engineer);
    make_vlan(&mut room, 10);
    let (server, switch) = (room.servers[0], room.switch);
    let network = room.world.game().network(&room.world.registry);
    let cable = network.toward[&server].0;
    let End::Net { port, .. } = room.world.game().plant().link(cable).unwrap().b else {
        panic!("cabled to the switch");
    };
    let mut game = room.world.game().clone();
    game.plant_mut().pretend_tenant(server, 1, 10);
    let registry = &room.world.registry;
    let network = game.network(registry);
    assert!(!network.online.contains_key(&server));
    assert_eq!(
        network.vlan_faults[&server],
        VlanFault::Wrong { has: 1, wants: 10 }
    );
    let power = game.power_flow(registry);
    let why = game
        .plant()
        .why_offline(registry, game.campus(), &power, server);
    assert_eq!(why.fault, Fault::WrongVlan);
    let tag = Command::SetPortVlan {
        gear: switch,
        port,
        vlan: Some(10),
    };
    game.apply(registry, &tag).unwrap();
    assert!(game.network(registry).online.contains_key(&server));
    // At the technician's level, they are kept apart without any of this.
    let off = Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Technician,
    };
    game.apply(registry, &off).unwrap();
    assert!(game.network(registry).vlan_faults.is_empty());
}

#[test]
fn a_trunk_that_does_not_carry_a_vlan_cuts_it_off() {
    let (mut room, _) = routed(Complexity::Expert);
    make_vlan(&mut room, 10);
    let (server, switch) = (room.servers[0], room.switch);
    let cable = room.world.game().network(&room.world.registry).toward[&server].0;
    let End::Net { port, .. } = room.world.game().plant().link(cable).unwrap().b else {
        panic!();
    };
    room.world.apply(Command::SetPortVlan {
        gear: switch,
        port,
        vlan: Some(10),
    });
    let up = cable_at(&room, switch, 23);
    let trunk = |allowed: &[u16], native| {
        Some(Trunk {
            allowed: allowed.iter().copied().collect(),
            native,
        })
    };
    let set = |link, trunk| Command::SetTrunk { link, trunk };
    room.world.apply(set(up, trunk(&[], 1)));
    assert!(!online(&room, server));
    let fault = room.world.game().network(&room.world.registry).vlan_faults[&server];
    assert_eq!(
        fault,
        VlanFault::Blocked {
            cable: up,
            vlan: 10
        }
    );
    assert_eq!(why(&room, server), Fault::VlanBlocked);
    // What is untagged on a trunk always passes.
    room.world.apply(set(up, trunk(&[], 10)));
    assert!(online(&room, server));
    room.world.apply(set(up, trunk(&[10], 1)));
    assert!(online(&room, server));
    room.world.apply(set(up, None));
    assert!(online(&room, server));
    // A cable to a server is no trunk.
    let access = set(cable, None);
    assert_eq!(room.world.refused(access), E::NotATrunk);
    let engineer = set_level_to(&mut room, Complexity::Engineer);
    assert!(engineer);
    assert_eq!(
        room.world.refused(set(up, trunk(&[], 1))),
        E::NetworkNotExpert
    );
}

#[test]
fn clients_in_one_vlan_see_each_other() {
    let (mut room, _) = routed(Complexity::Engineer);
    make_vlan(&mut room, 10);
    let (a, b, switch) = (room.servers[0], room.servers[1], room.switch);
    let registry = &room.world.registry;
    let mut game = room.world.game().clone();
    let network = game.network(registry);
    for gear in [a, b] {
        let cable = network.toward[&gear].0;
        let End::Net { port, .. } = game.plant().link(cable).unwrap().b else {
            panic!();
        };
        let tag = Command::SetPortVlan {
            gear: switch,
            port,
            vlan: Some(10),
        };
        game.apply(registry, &tag).unwrap();
    }
    game.plant_mut().pretend_tenant(a, 1, 10);
    game.plant_mut().pretend_tenant(b, 2, 10);
    let network = game.network(registry);
    assert_eq!(network.leaks, [a, b].into_iter().collect());
    // The same client's machines may share.
    game.plant_mut().pretend_tenant(b, 1, 10);
    assert!(game.network(registry).leaks.is_empty());
}

#[test]
fn older_saves_keep_their_spare_cables_and_loops() {
    let registry = registry();
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/saves/27.sav")).unwrap();
    let game = decode(&registry, &bytes).unwrap().game;
    assert!(game.plant().has_exempt());
    for (id, gear) in game.plant().gear() {
        assert!(gear.before_trees, "{id}");
        assert!(game.plant().loops_excused(id));
    }
    assert_eq!(game.plant().network_level(), game.level_of(Skill::Network));
}

/// Sets the network level, and whether it took.
fn set_level_to(room: &mut Room, level: Complexity) -> bool {
    set_level(room, level);
    room.world.game().level_of(Skill::Network) == level
}

/// The pair, with a server cabled to both of it as a group, their two cables
/// to the router grouped too, the first of the pair as the root, the room's
/// own switch without spanning tree, and backups at three.
fn set_up_network() -> (Room, u32, u32) {
    let (mut room, _, a, b) = two_switches(Complexity::Expert);
    room.world.apply(pair(a, b));
    let server = room.servers[0];
    unplug(&mut room, server, 0);
    join(
        &mut room,
        vec![((server, 0), port(a, 0)), ((server, 1), port(b, 0))],
    );
    for links in [
        vec![cable_at(&room, a, 0), cable_at(&room, b, 0)],
        vec![cable_at(&room, a, 41), cable_at(&room, b, 41)],
    ] {
        room.world.apply(Command::GroupCables { links });
    }
    room.world.apply(Command::SetRootSwitch {
        gear: a,
        root: true,
    });
    room.world.apply(Command::SetSpanningTree {
        gear: room.switch,
        on: false,
    });
    room.world.apply(Command::SetBackupHour { hour: 3 });
    (room, a, b)
}

/// The groups of a blueprint, each as the ends of its cables.
fn groups_of(blueprint: &Blueprint) -> BTreeSet<Vec<String>> {
    let mut groups: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for cable in &blueprint.cables {
        if let Some(group) = cable.group {
            groups
                .entry(group)
                .or_default()
                .push(format!("{:?} {:?}", cable.a, cable.b));
        }
    }
    groups
        .into_values()
        .map(|mut ends| {
            ends.sort();
            ends
        })
        .collect()
}

/// Puts a blueprint down as a plan carried out at once, and waits for it.
fn build(room: &mut Room, blueprint: Blueprint, tile: Tile) {
    let placement = BlueprintPlacement {
        name: "Copy".into(),
        blueprint,
        target: BlueprintTarget::Floor {
            tile,
            facing: Facing::PosY,
        },
        pools: Default::default(),
        outside: Default::default(),
    };
    room.world.apply_any(Command::PlaceBlueprint {
        placement: Box::new(placement),
        plan: None,
        carry: Some(false),
    });
    room.world.settle();
    room.world.run(TICKS_PER_DAY.into());
    // Nothing of it is left waiting.
    assert_eq!(room.world.game().plans().count(), 0);
}

#[test]
fn a_blueprint_keeps_groups_spanning_tree_pairs_and_the_backup_hour() {
    let (mut room, a, b) = set_up_network();
    let blueprint = room.world.game().capture_blueprint(&[room.rack]).unwrap();
    assert_eq!(groups_of(&blueprint).len(), 2);
    assert_eq!(blueprint.backup_hour, Some(3));
    let units: Vec<_> = blueprint.racks[0].units.iter().collect();
    assert_eq!(units.iter().filter(|u| u.tree_root).count(), 1);
    assert_eq!(units.iter().filter(|u| u.tree_off).count(), 1);
    assert_eq!(units.iter().filter(|u| u.paired.is_some()).count(), 2);
    // And through its file.
    let file = BlueprintFile::new("Paired", blueprint.clone());
    let read = BlueprintFile::parse(&file.to_text().unwrap()).unwrap();
    assert_eq!(read.blueprint, blueprint);
    // And through the workbench.
    let bench = room
        .world
        .game()
        .workbench(&room.world.registry, &blueprint)
        .unwrap();
    let back = bench.read().unwrap();
    assert_eq!(back.racks[0].units, blueprint.racks[0].units);
    assert_eq!(groups_of(&back), groups_of(&blueprint));
    assert_eq!(back.backup_hour, Some(3));

    // Built again elsewhere, after the hour has been changed here.
    room.world.apply(Command::SetBackupHour { hour: 5 });
    room.world.lay("data_overhead", &run_of((21, 31), RACK_B));
    room.world.lay("power_overhead", &run_of((21, 31), RACK_B));
    room.world.settle();
    build(&mut room, blueprint.clone(), RACK_B);
    let game = room.world.game();
    let rack = game
        .plant()
        .standing_at(RACK_B)
        .find(|(_, g)| matches!(g.kind, Kind::Rack(_)))
        .unwrap()
        .0;
    let copy = game.capture_blueprint(&[rack]).unwrap();
    assert_eq!(copy.racks[0].units, blueprint.racks[0].units);
    assert_eq!(groups_of(&copy), groups_of(&blueprint));
    assert_eq!(game.business().backup_hour(), 3);
    // The copy's pair is a pair of its own, and the originals are untouched.
    let plant = game.plant();
    assert_eq!(plant.item(a).unwrap().paired, Some(b));
    let copies: Vec<u32> = plant
        .mounted(rack)
        .filter(|(_, g)| g.paired.is_some())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(copies.len(), 2);
    assert_eq!(plant.item(copies[0]).unwrap().paired, Some(copies[1]));
    // Of two roots joined to each other, one stays.
    assert!(plant.item(a).unwrap().tree_root || plant.mounted(rack).any(|(_, g)| g.tree_root));
}

#[test]
fn an_area_copy_keeps_groups_spanning_tree_and_pairs() {
    let (mut room, ..) = set_up_network();
    room.world.apply(Command::BuyLand {
        area: Rect::new(16, 16, 16, 10),
    });
    let indoors: BTreeSet<Tile> = Rect::new(19, 29, 10, 8).tiles().collect();
    let area = room
        .world
        .game()
        .capture_area(&indoors, AreaParts::default())
        .unwrap();
    assert_eq!(groups_of(&area).len(), 2);
    assert_eq!(area.backup_hour, Some(3));
    let corner = (17, 17);
    build(&mut room, area.clone(), corner);
    let (w, d) = area.extent();
    let tiles = Rect::new(corner.0, corner.1, w, d).tiles().collect();
    let copy = room
        .world
        .game()
        .capture_area(&tiles, AreaParts::default())
        .unwrap();
    assert_eq!(copy.racks[0].units, area.racks[0].units);
    assert_eq!(groups_of(&copy), groups_of(&area));
}
