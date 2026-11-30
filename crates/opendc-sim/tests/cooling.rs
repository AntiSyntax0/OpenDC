//! Heat, and what takes it away.

mod common;

use common::*;
use opendc_sim::plant::{
    DeviceState, End, Facing, HeatStage, LinkSpec, Place, Placement, UnitState, outside_temperature,
};
use opendc_sim::{Command, CommandError as E, Complexity, Levels, Skill};

/// Against the north wall, which is an outside one.
const NORTH: (i32, i32) = (24, 29);

fn at_level(cooling: Complexity) -> opendc_sim::NewGame {
    let mut options = options("na");
    options.levels = Some(Levels::all(Complexity::Engineer).with(Skill::Cooling, cooling));
    options
}

fn stored(world: &World, part: &str) -> usize {
    world.all(part).len()
}

fn warmest_inlet(room: &Room) -> i32 {
    let plant = room.world.game().plant();
    room.servers
        .iter()
        .map(|&s| plant.item(s).unwrap().climate.inlet)
        .max()
        .unwrap()
}

fn load_all(room: &mut Room) {
    let rack = room.rack;
    room.world.apply(Command::SetLoadTest {
        gear: rack,
        on: true,
    });
}

/// Hangs a through-wall unit and gives it a circuit.
fn hang_wall_unit(room: &mut Room) -> u32 {
    room.world.lay("power_overhead", &run_of((22, 29), NORTH));
    room.world.run(DAY);
    let unit = room.world.all("cooling_unit/wall_unit_5")[0];
    room.world.place(
        unit,
        Place::Wall {
            tile: NORTH,
            side: Facing::NegY,
        },
    );
    room.world.settle();
    let mut feed = LinkSpec::new(
        End::Breaker {
            panel: room.panel,
            slot: 2,
        },
        End::Input { pdu: unit },
        id("cable/feed"),
    );
    feed.breaker = Some(id("breaker/na_20a_2p"));
    room.world.connect(vec![feed]);
    room.world.settle();
    unit
}

#[test]
fn a_start_gives_cooling_by_the_level() {
    let world = World::with(at_level(Complexity::Technician));
    assert_eq!(stored(&world, "cooling_unit/wall_unit_5"), 1);
    assert_eq!(stored(&world, "cooling_unit/indoor_7"), 0);
    let world = World::with(at_level(Complexity::Engineer));
    assert_eq!(stored(&world, "cooling_unit/wall_unit_5"), 0);
    assert_eq!(stored(&world, "cooling_unit/indoor_7"), 1);
    assert_eq!(stored(&world, "cooling_unit/condenser_8"), 1);
    let world = World::with(at_level(Complexity::Expert));
    assert!(world.game().plant().stored().next().is_none());
}

#[test]
fn outside_follows_the_season_and_the_hour() {
    let registry = registry();
    let at = |month, hour: u32| {
        let date = opendc_data::Date::new(2027, month, 15).unwrap();
        outside_temperature(&registry, &id("region/na"), date, hour * 60)
    };
    // Coldest at five, warmest at three, a swing apart each way.
    assert_eq!(at(1, 15) - at(1, 5), 11_000);
    assert_eq!(at(7, 15) - at(1, 15), 27_000);
}

/// A copy of the game in which the room around the rack starts at some
/// temperature.
fn from_air(room: &Room, air: i32) -> opendc_sim::GameState {
    let mut game = room.world.game().clone();
    for x in 19..28 {
        for y in 29..36 {
            game.plant_mut().set_air((x, y), air);
        }
    }
    game
}

fn run(game: &mut opendc_sim::GameState, registry: &opendc_data::Registry, minutes: u64) {
    for _ in 0..minutes {
        game.step(registry);
    }
}

#[test]
fn equipment_warms_the_air_behind_it() {
    let mut room = room("na");
    load_all(&mut room);
    room.world.run(600);
    let plant = room.world.game().plant();
    let behind = plant.air_at((RACK_A.0, RACK_A.1 - 1));
    let far = plant.air_at((27, 35));
    assert!(behind > far, "{behind} {far}");
    assert!(warmest_inlet(&room) > 18_000, "{}", warmest_inlet(&room));
}

