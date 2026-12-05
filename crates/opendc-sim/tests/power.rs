//! The power chain: outages, batteries, transfer switches, generators and
//! fuel.

mod common;

use common::*;
use opendc_data::defs::Service;
use opendc_data::geom::Tile;
use opendc_sim::business::Event;
use opendc_sim::plant::{DeviceState, End, Engine, Facing, Kind, LinkSpec, Place};
use opendc_sim::{Command, CommandError as E, Complexity, GameState, Terms};

/// Cuts every power line for some minutes.
fn cut(game: &mut GameState, minutes: u64) {
    let now = game.tick();
    game.grid_mut()
        .fail_now(&id("provider/brightwater"), Service::Power, now, minutes);
}

fn states(world: &World, game: &GameState, servers: &[u32]) -> Vec<DeviceState> {
    let flow = game.power_flow(&world.registry);
    servers.iter().map(|s| flow.devices[s].state).collect()
}

/// Runs a copy of the game, calling `look` after each minute.
fn minutes(world: &World, game: &mut GameState, count: u64, mut look: impl FnMut(u64, &GameState)) {
    for minute in 1..=count {
        game.step(&world.registry);
        look(minute, game);
    }
}

#[test]
fn an_outage_stops_the_servers_and_they_take_a_while_to_come_back() {
    let room = room("na");
    let (world, servers) = (room.world, room.servers);
    let mut game = world.game().clone();
    assert_eq!(states(&world, &game, &servers), [DeviceState::Running; 2]);
    cut(&mut game, 3);
    game.step(&world.registry);
    assert_eq!(states(&world, &game, &servers), [DeviceState::NoPower; 2]);
    assert_eq!(game.campus().capacity(Service::Power), 0);
    minutes(&world, &mut game, 3, |_, _| {});
    assert_eq!(states(&world, &game, &servers), [DeviceState::Booting; 2]);
    assert!(
        game.business()
            .news()
            .any(|n| n.event == Event::PowerBack && !n.client.is_empty())
    );
    minutes(&world, &mut game, 6, |_, _| {});
    assert_eq!(states(&world, &game, &servers), [DeviceState::Running; 2]);
}

#[test]
fn a_rack_ups_carries_the_load_until_its_battery_is_empty() {
    let room = room_using(options("na"), "pdu/na_ups_120v");
    let (world, servers, pdu) = (room.world, room.servers, room.pdu);
    let mut game = world.game().clone();
    let full = game.power_flow(&world.registry).circuits[&pdu];
    assert!(full.live && !full.on_battery);
    assert_eq!(full.battery_charge, full.battery_capacity);
    cut(&mut game, 120);
    let mut carried = 0;
    minutes(&world, &mut game, 90, |minute, game| {
        if states(&world, game, &servers) == [DeviceState::Running; 2] {
            carried = minute;
        }
    });
    let watts = u64::from(full.watts);
    // For as long as the energy in it lasts.
    let lasts = full.battery_capacity / watts;
    assert!(carried.abs_diff(lasts) <= 2, "{carried} {lasts}");
    assert_eq!(states(&world, &game, &servers), [DeviceState::NoPower; 2]);
    // It fills again once the power is back.
    minutes(&world, &mut game, 31 + 5 * 60, |_, _| {});
    let after = game.power_flow(&world.registry).circuits[&pdu];
    assert_eq!(after.battery_charge, after.battery_capacity);
}

/// A free tile of the company's own land in the open.
fn yard(world: &World, taken: &[Tile]) -> Tile {
    let game = world.game();
    game.campus()
        .owned()
        .find(|&t| {
            game.campus().floor(t).is_none()
                && game.campus().tree(t).is_none()
                && !taken.contains(&t)
                && game.plant().standing_at(t).next().is_none()
        })
        .unwrap()
}

struct Chain {
    world: World,
    servers: Vec<u32>,
    panel: u32,
    ats: u32,
    ups: u32,
    generator: u32,
    tank: u32,
}

