//! Equipment, cables, the technician, power and network, using the base mod.

use opendc_data::defs::{TrayCarries, TrayMount};
use opendc_data::geom::{Axis, Edge};
use opendc_sim::plant::{DeviceState, End, Facing, Fault, LinkSpec, Place, Placement};
use opendc_sim::server::{Design, Goods};
use opendc_sim::{Command, CommandError as E, GameState, Replay};

mod common;
use common::*;

#[test]
fn a_cabled_rack_is_powered_and_online_in_both_regions() {
    for (region, volts_floor) in [("na", 100), ("eu", 200)] {
        let room = room(region);
        let game = room.world.game();
        let power = game.power_flow(&room.world.registry);
        for &device in room.servers.iter().chain([&room.switch]) {
            assert!(power.running(device), "{region}: {:?}", power.devices);
        }
        let circuit = power.circuits[&room.pdu];
        assert!(circuit.live);
        // Watts over volts, at least in rough size.
        assert!(circuit.watts > 50);
        assert!(circuit.peak_ma() < circuit.watts * 1000 / volts_floor + 1);
        let panel = power.panels[0];
        assert_eq!(panel.panel, room.panel);
        assert_eq!(panel.watts, circuit.watts);

        let network = game.network(&room.world.registry);
        for &server in &room.servers {
            assert_eq!(network.online.get(&server), Some(&1000), "{region}");
        }
    }
}

#[test]
fn the_same_commands_give_the_same_game() {
    let room = room("na");
    let replay: Replay = room.world.session.replay();
    assert_eq!(
        &replay.run(&room.world.registry).unwrap(),
        room.world.game()
    );
    let bytes = postcard::to_stdvec(room.world.game()).unwrap();
    let restored: GameState = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(&restored, room.world.game());
}

#[test]
fn a_load_test_draws_more() {
    let mut room = room("na");
    let draw =
        |room: &Room| room.world.game().power_flow(&room.world.registry).circuits[&room.pdu].watts;
    let idle = draw(&room);
    room.world.apply(Command::SetLoadTest {
        gear: room.rack,
        on: true,
    });
    assert!(draw(&room) > idle * 3 / 2);
}

/// Four two-processor servers flat out draw about 2.4 kW: too much for a
/// 15 A breaker at 120 V, and about all that a 20 A one trips on in time.
#[test]
fn an_overloaded_breaker_trips_after_a_while_and_stays_off() {
    let mut world = World::new("na");
    let loan = Command::TakeLoan {
        amount: opendc_sim::Money::from_units(60_000),
    };
    world.session.issue(&world.registry, loan).unwrap();
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 30), (27, 31)],
        kind: id("shelving/steel"),
    });
    world.lay("power_overhead", &run_of(PANEL, RACK_A));
    world.run(DAY);
    world.part("rack/open_42", 1);
    world.part("panel/na_100", 1);
    world.part("pdu/na_120v_20a", 1);
    let design = {
        let preset = &world.registry.server_design[&id("server_design/compute")].spec;
        Design::from_preset(&world.registry, preset).unwrap()
    };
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
    world.place(
        rack,
        Place::Floor {
            tile: RACK_A,
            facing: Facing::PosY,
        },
    );
    world.place(
        panel,
        Place::Wall {
            tile: PANEL,
            side: Facing::NegY,
        },
    );
    let mut gear = servers.clone();
    gear.push(pdu);
    let items =
        world
            .game()
            .plant()
            .plan_mount(&world.registry, world.game().campus(), rack, &gear, &[]);
    world.apply(Command::Install { items });
    let mut feed = LinkSpec::new(
        End::Breaker { panel, slot: 0 },
        End::Input { pdu },
        id("cable/feed"),
    );
    // A breaker bigger than the strip is refused.
    feed.breaker = Some(id("breaker/na_30a_2p"));
    assert_eq!(
        world.refused(Command::Connect {
            links: vec![feed.clone()]
        }),
        E::WrongBreaker
    );
    feed.breaker = Some(id("breaker/na_15a_1p"));
    world.connect(vec![feed]);
    let cords = world
        .game()
        .plant()
        .plan_rack_power(&world.registry, world.game().campus(), rack);
    assert_eq!(cords.len(), 8);
    world.connect(cords);
    world.settle();

    let feed_of = |w: &World| {
        let (n, l) = w.game().plant().link_at(End::Input { pdu }).unwrap();
        (n, l.trip)
    };
    // Idle, they draw little and nothing trips.
    world.run(DAY);
    assert!(!feed_of(&world).1.tripped);
    world.apply(Command::SetLoadTest {
        gear: rack,
        on: true,
    });
    let percent = world.game().power_flow(&world.registry).circuits[&pdu].peak_ma() / 150;
    assert!((120..180).contains(&percent), "{percent}%");
    // It takes a while.
    world.run(3);
    let (feed, trip) = feed_of(&world);
    assert!(!trip.tripped && trip.heat > 0);
    world.run(60);
    assert!(feed_of(&world).1.tripped);
    let power = world.game().power_flow(&world.registry);
    assert!(servers.iter().all(|&s| !power.running(s)));
    // It stays off until it is reset, and trips again if nothing changed.
    world.run(DAY);
    assert!(feed_of(&world).1.tripped);
    world.apply(Command::SetLoadTest {
        gear: rack,
        on: false,
    });
    world.apply(Command::ResetBreaker { link: feed });
    world.run(DAY);
    assert!(!feed_of(&world).1.tripped);
}

