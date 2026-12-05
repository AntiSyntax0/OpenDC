//! Modular core switches and routers, and the systems routers run.

mod common;

use common::*;
use opendc_data::{Id, Registry};
use opendc_sim::blueprint::{BlueprintPlacement, BlueprintTarget};
use opendc_sim::plant::{
    DeviceState, End, Facing, Fault, Kind, LinkSpec, NetBuild, NetDesign, Place, Stock, net_report,
    starter_build,
};
use opendc_sim::{Command, CommandError as E, Terms};

/// The shared room, where routers are needed.
fn strict() -> Room {
    let mut options = options("na");
    options.terms = Terms {
        router_rule: true,
        // These tests are not about money, and the equipment is expensive.
        unlimited_money: true,
        all_unlocked: true,
        ..options.terms
    };
    room_with(options)
}

fn module(name: &str) -> Id {
    id(&format!("net_module/{name}"))
}

/// A small core router with copper in its first slot.
fn router_build() -> NetBuild {
    let mut build = NetBuild::empty(id("net_chassis/aurelian_m3"));
    build.supervisors = vec![module("aurelian_re1")];
    build.fabrics = vec![module("aurelian_sf200")];
    build.set_card(0, Some(module("aurelian_lc16g")));
    build.supplies = vec![module("volt_800"); 2];
    build.fans = vec![module("fan_tray")];
    build
}

fn design(build: NetBuild) -> NetDesign {
    NetDesign { build, os: None }
}

fn problems(registry: &Registry, design: &NetDesign) -> Vec<&'static str> {
    net_report(registry, design)
        .problems
        .iter()
        .map(|r| r.key)
        .collect()
}

#[test]
fn every_case_can_be_started_from() {
    let registry = registry();
    assert!(registry.net_chassis.len() >= 4);
    for case in registry.net_chassis.keys() {
        let build = starter_build(&registry, case, |_| true);
        let report = net_report(&registry, &design(build.clone()));
        assert!(report.complete(), "{case}: {:?}", report.problems);
        assert!(report.figures.supply_w >= report.figures.max_w);
        assert!(build.is_tidy());
    }
}

#[test]
fn a_build_is_refused_with_its_reasons() {
    let registry = registry();
    let sound = design(router_build());
    assert!(problems(&registry, &sound).is_empty());
    let mut empty = sound.clone();
    empty.build = NetBuild::empty(sound.build.chassis.clone());
    assert_eq!(
        problems(&registry, &empty),
        [
            "netrule.no_supervisor",
            "netrule.no_fabric",
            "netrule.no_card",
            "netrule.no_supply",
            "netrule.few_fans"
        ]
    );
    let mut wrong = sound.clone();
    wrong.build.supervisors = vec![module("tern_sup1")];
    assert_eq!(problems(&registry, &wrong), ["netrule.wrong_family"]);
    let mut crowded = sound.clone();
    crowded.build.supervisors = vec![module("aurelian_re1"), module("aurelian_re2")];
    assert_eq!(problems(&registry, &crowded), ["netrule.mixed_supervisors"]);
    crowded.build.supervisors = vec![module("aurelian_re1"); 3];
    assert_eq!(
        problems(&registry, &crowded),
        ["netrule.too_many_supervisors"]
    );
    // A system for switches only is none for a router, and all the ones
    // there are run on routers.
    let mut with_os = sound.clone();
    with_os.os = Some(id("net_os/meridian_carrier"));
    assert!(problems(&registry, &with_os).is_empty());
    let fast = net_report(&registry, &with_os).figures.kpps;
    assert_eq!(fast, net_report(&registry, &sound).figures.kpps * 130 / 100);
}

/// Buys and delivers a modular device.
fn buy(room: &mut Room, design: NetDesign) -> u32 {
    let case = design.build.chassis.clone();
    room.world.apply(Command::OrderChassis {
        design: Box::new(design),
        count: 1,
    });
    room.world.settle();
    *room.world.all(&case.to_string()[5..]).last().unwrap()
}

fn port(gear: u32, port: u16) -> End {
    End::Net { gear, port }
}