/// A room with a transfer switch, a UPS, a generator and a tank, delivered
/// and installed but not wired.
fn chain(complexity: Complexity) -> Chain {
    let mut options = options("na");
    options.complexity = Complexity::Engineer;
    let room = room_with(options);
    let mut world = room.world;
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 32), (27, 33), (27, 34), (27, 35)],
        kind: id("shelving/steel"),
    });
    world.run(DAY);
    for part in ["ats_70", "ups_20", "generator_20", "tank_1000"] {
        world.part(&format!("power_unit/{part}"), 1);
    }
    world.settle();
    if complexity != Complexity::Engineer {
        world.apply(Command::SetComplexity { complexity });
    }
    let [ats, ups, generator, tank] = ["ats_70", "ups_20", "generator_20", "tank_1000"]
        .map(|part| world.all(&format!("power_unit/{part}"))[0]);
    let indoors = |tile| Place::Floor {
        tile,
        facing: Facing::PosY,
    };
    let outdoors = |tile| Place::Yard {
        tile,
        facing: Facing::PosY,
    };
    let first = yard(&world, &[]);
    let second = yard(&world, &[first]);
    world.place(ats, indoors((21, 34)));
    world.place(ups, indoors((23, 34)));
    world.place(generator, outdoors(first));
    world.place(tank, outdoors(second));
    world.settle();
    Chain {
        world,
        servers: room.servers,
        panel: room.panel,
        ats,
        ups,
        generator,
        tank,
    }
}

fn feeder(from: u32, to: u32, input: u8) -> LinkSpec {
    LinkSpec::new(
        End::PowerOut { gear: from },
        End::PowerIn { gear: to, input },
        id("cable/feeder"),
    )
}

#[test]
fn a_generator_takes_over_while_the_ups_bridges_the_gap() {
    let mut c = chain(Complexity::Engineer);
    c.world.connect(vec![
        feeder(c.generator, c.ats, 1),
        feeder(c.ats, c.ups, 0),
        feeder(c.ups, c.panel, 0),
    ]);
    c.world.apply(Command::OrderFuel { litres: 500 });
    assert_eq!(
        c.world.refused(Command::OrderFuel { litres: 100 }),
        E::FuelOnTheWay
    );
    c.world.run(DAY + 1);
    c.world.settle();
    let world = c.world;
    let mut game = world.game().clone();
    assert_eq!(game.plant().fuel().level_ml, 500_000);
    assert!(game.business().today().fuel.cents() > 0 || game.history().count() > 0);
    cut(&mut game, 120);
    let mut on_battery = 0;
    minutes(&world, &mut game, 110, |minute, game| {
        assert_eq!(
            states(&world, game, &c.servers),
            [DeviceState::Running; 2],
            "minute {minute}"
        );
        if game.power_flow(&world.registry).units[&c.ups].on_battery {
            on_battery += 1;
        }
    });
    assert!((1..=4).contains(&on_battery), "{on_battery}");
    let flow = game.power_flow(&world.registry);
    assert_eq!(flow.utility_watts, 0);
    assert!(flow.units[&c.generator].watts > 0);
    let burnt = 500_000 - game.plant().fuel().level_ml;
    // A 20 kW set at light load burns a litre or two an hour.
    assert!((1_000..6_000).contains(&burnt), "{burnt}");
    // The utility returns: the switch goes back and the engine stops.
    minutes(&world, &mut game, 30, |_, game| {
        assert_eq!(states(&world, game, &c.servers), [DeviceState::Running; 2]);
    });
    let gear = |id| game.plant().item(id).unwrap();
    assert!(!gear(c.ats).energy.standby);
    assert_eq!(gear(c.generator).energy.engine, Engine::Off);
    assert!(game.power_flow(&world.registry).utility_watts > 0);
}

#[test]
fn without_fuel_a_generator_does_nothing() {
    let mut c = chain(Complexity::Engineer);
    c.world.connect(vec![
        feeder(c.generator, c.ats, 1),
        feeder(c.ats, c.panel, 0),
    ]);
    c.world.settle();
    let mut game = c.world.game().clone();
    cut(&mut game, 60);
    minutes(&c.world, &mut game, 10, |_, _| {});
    assert_eq!(
        states(&c.world, &game, &c.servers),
        [DeviceState::NoPower; 2]
    );
}

