//! Firewall rule lists, managed firewalls, clients who require a firewall,
//! DHCP pools and static addresses, break-ins on servers and switches, and
//! holes in the systems of servers.

mod common;

use common::*;
use opendc_sim::business::{ClientState, Event, FirewallTrouble, Oversell, terms_from_template};
use opendc_sim::plant::{
    End, Fault, LinkSpec, MOST_RULES, NetService, Place, Rule, SHARED_VLAN, Subnet, VlanFault,
    VlanPurpose, on_guard,
};
use opendc_sim::{Command, CommandError as E, Complexity, GameState, Skill, TICKS_PER_DAY, Terms};

const DAY: u64 = TICKS_PER_DAY as u64;

/// The shared room with a router on the line and the switch behind it by the
/// router's port 1.
fn routed(level: Complexity) -> (Room, u32) {
    let mut options = options("eu");
    options.terms = Terms {
        router_rule: true,
        unlimited_money: true,
        all_unlocked: true,
        ..options.terms
    };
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

/// Puts a firewall between the router and the switch.
fn add_firewall(room: &mut Room, router: u32, part: &str) -> u32 {
    let firewall = mounted(room, part, 28);
    let (cable, _) = room
        .world
        .game()
        .plant()
        .link_at(port(room.switch, 23))
        .unwrap();
    room.world.apply(Command::Disconnect { links: vec![cable] });
    let switch = room.switch;
    join(
        room,
        vec![
            ((firewall, 0), port(router, 1)),
            ((switch, 23), port(firewall, 1)),
        ],
    );
    firewall
}

fn online(game: &GameState, registry: &opendc_data::Registry, gear: u32) -> bool {
    game.network(registry).online.contains_key(&gear)
}

fn rule(vlan: Option<u16>, service: Option<NetService>, allow: bool) -> Rule {
    Rule {
        vlan,
        service,
        allow,
    }
}

fn days(game: &mut GameState, registry: &opendc_data::Registry, n: u64) {
    for _ in 0..n * DAY {
        game.step(registry);
    }
}

fn news(game: &GameState, event: Event) -> usize {
    game.business().news().filter(|n| n.event == event).count()
}

/// The routed room selling virtual servers and web hosting, run until it has
/// clients.
fn selling(level: Complexity) -> (Room, u32, Vec<u32>) {
    let (mut room, router) = routed(level);
    let servers = room.servers.clone();
    let world = &mut room.world;
    let mut pools = Vec::new();
    for (name, system) in [("Virtual", "trestle"), ("Web", "porchlight")] {
        world.apply(Command::CreatePool {
            name: name.into(),
            system: id(&format!("os/{system}")),
        });
        pools.push(world.game().business().pools().last().unwrap().number);
    }
    world.apply(Command::SetOversell {
        pool: pools[0],
        oversell: Oversell {
            cpu: 300,
            memory: 100,
            disk: 150,
        },
    });
    for (&server, &pool) in servers.iter().zip(&pools) {
        world.apply(Command::AssignServer {
            gear: server,
            pool: Some(pool),
        });
    }
    for (name, pool) in [("vps_small", pools[0]), ("web_10", pools[1])] {
        let mut terms =
            terms_from_template(&world.registry, &id(&format!("plan_template/{name}"))).unwrap();
        terms.pool = Some(pool);
        world.apply(Command::SavePlan {
            number: None,
            terms: Box::new(terms),
            keep_old_prices: false,
        });
    }
    world.run(40 * DAY);
    let clients: Vec<u32> = world
        .game()
        .business()
        .clients()
        .filter(|c| c.state == ClientState::Active && c.host.is_some())
        .map(|c| c.number)
        .collect();
    assert!(!clients.is_empty());
    (room, router, clients)
}

#[test]
fn a_rule_that_denies_a_service_cuts_its_machine_off_and_says_why() {
    let (mut room, router) = routed(Complexity::Engineer);
    let (web, other) = (room.servers[0], room.servers[1]);
    let registry = room.world.registry.clone();
    let mut game = room.world.game().clone();
    game.plant_mut().pretend_service(web, NetService::Web);
    // The automatic list lets it through and is on its guard.
    assert!(game.plant().rules_automatic(router));
    let auto = game.plant().rules_of(router).into_owned();
    assert!(on_guard(&auto));
    assert!(auto.contains(&rule(Some(SHARED_VLAN), Some(NetService::Web), true)));
    assert!(online(&game, &registry, web));
    // Web traffic denied: the web server is cut off, the other is not.
    let deny = Command::SetRules {
        gear: router,
        rules: Some(vec![rule(None, Some(NetService::Web), false)]),
    };
    game.apply(&registry, &deny).unwrap();
    assert_eq!(game.apply(&registry, &deny).unwrap_err(), E::NothingToDo);
    let network = game.network(&registry);
    assert!(!network.online.contains_key(&web));
    assert!(network.online.contains_key(&other));
    assert_eq!(
        network.vlan_faults[&web],
        VlanFault::Denied {
            device: router,
            rule: 0
        }
    );
    let power = game.power_flow(&registry);
    let why = game
        .plant()
        .why_offline(&registry, game.campus(), &power, web);
    assert_eq!(why.fault, Fault::RuleDenied);
    // The first rule that fits counts.
    game.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: Some(vec![
                rule(Some(SHARED_VLAN), Some(NetService::Web), true),
                rule(None, Some(NetService::Web), false),
            ]),
        },
    )
    .unwrap();
    assert!(online(&game, &registry, web));
    // A rule for another service, or another VLAN, does not touch it.
    game.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: Some(vec![rule(None, Some(NetService::Mail), false)]),
        },
    )
    .unwrap();
    assert!(online(&game, &registry, web));
    // Back to the automatic list.
    game.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: None,
        },
    )
    .unwrap();
    assert!(game.plant().rules_automatic(router));
    assert!(online(&game, &registry, web));
    let _ = &mut room;
}

