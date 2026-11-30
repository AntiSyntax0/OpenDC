//! Cold plates, rack manifolds and coolant units, rear doors, in-row coolers
//! and the humidity of rooms.

mod common;

use common::*;
use opendc_data::geom::Tile;
use opendc_sim::business::Event;
use opendc_sim::plant::{DeviceState, Facing, Place, Placement, UnitState};
use opendc_sim::server::Design;
use opendc_sim::{Command, CommandError as E, Complexity, Levels, Skill};

const YARD: [(i32, i32); 3] = [(21, 27), (23, 27), (25, 27)];
const FLOOR: [Tile; 4] = [(27, 34), (27, 35), (25, 35), (23, 35)];

/// The two processor compute node with cold plates, or its own heatsinks.
fn compute(registry: &opendc_data::Registry, plated: bool) -> Design {
    let mut preset = registry.server_design[&id("server_design/compute")]
        .spec
        .clone();
    if plated {
        for line in &mut preset.parts {
            if line.part.name().starts_with("m47_") {
                line.part = id("cooler/cold_plate");
            }
        }
    }
    Design::from_preset(registry, &preset).unwrap()
}

fn built(plated: bool, cooling: Complexity) -> Room {
    let mut options = options("na");
    options.levels = Some(Levels::all(options.complexity).with(Skill::Cooling, cooling));
    let mut room = room_designed(options, "pdu/na_120v_20a", |r| compute(r, plated));
    // The circuits of the cooling equipment run by themselves.
    for skill in [Skill::Power, Skill::Cabling] {
        room.world.apply_any(Command::SetLevel {
            skill,
            level: Complexity::Technician,
        });
    }
    // Money for the cooling equipment.
    let amount = opendc_sim::Money::from_units(30_000);
    room.world.apply_any(Command::TakeLoan { amount });
    room
}

/// Orders units and puts them indoors or in the yard.
fn add(room: &mut Room, parts: &[(&str, bool)]) -> Vec<u32> {
    let world = &mut room.world;
    let full: Vec<String> = parts
        .iter()
        .map(|(name, _)| format!("cooling_unit/{name}"))
        .collect();
    for part in &full {
        world.part(part, 1);
    }
    for tiles in [
        run_of((22, 29), (27, 29)),
        run_of((27, 30), (27, 35)),
        run_of((26, 35), (23, 35)),
    ] {
        world.lay("power_overhead", &tiles);
    }
    world.settle();
    let (mut yard, mut floor) = (YARD.iter(), FLOOR.iter());
    let mut units = Vec::new();
    let mut items = Vec::new();
    for (i, (_, indoors)) in parts.iter().enumerate() {
        let before = full[..i].iter().filter(|&p| *p == full[i]).count();
        let gear = world.all(&full[i])[before];
        units.push(gear);
        let facing = Facing::PosY;
        let place = if *indoors {
            Place::Floor {
                tile: *floor.next().unwrap(),
                facing,
            }
        } else {
            Place::Yard {
                tile: *yard.next().unwrap(),
                facing,
            }
        };
        items.push(Placement { gear, place });
    }
    world.apply_any(Command::Install { items });
    world.run(20 * DAY);
    units
}

fn climate(room: &Room, gear: u32) -> opendc_sim::plant::GearClimate {
    room.world.game().plant().item(gear).unwrap().climate
}

fn heat_of_servers(room: &Room) -> u32 {
    let flow = room.world.game().power_flow(&room.world.registry);
    room.servers.iter().map(|s| flow.devices[s].watts).sum()
}

fn fit(room: &mut Room, part: &str) {
    room.world.apply(Command::SetRackWater {
        rack: room.rack,
        part: Some(id(&format!("cooling_unit/{part}"))),
    });
}

