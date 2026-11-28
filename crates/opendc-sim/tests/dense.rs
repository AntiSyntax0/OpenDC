//! Cases that hold several servers.

mod common;

use common::*;
use opendc_sim::Command;
use opendc_sim::plant::{End, LinkSpec, Place, device_inlets, device_ports};
use opendc_sim::server::{Design, price, report};

fn twin(world: &World) -> Design {
    let preset = &world.registry.server_design[&id("server_design/twin")].spec;
    Design::from_preset(&world.registry, preset).unwrap()
}

#[test]
fn a_twin_costs_and_draws_for_two_and_shares_its_supplies() {
    let world = World::new("na");
    let design = twin(&world);
    let found = report(&world.registry, &design);
    assert!(found.complete(), "{:?} {:?}", found.faults, found.missing);
    assert_eq!(found.figures.nodes, 2);
    assert_eq!(found.figures.cores, 6, "figures are for one server");
    let listed = |part: &str| world.registry.listing(&id(part)).unwrap().price;
    let one_node = listed("motherboard/tern_m20m")
        + listed("cpu/bedrock_2420")
        + listed("cooler/m20_1u")
        + 4 * listed("memory/ddr3r_16")
        + listed("drive/m2_480");
    let whole = listed("chassis/t102") + 2 * listed("psu/crps_800") + 2 * one_node;
    assert_eq!(
        price(&world.registry, &design).unwrap().cents(),
        whole * 100
    );
}

#[test]
fn only_cabled_nodes_can_be_rented() {
    let mut room = room("na");
    let (rack, switch) = (room.rack, room.switch);
    let world = &mut room.world;
    let design = twin(world);
    let before = world.servers();
    world.apply(Command::OrderServers {
        name: "Twin".into(),
        design,
        count: 1,
    });
    world.settle();
    let gear = *world
        .servers()
        .iter()
        .find(|g| !before.contains(g))
        .unwrap();
    let item = world.game().plant().item(gear).unwrap();
    let ports = device_ports(&world.registry, &item.kind).len() as u16;
    assert_eq!(ports % 2, 0);
    assert_eq!(device_inlets(&world.registry, &item.kind).len(), 2);
    let items =
        world
            .game()
            .plant()
            .plan_mount(&world.registry, world.game().campus(), rack, &[gear], &[]);
    world.apply(Command::Install { items });
    assert!(matches!(
        world.game().plant().item(gear).unwrap().place,
        Place::Rack { .. }
    ));
    world.settle();
    world.apply(Command::CreatePool {
        name: "Metal".into(),
        system: id("os/larkspur"),
    });
    let pool = world.game().business().pools()[0].number;
    world.apply(Command::AssignServer {
        gear,
        pool: Some(pool),
    });
    let wired = |world: &World| {
        let member = world.game().business().member(gear).unwrap();
        (member.nodes, member.places())
    };
    assert_eq!(wired(world), (2, 0));
    for (port, at) in [(0, 5), (ports / 2, 6)] {
        world.connect(vec![LinkSpec::new(
            End::Net { gear, port },
            End::Net {
                gear: switch,
                port: at,
            },
            id("cable/cat6"),
        )]);
        world.settle();
        world.run(60);
        assert_eq!(wired(world), (2, 1 + u8::from(port > 0)));
    }
}