#[test]
fn rule_lists_are_kept_to_routers_and_firewalls_and_the_levels() {
    let (mut room, router) = routed(Complexity::Engineer);
    let switch = room.switch;
    let set = |gear, rules| Command::SetRules { gear, rules };
    assert_eq!(room.world.refused(set(switch, Some(vec![]))), E::NoRuleList);
    assert_eq!(
        room.world
            .refused(set(router, Some(vec![rule(Some(77), None, true)]))),
        E::UnknownVlan
    );
    let many = vec![rule(None, None, true); MOST_RULES + 1];
    assert_eq!(room.world.refused(set(router, Some(many))), E::TooManyRules);
    // A list of the player's own, then the technician's level keeps its own.
    room.world.apply(set(router, Some(vec![])));
    assert!(!on_guard(&room.world.game().plant().rules_of(router)));
    set_level(&mut room, Complexity::Technician);
    assert!(room.world.game().plant().rules_automatic(router));
    assert!(on_guard(&room.world.game().plant().rules_of(router)));
    assert_eq!(room.world.refused(set(router, None)), E::NetworkNotEngineer);
}

#[test]
fn a_list_that_is_not_on_its_guard_lets_holes_be_used() {
    let (room, router) = routed(Complexity::Engineer);
    let registry = room.world.registry.clone();
    let switch = room.switch;
    let mut guarded = room.world.game().clone();
    // With the automatic list in front of it, the switch is safe.
    let network = guarded.network(&registry);
    assert!(guarded.plant().is_shielded(&registry, &network, switch));
    let mut open = guarded.clone();
    open.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: Some(vec![rule(None, Some(NetService::Web), false)]),
        },
    )
    .unwrap();
    let network = open.network(&registry);
    assert!(!open.plant().is_shielded(&registry, &network, switch));
    // The router has nothing in front of it, so it is patched in both; only
    // the switch behind it is left to the router's rules.
    for game in [&mut guarded, &mut open] {
        game.business_mut().pretend_hole(1);
        game.apply(&registry, &Command::PatchDevice { gear: router })
            .unwrap();
        days(game, &registry, 2);
    }
    assert_eq!(news(&guarded, Event::Breach), 0);
    assert_eq!(news(&open, Event::Breach), 1);
}

#[test]
fn abuse_passes_a_router_whose_rules_let_everything_through() {
    let (room, router, clients) = selling(Complexity::Engineer);
    let registry = room.world.registry.clone();
    let client = clients[0];
    let mut guarded = room.world.game().clone();
    let mut open = guarded.clone();
    open.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: Some(vec![rule(None, None, true)]),
        },
    )
    .unwrap();
    for game in [&mut guarded, &mut open] {
        game.business_mut().pretend_abuse(client);
        days(game, &registry, 1);
    }
    assert!(guarded.business().abuse().all(|(c, _)| c != client));
    assert!(open.business().abuse().any(|(c, _)| c == client));
}