#[test]
fn cold_plates_need_a_manifold_and_a_coolant_unit_on_a_loop() {
    let mut room = built(true, Complexity::Technician);
    room.world.run(60);
    // Nothing flows through the plates, so the machines switch off.
    for &server in &room.servers {
        assert!(climate(&room, server).dry_plate);
        let flow = room.world.game().power_flow(&room.world.registry);
        assert_eq!(flow.devices[&server].state, DeviceState::Overheated);
    }
    fit(&mut room, "manifold");
    let units = add(&mut room, &[("cdu_100", true), ("chiller_aio_30", false)]);
    let (cdu, chiller) = (units[0], units[1]);
    for &server in &room.servers {
        assert!(!climate(&room, server).dry_plate);
    }
    assert_eq!(climate(&room, room.rack).state, UnitState::Working);
    let heat = heat_of_servers(&room);
    assert!(heat > 300, "{heat}");
    // Most of the heat goes to the water, and from there to the chiller.
    let carried = climate(&room, cdu).cooling_w;
    assert!(
        carried > heat * 60 / 100 && carried < heat * 80 / 100,
        "{carried} of {heat}"
    );
    assert!(climate(&room, chiller).cooling_w > 0);
    let flow = room.world.game().power_flow(&room.world.registry);
    assert!(flow.coolers[&cdu].watts >= 100);
    // The fitting stays while it is piped.
    assert_eq!(
        room.world.refused(Command::SetRackWater {
            rack: room.rack,
            part: None
        }),
        E::RackStillPiped
    );
}

#[test]
fn a_rear_door_takes_a_racks_heat_from_the_air() {
    let mut room = built(false, Complexity::Technician);
    fit(&mut room, "rear_door_35");
    add(&mut room, &[("chiller_aio_30", false)]);
    let heat = heat_of_servers(&room);
    assert!(heat > 300, "{heat}");
    let carried = climate(&room, room.rack).cooling_w;
    assert!(carried > heat * 90 / 100, "{carried} of {heat}");
}

#[test]
fn hoses_go_only_where_they_may() {
    let mut room = built(false, Complexity::Expert);
    fit(&mut room, "manifold");
    let units = add(&mut room, &[("chiller_aio_30", false), ("cdu_100", true)]);
    let plant = room.world.game().plant();
    let pipe = plant
        .pipe_to(&room.world.registry, room.rack, units[0], false)
        .unwrap();
    assert_eq!(
        room.world.refused(Command::Connect { links: vec![pipe] }),
        E::WrongWaterEnd
    );
    // What is fitted to a rack is not sold by itself.
    assert_eq!(
        room.world.refused(Command::OrderParts {
            part: id("cooling_unit/manifold"),
            length_m: 0,
            count: 1
        }),
        E::UnknownItem
    );
}

#[test]
fn an_in_row_cooler_cools_through_lines_to_a_condenser() {
    let mut room = built(false, Complexity::Technician);
    let units = add(&mut room, &[("in_row_25", true), ("condenser_45", false)]);
    let mut game = room.world.game().clone();
    for _ in 0..20 {
        for x in 19..28 {
            for y in 29..36 {
                game.plant_mut().set_air((x, y), 38_000);
            }
        }
        game.step(&room.world.registry);
    }
    let unit = game.plant().item(units[0]).unwrap().climate;
    assert!(unit.cooling_w > 10_000, "{unit:?}");
}

#[test]
fn winter_air_is_dry_until_something_holds_it() {
    let mut room = built(false, Complexity::Engineer);
    room.world.run(3 * DAY);
    let at = RACK_A;
    let dry = room.world.game().plant().damp_at(at);
    assert!(dry < 250, "{dry}");
    assert!(
        room.world
            .game()
            .business()
            .news()
            .any(|n| n.event == Event::AirTooDry)
    );
    let server = room.servers[0];
    assert!(climate(&room, server).damp_yesterday >= 360);
    assert_eq!(climate(&room, server).stress_percent(), 150);
    let units = add(&mut room, &[("humidifier", true)]);
    room.world.run(2 * DAY);
    let held = room.world.game().plant().damp_at(at);
    assert!(held > 400, "{held}");
    assert_eq!(climate(&room, server).stress_percent(), 100);
    assert!(matches!(
        climate(&room, units[0]).state,
        UnitState::Working | UnitState::Idle | UnitState::Full
    ));
}

#[test]
fn at_the_technician_level_the_humidity_looks_after_itself() {
    let mut room = built(false, Complexity::Technician);
    room.world.run(3 * DAY);
    assert_eq!(room.world.game().plant().damp_at(RACK_A), 500);
}
