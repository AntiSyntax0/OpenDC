//! Routers: what needs one to get online, what older equipment is excused, and
//! how much each can carry.

mod common;

use common::*;
use opendc_data::Registry;
use opendc_sim::business::terms_from_template;
use opendc_sim::plant::Kind;
use opendc_sim::plant::{End, Fault, LinkSpec, Place};
use opendc_sim::{Command, CommandError as E, Complexity, GameState, Skill, Terms, decode};

/// The shared room, where routers are needed: a switch with two servers,
/// cabled straight to the internet line.
fn strict() -> Room {
    let mut options = options("na");
    options.terms = Terms {
        router_rule: true,
        ..options.terms
    };
    room_with(options)
}

fn why(room: &Room, gear: u32) -> (Fault, u32) {
    let game = room.world.game();
    let registry = &room.world.registry;
    let power = game.power_flow(registry);
    let why = game
        .plant()
        .why_offline(registry, game.campus(), &power, gear);
    (why.fault, why.at)
}

fn online(room: &Room, gear: u32) -> bool {
    room.world
        .game()
        .network(&room.world.registry)
        .online
        .contains_key(&gear)
}

fn cable(a: (u32, u16), b: End) -> LinkSpec {
    LinkSpec::new(
        End::Net {
            gear: a.0,
            port: a.1,
        },
        b,
        id("cable/cat6"),
    )
}

fn port(gear: u32, port: u16) -> End {
    End::Net { gear, port }
}

/// Buys a router, mounts it above the switch and plugs it in.
fn add_router(room: &mut Room) -> u32 {
    room.world.part("switch/wren_r4", 1);
    room.world.settle();
    let router = room.world.all("switch/wren_r4")[0];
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
    router
}

/// Moves the switch's line to the router and hangs the switch off it.
fn route(room: &mut Room, router: u32) {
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
}

#[test]
fn new_equipment_gets_online_only_through_a_router_on_the_line() {
    let mut room = strict();
    let (switch, server) = (room.switch, room.servers[0]);
    assert!(!online(&room, switch) && !online(&room, server));
    assert_eq!(why(&room, switch), (Fault::NoRouter, switch));
    assert_eq!(why(&room, server), (Fault::NoRouter, switch));
    let router = add_router(&mut room);
    route(&mut room, router);
    let network = room.world.game().network(&room.world.registry);
    assert_eq!(network.toward[&router].1, None);
    assert_eq!(network.toward[&switch].1, Some(router));
    for &server in &room.servers {
        assert_eq!(network.online[&server], 1000);
    }
}

#[test]
fn a_router_behind_a_switch_is_no_way_in() {
    let mut room = strict();
    let router = add_router(&mut room);
    // The line stays in the switch, with the router hung off it.
    let switch = room.switch;
    room.world
        .connect(vec![cable((switch, 5), port(router, 1))]);
    room.world.settle();
    assert!(!online(&room, router) && !online(&room, room.servers[0]));
    assert_eq!(why(&room, router), (Fault::NoRouter, switch));
}

#[test]
fn a_sandbox_without_the_rule_needs_no_router() {
    let room = room("na");
    assert!(!room.world.game().plant().router_rule());
    assert!(online(&room, room.servers[0]));
}

/// Does something to a game that was loaded.
fn issue(registry: &Registry, game: &mut GameState, command: Command) {
    game.apply(registry, &command)
        .unwrap_or_else(|e| panic!("{command:?}: {e:?}"));
}

/// Passes time until all that is ordered and queued is done.
fn settle(registry: &Registry, game: &mut GameState) {
    for _ in 0..60 * DAY {
        let idle = game.shop().orders().is_empty() && game.plant().jobs().next().is_none();
        if idle {
            return;
        }
        game.step(registry);
    }
    panic!("never settled");
}

/// Mounts a piece of gear from the store and plugs its power in.
fn mount(registry: &Registry, game: &mut GameState, rack: u32, gear: u32, unit: u8) {
    let place = Place::Rack { rack, unit };
    let items = vec![opendc_sim::plant::Placement { gear, place }];
    issue(registry, game, Command::Install { items });
    settle(registry, game);
    let links = game.plant().plan_rack_power(registry, game.campus(), rack);
    issue(registry, game, Command::Connect { links });
    settle(registry, game);
}

fn newest(game: &GameState, wanted: impl Fn(&Kind) -> bool) -> u32 {
    game.plant()
        .gear()
        .filter(|(_, g)| wanted(&g.kind))
        .map(|(n, _)| n)
        .max()
        .unwrap()
}