#[test]
fn a_unit_cools_a_hot_room() {
    let mut room = room_with(at_level(Complexity::Technician));
    load_all(&mut room);
    let registry = room.world.registry.clone();
    let mut bare = from_air(&room, 35_000);
    run(&mut bare, &registry, 120);
    let unit = hang_wall_unit(&mut room);
    let mut cooled = from_air(&room, 35_000);
    run(&mut cooled, &registry, 20);
    let climate = cooled.plant().item(unit).unwrap().climate;
    assert_eq!(climate.state, UnitState::Full, "{climate:?}");
    assert!(climate.cooling_w > 4_000, "{climate:?}");
    // It draws from the panel, which shows in the use of power.
    let flow = cooled.power_flow(&registry);
    assert!(flow.coolers[&unit].watts > 1_000);
    assert!(flow.pue_hundredths().unwrap() > 150);
    run(&mut cooled, &registry, 100);
    let server = room.servers[0];
    let inlet = |g: &opendc_sim::GameState| g.plant().item(server).unwrap().climate.inlet;
    assert!(inlet(&cooled) < 27_000, "{}", inlet(&cooled));
    assert!(inlet(&bare) > inlet(&cooled) + 3_000);
}

#[test]
fn too_much_heat_switches_servers_off_until_it_has_passed() {
    let room = room("na");
    let registry = &room.world.registry;
    let server = room.servers[0];
    let mut game = room.world.game().clone();
    let heat = |game: &mut opendc_sim::GameState, air: i32| {
        for x in 19..28 {
            for y in 29..36 {
                game.plant_mut().set_air((x, y), air);
            }
        }
        game.step(registry);
    };
    let stage = |game: &opendc_sim::GameState| game.plant().item(server).unwrap().climate.stage;
    heat(&mut game, 60_000);
    heat(&mut game, 60_000);
    let flow = game.power_flow(registry);
    assert_eq!(flow.devices[&server].state, DeviceState::Overheated);
    assert_eq!(flow.devices[&server].watts, 0);
    // Still too warm to come back.
    heat(&mut game, 38_000);
    assert_eq!(stage(&game), HeatStage::Off);
    heat(&mut game, 20_000);
    for _ in 0..10 {
        game.step(registry);
    }
    assert_eq!(stage(&game), HeatStage::Fine);
    let flow = game.power_flow(registry);
    assert_eq!(flow.devices[&server].state, DeviceState::Running);
}

#[test]
fn blanking_panels_keep_hot_air_from_coming_round() {
    let mut room = room("na");
    load_all(&mut room);
    room.world.run(600);
    let open = warmest_inlet(&room);
    let rack = room.rack;
    let fit = Command::SetBlanking { rack, fitted: true };
    let quote = room.world.game().quote(&room.world.registry, &fit);
    assert!(quote.cost.cents() > 0);
    room.world.apply(fit.clone());
    assert_eq!(room.world.refused(fit), E::NothingToDo);
    room.world.run(1);
    assert!(warmest_inlet(&room) < open, "{open}");
}

#[test]
fn a_split_unit_needs_lines_along_pipe_hangers() {
    let mut room = room_with(at_level(Complexity::Engineer));
    let indoor = room.world.all("cooling_unit/indoor_7")[0];
    let condenser = room.world.all("cooling_unit/condenser_8")[0];
    let hung = Place::Wall {
        tile: NORTH,
        side: Facing::NegY,
    };
    // A condenser stands outdoors.
    assert_eq!(
        room.world.refused(Command::Install {
            items: vec![Placement {
                gear: condenser,
                place: Place::Floor {
                    tile: NORTH,
                    facing: Facing::PosY
                },
            }],
        }),
        E::NeedsYard
    );
    room.world.place(indoor, hung);
    room.world.place(
        condenser,
        Place::Yard {
            tile: (NORTH.0, NORTH.1 - 1),
            facing: Facing::PosY,
        },
    );
    room.world.settle();
    let lines = LinkSpec::new(
        End::Coil { gear: indoor },
        End::Condenser {
            gear: condenser,
            port: 0,
        },
        id("cable/line_set"),
    );
    assert_eq!(
        room.world.refused(Command::Connect {
            links: vec![lines.clone()]
        }),
        E::NoTray
    );
    room.world.lay("pipe_overhead", &[NORTH]);
    room.world.run(DAY);
    room.world.connect(vec![lines]);
    room.world.settle();
    room.world.run(1);
    let climate = room.world.game().plant().item(indoor).unwrap().climate;
    // No circuit yet.
    assert_eq!(climate.state, UnitState::NoPower);
    room.world.lay("power_overhead", &run_of((22, 29), NORTH));
    room.world.run(DAY);
    let mut feed = LinkSpec::new(
        End::Breaker {
            panel: room.panel,
            slot: 2,
        },
        End::Input { pdu: indoor },
        id("cable/feed"),
    );
    feed.breaker = Some(id("breaker/na_20a_2p"));
    room.world.connect(vec![feed]);
    room.world.settle();
    let registry = room.world.registry.clone();
    let mut hot = from_air(&room, 35_000);
    run(&mut hot, &registry, 20);
    let climate = hot.plant().item(indoor).unwrap().climate;
    assert_eq!(climate.state, UnitState::Full, "{climate:?}");
    assert!(climate.cooling_w > 6_000, "{climate:?}");
}