fn cable(a: (u32, u16), b: End) -> LinkSpec {
    LinkSpec::new(port(a.0, a.1), b, id("cable/cat6"))
}

/// A modular router in the rack, on the line, with the switch behind it.
fn routed(build: NetBuild) -> (Room, u32) {
    let mut room = strict();
    let router = buy(&mut room, design(build));
    room.world.place(
        router,
        Place::Rack {
            rack: room.rack,
            unit: 30,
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
    let uplink = End::Uplink {
        hookup: room.uplink,
        port: 0,
    };
    let (line, _) = room.world.game().plant().link_at(uplink).unwrap();
    room.world.apply(Command::Disconnect { links: vec![line] });
    let switch = room.switch;
    room.world.connect(vec![
        cable((router, 0), uplink),
        cable((switch, 23), port(router, 1)),
    ]);
    room.world.settle();
    (room, router)
}

fn online(room: &Room, gear: u32) -> bool {
    room.world
        .game()
        .network(&room.world.registry)
        .online
        .contains_key(&gear)
}

fn spare(room: &Room, name: &str) -> u32 {
    let wanted = Stock {
        part: module(name),
        length_m: 0,
    };
    room.world
        .game()
        .plant()
        .spares()
        .find(|(s, _)| **s == wanted)
        .map_or(0, |s| s.1)
}

fn build_of(room: &Room, gear: u32) -> NetBuild {
    room.world.game().plant().build_of(gear).unwrap().clone()
}

fn refit(room: &mut Room, gear: u32, build: NetBuild) {
    room.world.apply(Command::RefitChassis {
        gear,
        build: Box::new(build),
    });
}

fn far_end(room: &Room, end: End) -> Option<End> {
    let (_, link) = room.world.game().plant().link_at(end)?;
    Some(if link.a == end { link.b } else { link.a })
}

#[test]
fn a_modular_router_arrives_named_and_carries_traffic() {
    let (room, router) = routed(router_build());
    let game = room.world.game();
    let registry = &room.world.registry;
    let item = game.plant().item(router).unwrap();
    assert_eq!(item.name, "router");
    assert!(matches!(item.kind, Kind::Chassis(_)));
    assert_eq!(game.plant().height_of(registry, item), 4);
    assert!(game.plant().is_router(registry, router));
    // Capacity is the fabric's, packets the supervisor's.
    assert_eq!(
        game.plant().capacity_limit(registry, router),
        Some((200_000, 120_000))
    );
    for &server in &room.servers {
        assert!(online(&room, server));
    }
}

#[test]
fn a_line_card_goes_in_while_the_rest_carries_on() {
    let (mut room, router) = routed(router_build());
    let switch = room.switch;
    let mut build = build_of(&room, router);
    build.set_card(1, Some(module("aurelian_lc8x")));
    refit(&mut room, router, build.clone());
    assert!(room.world.game().plant().refit_of(router).is_some());
    let again = Command::RefitChassis {
        gear: router,
        build: Box::new(build.clone()),
    };
    assert_eq!(room.world.refused(again), E::RefitWaiting);
    room.world.settle();
    assert_eq!(build_of(&room, router), build);
    let item = room.world.game().plant().item(router).unwrap();
    assert_eq!(item.restart, 0);
    assert_eq!(far_end(&room, port(router, 1)), Some(port(switch, 23)));
    assert!(online(&room, room.servers[0]));
}

#[test]
fn cables_follow_their_card_or_come_out() {
    let mut build = router_build();
    build.set_card(1, Some(module("aurelian_lc16g")));
    let (mut room, router) = routed(build.clone());
    let switch = room.switch;
    // A cable in the second card, which begins at port 16.
    room.world
        .connect(vec![cable((switch, 22), port(router, 16))]);
    room.world.settle();
    // Taking out the first card moves the second one's ports to the front.
    build.set_card(0, None);
    refit(&mut room, router, build.clone());
    room.world.settle();
    assert_eq!(spare(&room, "aurelian_lc16g"), 1);
    assert_eq!(far_end(&room, port(router, 0)), Some(port(switch, 22)));
    // Both cables into the first card are gone with it.
    assert_eq!(far_end(&room, port(switch, 23)), None);
    assert!(!online(&room, switch));
    // A card with other sockets cannot take the plug that is left.
    build.set_card(1, Some(module("aurelian_lc4q")));
    refit(&mut room, router, build);
    room.world.settle();
    assert_eq!(far_end(&room, port(switch, 22)), None);
}

#[test]
fn changing_the_only_supervisor_takes_the_device_down() {
    let (mut room, router) = routed(router_build());
    let server = room.servers[0];
    let mut build = build_of(&room, router);
    build.supervisors = vec![module("aurelian_re2")];
    refit(&mut room, router, build);
    for _ in 0..30 * DAY {
        if room.world.game().plant().item(router).unwrap().restart > 0 {
            break;
        }
        room.world.run(1);
    }
    assert!(!online(&room, server));
    let game = room.world.game();
    let why = game.plant().why_offline(
        &room.world.registry,
        game.campus(),
        &game.power_flow(&room.world.registry),
        server,
    );
    assert_eq!((why.fault, why.at), (Fault::Restarting, router));
    room.world.run(12);
    assert!(online(&room, server));
    assert_eq!(spare(&room, "aurelian_re1"), 1);
}

#[test]
fn with_a_spare_supervisor_nothing_stops() {
    let mut build = router_build();
    build.supervisors = vec![module("aurelian_re1"); 2];
    let (mut room, router) = routed(build.clone());
    build.supervisors = vec![module("aurelian_re2"); 2];
    refit(&mut room, router, build);
    room.world.settle();
    assert_eq!(room.world.game().plant().item(router).unwrap().restart, 0);
}

#[test]
fn calling_a_change_off_leaves_the_parts_spare() {
    let (mut room, router) = routed(router_build());
    room.world.part("net_module/aurelian_lc8x", 1);
    room.world.settle();
    let mut build = build_of(&room, router);
    build.set_card(2, Some(module("aurelian_lc8x")));
    let command = Command::RefitChassis {
        gear: router,
        build: Box::new(build),
    };
    // With the card in hand, there is nothing to buy.
    let quote = room.world.game().quote(&room.world.registry, &command);
    assert_eq!(quote.cost, opendc_sim::Money::ZERO);
    room.world.apply(command);
    assert_eq!(spare(&room, "aurelian_lc8x"), 0);
    room.world.apply(Command::CancelRefit { gear: router });
    assert_eq!(spare(&room, "aurelian_lc8x"), 1);
    assert!(room.world.game().plant().refit_of(router).is_none());
    assert!(room.world.game().plant().jobs().next().is_none());
}

#[test]
fn only_a_mounted_device_is_changed_and_only_soundly() {
    let mut room = strict();
    let router = buy(&mut room, design(router_build()));
    let mut more = router_build();
    more.set_card(1, Some(module("aurelian_lc16g")));
    let refit = |gear, build: &NetBuild| Command::RefitChassis {
        gear,
        build: Box::new(build.clone()),
    };
    assert_eq!(room.world.refused(refit(router, &more)), E::NotMounted);
    let switch = room.switch;
    assert_eq!(room.world.refused(refit(switch, &more)), E::NotModular);
    let none = NetBuild::empty(more.chassis.clone());
    let order = Command::OrderChassis {
        design: Box::new(design(none)),
        count: 1,
    };
    assert_eq!(room.world.refused(order), E::BadDesign);
}

#[test]
fn a_router_chooses_its_system_and_pays_for_it() {
    let (mut room, router) = routed(router_build());
    let set = |gear, os: &str| Command::SetNetOs {
        gear,
        os: Some(id(&format!("net_os/{os}"))),
    };
    // A fixed switch runs its maker's own and no other.
    let switch = room.switch;
    assert_eq!(room.world.refused(set(switch, "meridian")), E::NoOsChoice);
    room.world.apply(set(router, "meridian_carrier"));
    assert!(!online(&room, room.servers[0]));
    room.world.run(5);
    assert!(online(&room, room.servers[0]));
    let registry = &room.world.registry;
    let plant = room.world.game().plant();
    assert_eq!(plant.net_licence_cents(registry), 18_000);
    assert_eq!(
        plant.capacity_limit(registry, router),
        Some((200_000, 156_000))
    );
    let licences = |room: &Room| {
        let business = room.world.game().business();
        let months: i64 = business.months().map(|m| m.ledger.licences.cents()).sum();
        months + business.this_month().licences.cents() + business.today().licences.cents()
    };
    let before = licences(&room);
    room.world.run(30 * DAY);
    let paid = licences(&room) - before;
    // A twelfth of a year's fee, give or take the length of the month.
    assert!((17_000..=19_000).contains(&paid), "{paid}");
}

#[test]
fn a_blueprint_keeps_a_modular_router_and_its_system() {
    let (mut room, router) = routed(router_build());
    room.world.apply(Command::SetNetOs {
        gear: router,
        os: Some(id("net_os/openweft")),
    });
    let blueprint = room.world.game().capture_blueprint(&[room.rack]).unwrap();
    assert!(blueprint.parts().contains(&module("aurelian_re1")));
    let tile = RACK_B;
    room.world.lay("data_overhead", &run_of((21, 31), tile));
    room.world.lay("power_overhead", &run_of((21, 31), tile));
    room.world.settle();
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
        carry: Some(true),
    });
    room.world.settle();
    room.world.run(DAY);
    let routers: Vec<u32> = room.world.all("net_chassis/aurelian_m3");
    assert_eq!(routers.len(), 2);
    for gear in routers {
        let item = room.world.game().plant().item(gear).unwrap();
        assert_eq!(item.net_os, Some(id("net_os/openweft")));
        assert_eq!(build_of(&room, gear), router_build());
    }
}