#[test]
fn breakers_can_be_switched_off_and_on() {
    let mut room = room("na");
    let feed = room
        .world
        .game()
        .plant()
        .link_at(End::Input { pdu: room.pdu })
        .unwrap()
        .0;
    room.world.apply(Command::SwitchBreaker {
        link: feed,
        on: false,
    });
    let power = room.world.game().power_flow(&room.world.registry);
    assert_eq!(power.devices[&room.switch].state, DeviceState::NoPower);
    assert!(
        room.world
            .game()
            .network(&room.world.registry)
            .online
            .is_empty()
    );
    assert_eq!(
        room.world.refused(Command::ResetBreaker { link: feed }),
        E::NothingToDo
    );
    room.world.apply(Command::SwitchBreaker {
        link: feed,
        on: true,
    });
    assert!(
        room.world
            .game()
            .power_flow(&room.world.registry)
            .running(room.switch)
    );
}

#[test]
fn things_in_use_cannot_be_built_over_or_taken_away() {
    let mut room = room("na");
    let world = &mut room.world;
    assert_eq!(
        world.refused(Command::RemoveFloor {
            area: opendc_data::geom::Rect::new(RACK_A.0, RACK_A.1, 1, 1),
        }),
        E::TraysInTheWay
    );
    assert_eq!(
        world.refused(Command::RemoveTrays {
            tiles: vec![RACK_A],
            mount: TrayMount::Overhead,
            carries: TrayCarries::Data,
        }),
        E::CablesThere
    );
    assert_eq!(
        world.refused(Command::RemoveWalls {
            edges: vec![Edge::new(PANEL.0, PANEL.1, Axis::X)],
        }),
        E::EquipmentThere
    );
    assert_eq!(
        world.refused(Command::RemoveHookup {
            hookup: room.uplink
        }),
        E::CablesThere
    );
    assert_eq!(
        world.refused(Command::Remove {
            gear: vec![room.rack]
        }),
        E::RackNotEmpty
    );
    // Emptied, it all goes back to the store with its cables as spares.
    let mut gear: Vec<u32> = room.servers.clone();
    gear.extend([room.switch, room.pdu, room.panel, room.rack]);
    world.apply(Command::Remove { gear });
    let plant = world.game().plant();
    assert_eq!(plant.links().count(), 0);
    // With the two cooling units that the start gave.
    assert_eq!(plant.stored().count(), 8);
    assert!(plant.spares().map(|(_, n)| n).sum::<u32>() >= 10);
}