#[test]
fn what_stands_on_a_roof_takes_no_floor() {
    let mut room = room("na");
    room.world.part("cooling_unit/rooftop_10", 1);
    room.world.part("cooling_unit/condenser_8", 1);
    room.world.settle();
    let packaged = room.world.all("cooling_unit/rooftop_10")[0];
    let ground = *room.world.all("cooling_unit/condenser_8").last().unwrap();
    let on = |tile| Place::Roof {
        tile,
        facing: Facing::PosY,
    };
    let install = |gear, place| Command::Install {
        items: vec![Placement { gear, place }],
    };
    // Only some things are made to stand on a roof, and only over a room.
    assert_eq!(
        room.world.refused(install(ground, on(RACK_A))),
        E::NeedsYard
    );
    assert_eq!(
        room.world
            .refused(install(packaged, on((NORTH.0, NORTH.1 - 1)))),
        E::NeedsFloor
    );
    // Over the rack is as good as anywhere.
    room.world.place(packaged, on(RACK_A));
    room.world.settle();
    // And the floor under it may not be taken away.
    assert!(room.world.game().plant().item(packaged).unwrap().installed);
}

#[test]
fn every_powered_cooler_has_a_breaker_where_it_is_sold() {
    let registry = registry();
    for (id, entry) in &registry.cooling_unit {
        let unit = &entry.spec.item;
        if !unit.role.takes_power() {
            continue;
        }
        for region in &unit.regions {
            let volts = &registry.region[region].spec;
            let carried = registry.breaker.values().any(|b| {
                let b = &b.spec.item;
                let volts = match b.poles {
                    1 => u64::from(volts.phase_volts),
                    2 => u64::from(volts.line_volts),
                    _ => 3 * u64::from(volts.phase_volts),
                };
                b.regions.contains(region)
                    && u64::from(unit.power_w) * 1000 / volts <= u64::from(b.amps) * 800
            });
            assert!(carried, "{id} has no breaker in {region}");
        }
    }
}

#[test]
fn the_technician_level_runs_lines_and_circuits_itself() {
    let mut options = at_level(Complexity::Technician);
    options.levels = Some(Levels::all(Complexity::Technician));
    let mut world = World::with(options);
    world.part("panel/na_100", 1);
    world.part("cooling_unit/indoor_7", 1);
    world.part("cooling_unit/condenser_8", 1);
    world.lay("power_overhead", &run_of(PANEL, NORTH));
    world.settle();
    let panel = world.all("panel/na_100")[0];
    let indoor = world.all("cooling_unit/indoor_7")[0];
    let condenser = world.all("cooling_unit/condenser_8")[0];
    world.apply_any(Command::Install {
        items: vec![
            Placement {
                gear: panel,
                place: Place::Wall {
                    tile: PANEL,
                    side: Facing::NegY,
                },
            },
            Placement {
                gear: indoor,
                place: Place::Wall {
                    tile: NORTH,
                    side: Facing::NegY,
                },
            },
            Placement {
                gear: condenser,
                place: Place::Yard {
                    tile: (NORTH.0, NORTH.1 - 1),
                    facing: Facing::PosY,
                },
            },
        ],
    });
    world.run(10 * DAY);
    let plant = world.game().plant();
    assert!(
        plant
            .links()
            .any(|(_, l)| l.a == End::Coil { gear: indoor } && l.installed)
    );
    let flow = world.game().power_flow(&world.registry);
    assert!(flow.coolers[&indoor].live, "{:?}", flow.coolers);
}

#[test]
fn a_room_is_held_to_what_it_is_set_to() {
    use opendc_sim::plant::{RoomClimate, RoomPreset, Setpoint, room_of};

    let set = |climate| Command::SetRoomClimate {
        tile: NORTH,
        climate,
    };
    let coldest = RoomClimate::Preset(RoomPreset::Coldest);
    let exact = RoomClimate::Exact(Setpoint {
        temperature: 20_000,
        humidity: 45,
    });
    let mut technician = room_with(at_level(Complexity::Technician));
    assert_eq!(
        technician.world.refused(set(coldest)),
        E::ClimateIsAutomatic
    );

    let mut room = room_with(at_level(Complexity::Engineer));
    assert_eq!(room.world.refused(set(exact)), E::NeedsExpertCooling);
    room.world.apply(set(coldest));
    assert_eq!(room.world.refused(set(coldest)), E::NothingToDo);
    let game = room.world.game();
    let tiles = room_of(&room.world.registry, game.campus(), NORTH);
    assert!(tiles.len() > 20);
    let held = |game: &opendc_sim::GameState| {
        game.plant()
            .setpoint(&tiles, game.level_of(Skill::Cooling))
            .temperature
    };
    assert_eq!(held(game), 18_000);

    room.world.apply(Command::SetLevel {
        skill: Skill::Cooling,
        level: Complexity::Expert,
    });
    let too_cold = RoomClimate::Exact(Setpoint {
        temperature: 12_000,
        humidity: 45,
    });
    assert_eq!(room.world.refused(set(too_cold)), E::BadClimate);
    room.world.apply(set(exact));
    assert_eq!(held(room.world.game()), 20_000);
    // The technician takes over without forgetting.
    room.world.apply(Command::SetLevel {
        skill: Skill::Cooling,
        level: Complexity::Technician,
    });
    assert_eq!(held(room.world.game()), 22_000);
}