#[test]
fn the_automatic_list_follows_what_clients_buy() {
    let (room, router, clients) = selling(Complexity::Engineer);
    let game = room.world.game();
    let plant = game.plant();
    // A web host and a virtual server host, each let through.
    let services: Vec<NetService> = plant.services().map(|(_, s)| s).collect();
    assert!(!services.is_empty());
    let rules = plant.rules_of(router);
    for service in services {
        assert!(
            rules.iter().any(|r| r.allow && r.service == Some(service)),
            "{service:?}"
        );
    }
    assert!(on_guard(&rules));
    // Nobody is cut off by it.
    let network = game.network(&room.world.registry);
    for client in clients {
        let host = game.business().client(client).unwrap().host.unwrap();
        assert!(network.online.contains_key(&host));
    }
}

#[test]
fn a_client_who_requires_a_firewall_is_upset_without_one() {
    let (mut room, router, clients) = selling(Complexity::Engineer);
    let registry = room.world.registry.clone();
    let client = clients[0];
    let mut game = room.world.game().clone();
    game.business_mut().pretend_needs_firewall(client);
    let network = game.network(&registry);
    let troubles = game
        .business()
        .firewall_troubles(&registry, game.plant(), &network);
    assert_eq!(troubles.get(&client), Some(&FirewallTrouble::Missing));
    // A day costs them, against the same day without the need.
    let mut calm = room.world.game().clone();
    days(&mut game, &registry, 1);
    days(&mut calm, &registry, 1);
    let feel = |g: &GameState| g.business().client(client).map(|c| c.satisfaction);
    assert!(
        feel(&game) < feel(&calm),
        "{:?} {:?}",
        feel(&game),
        feel(&calm)
    );
    // With a firewall between the router and the switch, they are content.
    let firewall = add_firewall(&mut room, router, "switch/tern_fw1");
    let mut game = room.world.game().clone();
    game.business_mut().pretend_needs_firewall(client);
    let network = game.network(&registry);
    assert!(network.online.contains_key(&firewall));
    let troubles = game
        .business()
        .firewall_troubles(&registry, game.plant(), &network);
    assert!(!troubles.contains_key(&client));
}