#[test]
fn orders_count_against_the_room_in_the_store() {
    let mut world = World::new("na");
    // A 42U cabinet takes 14 of the 24 units there are without shelves.
    world.part("rack/cabinet_42", 1);
    assert_eq!(
        world.refused(Command::OrderParts {
            part: id("rack/cabinet_42"),
            length_m: 0,
            count: 1,
        }),
        E::StorageFull
    );
    assert_eq!(
        world.refused(Command::OrderParts {
            part: id("pdu/eu_32a"),
            length_m: 0,
            count: 1,
        }),
        E::WrongRegion
    );
    assert_eq!(
        world.refused(Command::OrderParts {
            part: id("cable/cat6"),
            length_m: 4,
            count: 1,
        }),
        E::NoCableLength
    );
    // Shelves add room once they are built.
    let capacity = |w: &World| {
        w.game()
            .plant()
            .store_capacity(&w.registry, w.game().campus())
    };
    assert_eq!(capacity(&world), 24);
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 30)],
        kind: id("shelving/steel"),
    });
    assert_eq!(capacity(&world), 24);
    world.settle();
    assert_eq!(capacity(&world), 54);
}

#[test]
fn cable_parts_are_spares_first_and_ordered_when_missing() {
    let mut room = room("na");
    let world = &mut room.world;
    let spec = LinkSpec::new(
        End::Net {
            gear: room.servers[0],
            port: 1,
        },
        End::Net {
            gear: room.switch,
            port: 5,
        },
        id("cable/cat6"),
    );
    let quote = world.game().quote(
        &world.registry,
        &Command::Connect {
            links: vec![spec.clone()],
        },
    );
    assert!(quote.cost.cents() > 0);
    world.connect(vec![spec.clone()]);
    let order = &world.game().shop().orders()[0];
    assert!(order.supplies);
    let number = order.number;
    assert!(matches!(order.lines[0].goods, Goods::Part { .. }));
    assert_eq!(
        world.refused(Command::CancelOrder { number }),
        E::SupplyOrdersFixed
    );
    world.settle();
    let (link, installed) = {
        let (n, l) = world.game().plant().link_at(spec.a).unwrap();
        (n, l.installed)
    };
    assert!(installed);
    // Pulled out, it is a spare, and plugging it back in costs nothing.
    world.apply(Command::Disconnect { links: vec![link] });
    let again = Command::Connect { links: vec![spec] };
    assert_eq!(world.game().quote(&world.registry, &again).cost.cents(), 0);
}

#[test]
fn only_ports_and_cables_that_fit_connect() {
    let mut room = room("na");
    let (server, switch, pdu) = (room.servers[0], room.switch, room.pdu);
    let world = &mut room.world;
    let net = |gear, port| End::Net { gear, port };
    let mut refused = |a, b, cable: &str, modules: &[&str]| {
        let mut spec = LinkSpec::new(a, b, id(&format!("cable/{cable}")));
        spec.modules = modules
            .iter()
            .map(|m| id(&format!("transceiver/{m}")))
            .collect();
        world.refused(Command::Connect { links: vec![spec] })
    };
    // Taken already.
    assert_eq!(
        refused(net(server, 0), net(switch, 7), "cat6", &[]),
        E::PortTaken
    );
    // An RJ45 port takes no DAC and no fiber.
    assert_eq!(
        refused(net(server, 1), net(switch, 7), "dac_10g", &[]),
        E::PortsDoNotMatch
    );
    assert_eq!(
        refused(
            net(server, 1),
            net(switch, 24),
            "om4",
            &["sfpp_sr", "sfpp_sr"]
        ),
        E::PortsDoNotMatch
    );
    // Two ports of one switch.
    assert_eq!(
        refused(net(switch, 5), net(switch, 6), "cat6", &[]),
        E::PortsDoNotMatch
    );
    assert_eq!(
        refused(net(server, 99), net(switch, 7), "cat6", &[]),
        E::NoSuchPort
    );
    assert_eq!(
        refused(
            End::Outlet { pdu, outlet: 7 },
            End::Inlet {
                gear: server,
                inlet: 0
            },
            "cord_c19",
            &[]
        ),
        E::PortTaken
    );
}