#[test]
fn a_colder_room_costs_more_to_hold() {
    use opendc_sim::plant::{RoomClimate, RoomPreset};

    let mut room = room_with(at_level(Complexity::Technician));
    load_all(&mut room);
    let unit = hang_wall_unit(&mut room);
    room.world.apply(Command::SetLevel {
        skill: Skill::Cooling,
        level: Complexity::Engineer,
    });
    let registry = room.world.registry.clone();
    let mut drawn = Vec::new();
    for preset in [RoomPreset::Cold, RoomPreset::Coldest] {
        room.world.apply(Command::SetRoomClimate {
            tile: NORTH,
            climate: RoomClimate::Preset(preset),
        });
        let mut game = from_air(&room, 25_000);
        let mut sum = 0u64;
        for _ in 0..240 {
            game.step(&registry);
            sum += u64::from(game.plant().item(unit).unwrap().climate.draw_w);
        }
        drawn.push(sum);
    }
    assert!(drawn[1] > drawn[0], "{drawn:?}");
}

#[test]
fn an_open_frame_lets_more_hot_air_round_than_a_cabinet() {
    let mut room = room("na");
    let rack = room.rack;
    let part = id("rack/open_42");
    let behind = |room: &Room, registry: &opendc_data::Registry| {
        let mut game = room.world.game().clone();
        let (front, back) = game.plant().rack_air(game.campus(), rack).unwrap();
        game.plant_mut().set_air(front, 20_000);
        game.plant_mut().set_air(back, 40_000);
        game.plant()
            .rack_inlet(registry, game.campus(), rack)
            .unwrap()
    };
    let mut closed = room.world.registry.clone();
    closed.rack.get_mut(&part).unwrap().spec.item.enclosed = true;
    let frame = behind(&room, &room.world.registry);
    let cabinet = behind(&room, &closed);
    assert!(frame > cabinet + 2_000, "{frame} {cabinet}");
    // Blanking panels help either, and the cabinet more.
    room.world
        .apply(Command::SetBlanking { rack, fitted: true });
    let frame_blanked = behind(&room, &room.world.registry);
    assert!(frame_blanked < frame);
    assert!(frame_blanked > behind(&room, &closed) + 2_000);
}

#[test]
fn a_wall_fan_leaves_the_humidity_alone() {
    let mut room = room_with(at_level(Complexity::Engineer));
    room.world.part("cooling_unit/fan_large", 1);
    room.world.lay("power_overhead", &run_of((22, 29), NORTH));
    room.world.run(30 * DAY);
    let fan = room.world.all("cooling_unit/fan_large")[0];
    room.world.place(
        fan,
        Place::Wall {
            tile: NORTH,
            side: Facing::NegY,
        },
    );
    room.world.settle();
    // The same room before the fan has any power.
    let registry = room.world.registry.clone();
    let without = from_air(&room, 35_000);
    let mut feed = LinkSpec::new(
        End::Breaker {
            panel: room.panel,
            slot: 2,
        },
        End::Input { pdu: fan },
        id("cable/feed"),
    );
    feed.breaker = Some(id("breaker/na_20a_1p"));
    room.world.connect(vec![feed]);
    room.world.settle();
    let with = from_air(&room, 35_000);
    // Hours pass in both, in damp air and then in dry.
    for start in [900, 150] {
        let damp_after = |mut game: opendc_sim::GameState| {
            let campus = game.campus().clone();
            game.plant_mut().set_damp(&campus, start);
            let mut most_load = 0;
            for _ in 0..180 {
                game.step(&registry);
                most_load = most_load.max(game.plant().item(fan).unwrap().climate.load);
            }
            (game.plant().damp_at((24, 32)), most_load)
        };
        let (still, idle) = damp_after(without.clone());
        let (blown, load) = damp_after(with.clone());
        assert_eq!(idle, 0);
        assert!(load > 0);
        assert_eq!(blown, still, "from {start}");
    }
}