#[test]
fn network_designs_are_saved_and_deleted() {
    let mut room = strict();
    let save = |number, name: &str| Command::SaveNetDesign {
        number,
        name: name.into(),
        design: Box::new(design(router_build())),
    };
    room.world.apply(save(None, "Edge of the room"));
    let number = room.world.game().shop().net_designs()[0].number;
    room.world.apply(save(Some(number), "Renamed"));
    assert_eq!(room.world.game().shop().net_designs()[0].name, "Renamed");
    room.world.apply(Command::DeleteNetDesign { number });
    assert!(room.world.game().shop().net_designs().is_empty());
    let gone = Command::DeleteNetDesign { number };
    assert_eq!(room.world.refused(gone), E::UnknownDesign);
}

#[test]
fn the_supplies_that_are_fed_must_carry_the_device() {
    let mut room = strict();
    // Supplies so small that it takes both of them under a full load.
    let figures = net_report(&room.world.registry, &design(router_build())).figures;
    let watts = u16::try_from(figures.max_w.div_ceil(2)).unwrap();
    let supply = module("volt_800");
    let entry = room.world.registry.net_module.get_mut(&supply).unwrap();
    entry.spec.item.watts = watts;
    let router = buy(&mut room, design(router_build()));
    let place = Place::Rack {
        rack: room.rack,
        unit: 30,
    };
    room.world.place(router, place);
    room.world.settle();
    let cords = room.world.game().plant().plan_rack_power(
        &room.world.registry,
        room.world.game().campus(),
        room.rack,
    );
    room.world.connect(cords);
    room.world.settle();
    room.world.apply(Command::SetLoadTest {
        gear: router,
        on: true,
    });
    room.world.run(10);
    let state = |room: &Room| {
        let flow = room.world.game().power_flow(&room.world.registry);
        flow.devices[&router].state
    };
    assert_eq!(state(&room), DeviceState::Running);
    let second = End::Inlet {
        gear: router,
        inlet: 1,
    };
    let (cord, _) = room.world.game().plant().link_at(second).unwrap();
    room.world.apply(Command::Disconnect { links: vec![cord] });
    room.world.settle();
    assert_eq!(state(&room), DeviceState::SupplyOverload);
}