#[test]
fn fiber_needs_matching_modules() {
    let mut world = World::new("na");
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 30), (27, 31)],
        kind: id("shelving/steel"),
    });
    world.run(DAY);
    world.part("rack/open_42", 1);
    world.part("switch/ten_48", 2);
    world.settle();
    let rack = world.all("rack/open_42")[0];
    let switches = world.all("switch/ten_48");
    world.place(
        rack,
        Place::Floor {
            tile: RACK_B,
            facing: Facing::PosY,
        },
    );
    for (unit, &gear) in [1, 3].iter().zip(&switches) {
        world.place(gear, Place::Rack { rack, unit: *unit });
    }
    assert_eq!(
        world.refused(Command::Install {
            items: vec![Placement {
                gear: switches[0],
                place: Place::Rack { rack, unit: 9 }
            }]
        }),
        E::NotInStore
    );
    let spec = |cable: &str, modules: &[&str]| {
        let mut spec = LinkSpec::new(
            End::Net {
                gear: switches[0],
                port: 0,
            },
            End::Net {
                gear: switches[1],
                port: 0,
            },
            id(&format!("cable/{cable}")),
        );
        spec.modules = modules
            .iter()
            .map(|m| id(&format!("transceiver/{m}")))
            .collect();
        Command::Connect { links: vec![spec] }
    };
    assert_eq!(world.refused(spec("om4", &[])), E::NeedsModules);
    assert_eq!(
        world.refused(spec("om4", &["sfpp_sr", "sfpp_lr"])),
        E::ModuleMismatch
    );
    assert_eq!(
        world.refused(spec("os2", &["sfpp_sr", "sfpp_sr"])),
        E::ModuleMismatch
    );
    assert_eq!(
        world.refused(spec("om4", &["qsfp28_sr4", "qsfp28_sr4"])),
        E::ModuleDoesNotFit
    );
    world.apply(spec("om4", &["sfpp_sr", "sfpp_sr"]));
    let (_, link) = world.game().plant().links().next().unwrap();
    // Two units apart and some slack.
    assert_eq!((link.length_m, link.route.len()), (1, 0));
    assert_eq!(
        world
            .game()
            .plant()
            .link_speed(&world.registry, world.game().campus(), link),
        Some(10_000)
    );
}

#[test]
fn a_cable_between_racks_follows_the_trays() {
    let mut world = World::new("na");
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 33), (27, 34)],
        kind: id("shelving/steel"),
    });
    world.run(DAY);
    world.part("rack/open_12", 2);
    world.part("switch/gig_24", 2);
    world.settle();
    let racks = world.all("rack/open_12");
    let switches = world.all("switch/gig_24");
    for (&rack, tile) in racks.iter().zip([RACK_A, RACK_B]) {
        world.place(
            rack,
            Place::Floor {
                tile,
                facing: Facing::PosY,
            },
        );
    }
    for (&gear, &rack) in switches.iter().zip(&racks) {
        world.place(gear, Place::Rack { rack, unit: 1 });
    }
    let spec = LinkSpec::new(
        End::Net {
            gear: switches[0],
            port: 0,
        },
        End::Net {
            gear: switches[1],
            port: 0,
        },
        id("cable/cat6"),
    );
    let link = |spec: &LinkSpec| Command::Connect {
        links: vec![spec.clone()],
    };
    assert_eq!(world.refused(link(&spec)), E::NoTray);
    world.lay("data_overhead", &[RACK_A, (22, 31), RACK_B]);
    assert_eq!(world.refused(link(&spec)), E::TrayGap);
    world.lay("data_overhead", &[(23, 31)]);
    // A forced route must have tray all the way too.
    let mut around = spec.clone();
    around.via = vec![(22, 32)];
    assert_eq!(world.refused(link(&around)), E::NoTray);
    world.lay("data_overhead", &[(22, 32), (23, 32)]);
    around.via = vec![(22, 32), (23, 32)];
    let direct = world
        .game()
        .plant()
        .draft(&world.registry, world.game().campus(), &spec)
        .unwrap();
    let forced = world
        .game()
        .plant()
        .draft(&world.registry, world.game().campus(), &around)
        .unwrap();
    assert_eq!(direct.route, run_of(RACK_A, RACK_B));
    assert!(forced.route.contains(&(22, 32)));
    assert!(forced.length_m >= direct.length_m);
    // Three tiles of 0.6 m, two drops of 1.5 m and slack make 5.3 m.
    assert_eq!(direct.length_m, 7);
    world.connect(vec![spec]);
    world.settle();
}