#[test]
fn shoppers_of_a_kind_that_requires_firewalls_hold_to_it() {
    let mut room = room("na");
    for segment in room.world.registry.segment.values_mut() {
        segment.spec.firewall_percent = 100;
    }
    let servers = room.servers.clone();
    let w = &mut room.world;
    w.apply(Command::CreatePool {
        name: "Web".into(),
        system: id("os/porchlight"),
    });
    let pool = w.game().business().pools().last().unwrap().number;
    for server in servers {
        w.apply(Command::AssignServer {
            gear: server,
            pool: Some(pool),
        });
    }
    let mut terms = terms_from_template(&w.registry, &id("plan_template/web_10")).unwrap();
    terms.pool = Some(pool);
    w.apply(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    w.run(30 * DAY);
    let business = w.game().business();
    assert!(business.clients().count() > 0);
    assert!(business.clients().all(|c| c.terms.needs_firewall));
    // The plan itself never requires it.
    assert!(business.plans().iter().all(|p| !p.terms.needs_firewall));
}

#[test]
fn a_managed_firewall_needs_room_on_a_firewall_in_front() {
    let (mut room, router, clients) = selling(Complexity::Engineer);
    let mut registry = room.world.registry.clone();
    let addon = id("addon/managed_firewall");
    let client = clients[0];
    let trouble = |game: &GameState, registry: &opendc_data::Registry| {
        let network = game.network(registry);
        game.business()
            .firewall_troubles(registry, game.plant(), &network)
            .get(&client)
            .copied()
    };
    // No firewall at all.
    let mut game = room.world.game().clone();
    game.business_mut().pretend_addon(client, addon.clone());
    assert_eq!(trouble(&game, &registry), Some(FirewallTrouble::NoDevice));
    // A firewall with room protects them, and holds off an attack it can
    // filter, without the filtering fee.
    let firewall = add_firewall(&mut room, router, "switch/tern_fw1");
    let mut game = room.world.game().clone();
    game.business_mut().pretend_addon(client, addon.clone());
    assert_eq!(trouble(&game, &registry), None);
    let network = game.network(&registry);
    assert!(
        game.business()
            .managed_protects(&registry, game.plant(), &network, client)
    );
    game.business_mut().pretend_attack(client, 1000, 2);
    let reach = game.business().reach(game.plant(), &registry, &network);
    assert_eq!(reach.down, None);
    // Asked for more than it filters, it does not protect.
    registry.addon.get_mut(&addon).unwrap().spec.firewall_mbps = 5000;
    assert_eq!(
        trouble(&game, &registry),
        Some(FirewallTrouble::Short {
            device: firewall,
            asked: 5000
        })
    );
    let network = game.network(&registry);
    let reach = game.business().reach(game.plant(), &registry, &network);
    assert_eq!(reach.down, Some(client));
}

/// The routed room at the expert level, with the servers in VLAN 10 and a
/// block of 16 for it.
fn addressed() -> (Room, Subnet) {
    let (mut room, _) = routed(Complexity::Expert);
    room.world.apply(Command::CreateVlan {
        number: 10,
        name: "Ten".into(),
        purpose: VlanPurpose::Shared,
    });
    let switch = room.switch;
    for &server in &room.servers.clone() {
        let cable = room.world.game().network(&room.world.registry).toward[&server].0;
        let link = room.world.game().plant().link(cable).unwrap();
        let End::Net { port, .. } = [link.a, link.b]
            .into_iter()
            .find(|e| e.gear() == Some(switch))
            .unwrap()
        else {
            panic!();
        };
        room.world.apply(Command::SetPortVlan {
            gear: switch,
            port,
            vlan: Some(10),
        });
    }
    let block = Subnet {
        net: 10 << 24 | 10 << 8,
        prefix: 28,
    };
    room.world.apply(Command::SetVlanRange {
        vlan: 10,
        range: Some(block),
    });
    (room, block)
}

#[test]
fn a_dhcp_pool_that_is_used_up_cuts_off_the_machines_beyond_it() {
    let (mut room, block) = addressed();
    let registry = room.world.registry.clone();
    let servers = room.servers.clone();
    let (first, _) = block.hosts();
    assert!(
        servers
            .iter()
            .all(|&s| online(room.world.game(), &registry, s))
    );
    // A pool of one address.
    room.world.apply(Command::SetDhcpPool {
        vlan: 10,
        pool: Some((first, first)),
    });
    let network = room.world.game().network(&registry);
    assert!(network.online.contains_key(&servers[0]));
    assert_eq!(
        network.vlan_faults[&servers[1]],
        VlanFault::PoolFull { vlan: 10, size: 1 }
    );
    // A static address outside the pool brings it back.
    room.world.apply(Command::SetStaticAddress {
        gear: servers[1],
        address: Some(first + 5),
    });
    assert!(online(room.world.game(), &registry, servers[1]));
    // Bad pools and addresses are refused.
    assert_eq!(
        room.world.refused(Command::SetDhcpPool {
            vlan: 10,
            pool: Some((first + 4, first)),
        }),
        E::BadAddress
    );
    assert_eq!(
        room.world.refused(Command::SetStaticAddress {
            gear: servers[0],
            address: Some(1),
        }),
        E::BadAddress
    );
    assert_eq!(
        room.world.refused(Command::SetDhcpPool {
            vlan: SHARED_VLAN,
            pool: None,
        }),
        E::NoRange
    );
}

#[test]
fn static_addresses_that_clash_are_problems() {
    let (mut room, block) = addressed();
    let registry = room.world.registry.clone();
    let servers = room.servers.clone();
    let (first, _) = block.hosts();
    room.world.apply(Command::SetDhcpPool {
        vlan: 10,
        pool: Some((first, first + 3)),
    });
    // The same address twice: the second is cut off.
    for &server in &servers {
        room.world.apply(Command::SetStaticAddress {
            gear: server,
            address: Some(first + 8),
        });
    }
    let network = room.world.game().network(&registry);
    assert!(network.online.contains_key(&servers[0]));
    assert_eq!(
        network.vlan_faults[&servers[1]],
        VlanFault::SameAddress {
            vlan: 10,
            with: Some(servers[0])
        }
    );
    // Inside the pool is a clash too.
    room.world.apply(Command::SetStaticAddress {
        gear: servers[1],
        address: Some(first + 1),
    });
    let network = room.world.game().network(&registry);
    assert_eq!(
        network.vlan_faults[&servers[1]],
        VlanFault::SameAddress {
            vlan: 10,
            with: None
        }
    );
    let power = room.world.game().power_flow(&registry);
    let why = room.world.game().plant().why_offline(
        &registry,
        room.world.game().campus(),
        &power,
        servers[1],
    );
    assert_eq!(why.fault, Fault::BadAddress);
}

#[test]
fn the_engineer_has_no_pools_or_static_addresses() {
    let (mut room, _) = routed(Complexity::Engineer);
    let server = room.servers[0];
    assert_eq!(
        room.world.refused(Command::SetStaticAddress {
            gear: server,
            address: Some(10 << 24 | 2),
        }),
        E::NetworkNotExpert
    );
    assert_eq!(
        room.world.refused(Command::SetDhcpPool {
            vlan: SHARED_VLAN,
            pool: None,
        }),
        E::NetworkNotExpert
    );
}

#[test]
fn a_hole_in_a_server_system_needs_a_patch_and_a_restart() {
    let (room, router, clients) = selling(Complexity::Engineer);
    let registry = room.world.registry.clone();
    let host = room
        .world
        .game()
        .business()
        .client(clients[0])
        .unwrap()
        .host
        .unwrap();
    let system = room
        .world
        .game()
        .business()
        .server_os(host)
        .unwrap()
        .clone();
    // With the router on its guard, the hole is not used.
    let mut guarded = room.world.game().clone();
    let number = guarded
        .business_mut()
        .pretend_server_hole(system.clone(), 2);
    assert_eq!(
        guarded.business().open_holes(guarded.plant(), host),
        [number]
    );
    // Not in switches.
    assert!(
        guarded
            .business()
            .open_holes(guarded.plant(), room.switch)
            .is_empty()
    );
    let mut open = guarded.clone();
    open.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: Some(vec![]),
        },
    )
    .unwrap();
    let mut patched = open.clone();
    patched
        .apply(&registry, &Command::PatchDevice { gear: host })
        .unwrap();
    assert_eq!(
        patched.plant().item(host).unwrap().restart,
        opendc_sim::business::SERVER_PATCH_MINUTES
    );
    assert!(!online(&patched, &registry, host));
    assert!(
        patched
            .business()
            .open_holes(patched.plant(), host)
            .is_empty()
    );
    for game in [&mut guarded, &mut open, &mut patched] {
        days(game, &registry, 3);
    }
    assert_eq!(news(&guarded, Event::Breach), 0);
    assert_eq!(news(&patched, Event::Breach), 0);
    assert_eq!(news(&open, Event::Breach), 1);
}