#[test]
fn older_equipment_goes_on_working_and_new_equipment_needs_a_router() {
    // A save from before routers, with a working room in it.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves/25.sav");
    let registry = registry();
    let loaded = decode(&registry, &std::fs::read(path).unwrap()).unwrap();
    let mut game = loaded.game;
    let old: Vec<u32> = game
        .plant()
        .gear()
        .filter(|(_, g)| g.kind.is_device() && g.installed)
        .map(|(n, _)| n)
        .collect();
    let online = game.network(&registry);
    assert!(
        old.iter().all(|g| online.online.contains_key(g)),
        "{online:?}"
    );
    assert!(game.plant().router_rule() && game.plant().has_exempt());
    for (id, gear) in game.plant().gear() {
        assert!(gear.exempt);
        assert!(!game.plant().needs_router(id));
        assert_eq!(game.plant().capacity_limit(&registry, id), None);
    }
    // With no router, bringing it all under the rules would cut it off.
    let adopt = Command::AdoptNetworkRules;
    assert_eq!(game.quote(&registry, &adopt).error, Some(E::WouldGoOffline));

    let switch = newest(&game, |k| matches!(k, Kind::Switch(_)));
    let rack = game.plant().rack_of(switch).unwrap();
    let uplink = game
        .plant()
        .links()
        .find(|(_, l)| matches!(l.b, End::Uplink { .. }))
        .map(|(n, l)| (n, l.b))
        .unwrap();

    // A new server on the old switch waits for a router.
    let design = web(&registry);
    let command = Command::OrderServers {
        name: "New".into(),
        design,
        count: 1,
    };
    issue(&registry, &mut game, command);
    settle(&registry, &mut game);
    let server = newest(&game, |k| matches!(k, Kind::Server { .. }));
    assert!(!game.plant().item(server).unwrap().exempt);
    mount(&registry, &mut game, rack, server, 20);
    let links = vec![cable((server, 0), port(switch, 10))];
    issue(&registry, &mut game, Command::Connect { links });
    settle(&registry, &mut game);
    let network = game.network(&registry);
    assert!(!network.online.contains_key(&server));
    assert!(old.iter().all(|g| network.online.contains_key(g)));
    let power = game.power_flow(&registry);
    let why = game
        .plant()
        .why_offline(&registry, game.campus(), &power, server);
    assert_eq!((why.fault, why.at), (Fault::NoRouter, switch));

    // With a router between the line and the old switch, all is online.
    let command = Command::OrderParts {
        part: id("switch/wren_r4"),
        length_m: 0,
        count: 1,
    };
    issue(&registry, &mut game, command);
    settle(&registry, &mut game);
    let router = newest(&game, |k| matches!(k, Kind::Switch(_)));
    mount(&registry, &mut game, rack, router, 30);
    let command = Command::Disconnect {
        links: vec![uplink.0],
    };
    issue(&registry, &mut game, command);
    let links = vec![
        cable((router, 0), uplink.1),
        cable((switch, 23), port(router, 1)),
    ];
    issue(&registry, &mut game, Command::Connect { links });
    settle(&registry, &mut game);
    let network = game.network(&registry);
    assert!(network.online.contains_key(&server));
    assert!(old.iter().all(|g| network.online.contains_key(g)));
    // The old equipment is still excused, wherever it has been moved.
    assert!(game.plant().item(switch).unwrap().exempt);

    // Now all of it can come under the rules, and stays online.
    issue(&registry, &mut game, adopt.clone());
    assert!(!game.plant().has_exempt());
    assert!(game.plant().capacity_limit(&registry, switch).is_some());
    let network = game.network(&registry);
    assert!(old.iter().all(|g| network.online.contains_key(g)));
    assert_eq!(game.quote(&registry, &adopt).error, Some(E::NothingToDo));
}

#[test]
fn the_levels_include_one_for_the_network() {
    let mut room = room("na");
    room.world.apply(Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Expert,
    });
    assert_eq!(
        room.world.game().level_of(Skill::Network),
        Complexity::Expert
    );
    assert_eq!(
        room.world.game().level_of(Skill::Cabling),
        Complexity::Engineer
    );
}

/// A room selling web hosting through a router of the capacity given. Gives the
/// most any client was slowed, and the most the router had to pass.
fn busy(router_gbps: u32) -> (u8, u64) {
    let mut room = strict();
    let router = add_router(&mut room);
    route(&mut room, router);
    let part = id("switch/wren_r4");
    let spec = room.world.registry.switch.get_mut(&part).unwrap();
    spec.spec.item.capacity_gbps = Some(router_gbps);
    let server = room.servers[0];
    let world = &mut room.world;
    world.apply(Command::CreatePool {
        name: "Web".into(),
        system: id("os/porchlight"),
    });
    let pool = world.game().business().pools().last().unwrap().number;
    world.apply(Command::AssignServer {
        gear: server,
        pool: Some(pool),
    });
    let template = id("plan_template/web_10");
    let mut terms = terms_from_template(&world.registry, &template).unwrap();
    terms.pool = Some(pool);
    world.apply(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    let (mut slowed, mut passed) = (0, 0);
    for _ in 0..30 * 24 {
        world.run(60);
        let business = world.game().business();
        let worst = business.clients().map(|c| c.slow_hours).max();
        slowed = slowed.max(worst.unwrap_or(0));
        if let Some(load) = business.traffic().devices.get(&router) {
            passed = passed.max(load.kbps);
        }
    }
    (slowed, passed)
}

#[test]
fn a_router_asked_for_too_much_slows_the_clients_behind_it() {
    // The cables and the internet plan are the same both times, so only the
    // router differs. No shop sells one with no capacity at all, but it is
    // the one sure way to ask too much with a handful of clients.
    let (roomy, passed) = busy(100);
    let (none, _) = busy(0);
    assert!(passed > 0);
    assert_eq!(roomy, 0);
    assert!(none > 0);
}

#[test]
fn switches_are_limited_to_their_capacity_and_routers_are_too() {
    let mut room = strict();
    let router = add_router(&mut room);
    route(&mut room, router);
    let plant = room.world.game().plant();
    let registry = &room.world.registry;
    // A switch that says nothing keeps up with all its ports, both ways.
    assert_eq!(
        plant.capacity_limit(registry, room.switch).map(|c| c.0),
        Some(128_000)
    );
    assert_eq!(
        plant.capacity_limit(registry, router),
        Some((12_000, 3_000))
    );
    room.world.run(DAY);
    let traffic = room.world.game().business().traffic();
    assert_eq!(traffic.devices[&router].capacity_mbps, 12_000);
    assert!(traffic.devices.contains_key(&room.switch));
}