#[test]
fn copper_goes_into_a_cage_through_a_module() {
    let mut room = room("na");
    let world = &mut room.world;
    // The switch's first SFP+ cage follows its 24 copper ports.
    let mut spec = LinkSpec::new(
        End::Net {
            gear: room.servers[0],
            port: 1,
        },
        End::Net {
            gear: room.switch,
            port: 24,
        },
        id("cable/cat6"),
    );
    let connect = |spec: &LinkSpec| Command::Connect {
        links: vec![spec.clone()],
    };
    assert_eq!(world.refused(connect(&spec)), E::PortsDoNotMatch);
    spec.modules = vec![id("transceiver/sfpp_sr")];
    assert_eq!(world.refused(connect(&spec)), E::ModuleMismatch);
    spec.modules = vec![id("transceiver/sfp_t")];
    world.connect(vec![spec.clone()]);
    world.settle();
    let game = world.game();
    let (number, _) = game
        .plant()
        .link_at(End::Net {
            gear: room.switch,
            port: 24,
        })
        .unwrap();
    assert_eq!(
        game.network(&world.registry).links.get(&number),
        Some(&1000)
    );
}

#[test]
fn a_cable_that_no_longer_fits_its_port_has_no_link_and_says_so() {
    let mut room = room("na");
    let world = &mut room.world;
    let server = room.servers[0];
    assert!(
        world
            .game()
            .network(&world.registry)
            .online
            .contains_key(&server)
    );
    // The line's port changes under the cable, as with a new internet plan
    // that is handed over on fiber cages.
    let game = world.game();
    let line = &game.campus().hookup(room.uplink).unwrap().active;
    let plan = line.as_ref().unwrap().plan.clone();
    let handoff = world.registry.utility_plan[&id("utility_plan/palisade_10g")]
        .spec
        .handoff
        .clone();
    world
        .registry
        .utility_plan
        .get_mut(&plan)
        .unwrap()
        .spec
        .handoff = handoff;
    let game = world.game();
    assert!(game.network(&world.registry).online.is_empty());
    let power = game.power_flow(&world.registry);
    let offline = game
        .plant()
        .why_offline(&world.registry, game.campus(), &power, server);
    assert_eq!(
        (offline.fault, offline.at),
        (Fault::WrongCable, room.switch)
    );
}

#[test]
fn an_offline_server_says_what_is_wrong() {
    let mut room = room("na");
    let world = &mut room.world;
    let server = room.servers[0];
    let why = |world: &World| {
        let game = world.game();
        let power = game.power_flow(&world.registry);
        let offline = game
            .plant()
            .why_offline(&world.registry, game.campus(), &power, server);
        (offline.fault, offline.at)
    };
    let end = |gear, port| End::Net { gear, port };
    let uplink = world
        .game()
        .plant()
        .link_at(end(room.switch, 23))
        .unwrap()
        .0;
    world.apply(Command::Disconnect {
        links: vec![uplink],
    });
    world.settle();
    assert_eq!(why(world), (Fault::NoUplink, room.switch));
    let own = world.game().plant().link_at(end(server, 0)).unwrap().0;
    world.apply(Command::Disconnect { links: vec![own] });
    world.settle();
    assert_eq!(why(world), (Fault::NoCable, server));
}

/// Shelving and furniture keep the way they were turned, and turning one that
/// stands costs nothing and needs no new work.
#[test]
fn furniture_keeps_the_way_it_was_turned() {
    let mut world = World::new("na");
    let loan = Command::TakeLoan {
        amount: opendc_sim::Money::from_units(60_000),
    };
    world.session.issue(&world.registry, loan).unwrap();
    let lay = |along_y| Command::LayShelving {
        along_y,
        tiles: vec![(27, 30), (27, 31)],
        kind: id("shelving/steel"),
    };
    world.apply(lay(true));
    world.run(DAY);
    assert!(world.game().campus().shelf((27, 30)).unwrap().along_y);
    let cash = world.game().company().cash;
    world.apply(lay(false));
    let campus = world.game().campus();
    assert!(!campus.shelf((27, 30)).unwrap().along_y);
    assert!(!campus.shelf((27, 31)).unwrap().along_y);
    assert_eq!(campus.shelf((27, 30)).unwrap().todo, 0);
    assert_eq!(world.game().company().cash, cash);
}