#[test]
fn the_technician_has_server_holes_closed_out_of_sight() {
    let (room, _, clients) = selling(Complexity::Technician);
    let registry = room.world.registry.clone();
    let mut game = room.world.game().clone();
    let host = game.business().client(clients[0]).unwrap().host.unwrap();
    let system = game.business().server_os(host).unwrap().clone();
    game.business_mut().pretend_server_hole(system, 3);
    days(&mut game, &registry, 1);
    assert!(game.business().open_holes(game.plant(), host).is_empty());
    days(&mut game, &registry, 3);
    assert_eq!(news(&game, Event::Breach), 0);
}

#[test]
fn a_break_in_is_kept_out_by_a_guard_and_otherwise_takes_the_target_down() {
    let (room, router) = routed(Complexity::Engineer);
    let registry = room.world.registry.clone();
    let server = room.servers[0];
    let mut guarded = room.world.game().clone();
    let before = guarded.business().reputation();
    guarded.pretend_intrusion(&registry, server);
    assert_eq!(news(&guarded, Event::IntrusionBlocked), 1);
    assert_eq!(guarded.plant().item(server).unwrap().restart, 0);
    let mut open = room.world.game().clone();
    open.apply(
        &registry,
        &Command::SetRules {
            gear: router,
            rules: Some(vec![]),
        },
    )
    .unwrap();
    open.pretend_intrusion(&registry, server);
    assert_eq!(news(&open, Event::Intrusion), 1);
    assert!(open.plant().item(server).unwrap().restart > 0);
    assert!(!online(&open, &registry, server));
    assert!(open.business().reputation() <= before);
}