#[test]
fn each_part_of_the_chain_feeds_only_what_comes_after_it() {
    let mut c = chain(Complexity::Engineer);
    for wrong in [
        feeder(c.generator, c.panel, 0),
        feeder(c.generator, c.ups, 0),
        feeder(c.ups, c.ats, 0),
        feeder(c.ats, c.ats, 0),
        feeder(c.tank, c.panel, 0),
        feeder(c.ats, c.ups, 1),
    ] {
        let error = c.world.refused(Command::Connect { links: vec![wrong] });
        assert_eq!(error, E::PortsDoNotMatch);
    }
    // Heavy outdoor gear stays outdoors, and the rest indoors.
    let tile = yard(&c.world, &[]);
    assert_eq!(
        c.world.refused(Command::Move {
            gear: c.ups,
            place: Place::Yard {
                tile,
                facing: Facing::PosY,
            },
        }),
        E::NeedsFloor
    );
    assert_eq!(
        c.world.refused(Command::Move {
            gear: c.tank,
            place: Place::Floor {
                tile: (25, 34),
                facing: Facing::PosY,
            },
        }),
        E::NeedsYard
    );
}

#[test]
fn at_the_technician_level_the_chain_wires_itself() {
    let mut c = chain(Complexity::Technician);
    c.world.run(DAY);
    c.world.settle();
    let plant = c.world.game().plant();
    let from = |gear, input| {
        plant
            .link_at(End::PowerIn { gear, input })
            .map(|(_, l)| l.a)
    };
    let out = |gear| Some(End::PowerOut { gear });
    assert_eq!(from(c.ats, 1), out(c.generator));
    assert_eq!(from(c.ups, 0), out(c.ats));
    assert_eq!(from(c.panel, 0), out(c.ups));
    assert_eq!(from(c.ats, 0), None);
}

#[test]
fn at_the_expert_level_a_feeder_indoors_needs_a_tray() {
    let mut c = chain(Complexity::Expert);
    let error = c.world.refused(Command::Connect {
        links: vec![feeder(c.ats, c.ups, 0)],
    });
    assert_eq!(error, E::NoTray);
    // A run out to the yard is buried.
    c.world.connect(vec![feeder(c.generator, c.ats, 1)]);
}

#[test]
fn a_second_panel_may_hang_beside_the_first() {
    let mut room = room("na");
    room.world.part("panel/na_100", 1);
    room.world.settle();
    let second = *room.world.all("panel/na_100").last().unwrap();
    room.world.place(
        second,
        Place::Wall {
            tile: (23, 29),
            side: Facing::NegY,
        },
    );
    room.world.settle();
    let flow = room.world.game().power_flow(&room.world.registry);
    assert_eq!(flow.panels.len(), 2);
    assert!(flow.panels.iter().all(|p| p.live));
    assert!(matches!(
        room.world.game().plant().item(second).map(|g| &g.kind),
        Some(Kind::Panel(_))
    ));
}

#[test]
fn lines_fail_a_few_times_a_year_and_never_in_the_first_month() {
    let mut options = options("na");
    options.terms = Terms::default();
    let world = World::with(options);
    let mut game = world.game().clone();
    let (mut early, mut power, mut lines) = (false, 0u32, 0u32);
    let (mut was_down, mut was_off) = (false, false);
    for minute in 0..3 * 365 * DAY {
        game.step(&world.registry);
        let down = game.campus().capacity(Service::Power) == 0;
        let off = game.campus().capacity(Service::Internet) == 0;
        early |= minute < 29 * DAY && (down || off);
        power += u32::from(down && !was_down);
        lines += u32::from(off && !was_off);
        (was_down, was_off) = (down, off);
    }
    assert!(!early);
    // About two a year for the power line, and several for the cheap one.
    assert!((2..=12).contains(&power), "{power}");
    assert!((8..=40).contains(&lines), "{lines}");
}
