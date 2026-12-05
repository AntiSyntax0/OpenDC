//! Chilled water, the water it takes, and heat waves.

mod common;

use common::*;
use opendc_data::defs::{Service, TrayCarries};
use opendc_data::geom::{Axis, Edge};
use opendc_sim::business::Event;
use opendc_sim::plant::{
    End, Facing, Job, LinkSpec, Place, Placement, RunMode, UnitState, WATER_LEAK_ML, WEAR_DUE,
    derate,
};
use opendc_sim::{Command, CommandError as E, Complexity, Levels, Skill};

/// Outdoor ground north of the room, and floor inside it.
const YARD: [(i32, i32); 4] = [(21, 27), (23, 27), (25, 27), (27, 27)];
const FLOOR: [(i32, i32); 3] = [(27, 34), (27, 35), (25, 35)];

/// A room's worth of loop: the technician runs circuits, and with cooling at
/// technician level the pipes too.
struct Loop {
    world: World,
    units: Vec<u32>,
}

/// Installs the named units, each with whether it stands indoors.
fn install(cooling: Complexity, parts: &[(&str, bool)]) -> Loop {
    let mut options = options("na");
    options.levels = Some(Levels::all(Complexity::Technician).with(Skill::Cooling, cooling));
    let mut world = World::with(options);
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: (19..26).map(|x| (x, 32)).collect(),
        kind: id("shelving/steel"),
    });
    world.run(DAY);
    world.part("panel/na_100", 1);
    let full: Vec<String> = parts
        .iter()
        .map(|(name, _)| format!("cooling_unit/{name}"))
        .collect();
    for part in &full {
        world.part(part, 1);
    }
    world.lay("power_overhead", &run_of(PANEL, (27, 29)));
    world.lay("power_overhead", &run_of((27, 29), (27, 35)));
    world.lay("power_overhead", &run_of((27, 35), (25, 35)));
    world.settle();
    let panel = world.all("panel/na_100")[0];
    let mut items = vec![Placement {
        gear: panel,
        place: Place::Wall {
            tile: PANEL,
            side: Facing::NegY,
        },
    }];
    let (mut yard, mut floor) = (YARD.iter(), FLOOR.iter());
    let mut units = Vec::new();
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
    Loop { world, units }
}

impl Loop {
    /// A copy of the game, with the room made hot and run for a while.
    fn heated(&self, change: impl FnOnce(&mut opendc_sim::GameState)) -> opendc_sim::GameState {
        let mut game = self.world.game().clone();
        change(&mut game);
        for _ in 0..30 {
            for x in 19..28 {
                for y in 29..36 {
                    game.plant_mut().set_air((x, y), 38_000);
                }
            }
            game.step(&self.world.registry);
        }
        game
    }
}

fn carried(game: &opendc_sim::GameState, unit: u32) -> u32 {
    game.plant().item(unit).unwrap().climate.cooling_w
}

const PACKAGED: [(&str, bool); 3] = [
    ("crah_40", true),
    ("chiller_aio_30", false),
    ("crah_40", true),
];

#[test]
fn a_loop_cools_through_pipes_the_technician_runs() {
    let built = install(Complexity::Technician, &PACKAGED);
    let plant = built.world.game().plant();
    let pipes = plant
        .links()
        .filter(|(_, l)| matches!(l.a, End::Pipe { .. }) && l.installed)
        .count();
    // Out and back to each of the two units.
    assert_eq!(pipes, 4);
    let game = built.heated(|_| {});
    let total = carried(&game, built.units[0]) + carried(&game, built.units[2]);
    // The two units could take 80 kW, but the chiller makes 30.
    assert!((20_000..=30_000).contains(&total), "{total}");
    assert!(carried(&game, built.units[1]) > 20_000);
    let flow = game.power_flow(&built.world.registry);
    assert!(flow.coolers[&built.units[1]].watts > 5_000);
}

#[test]
fn a_spare_pump_keeps_the_water_going() {
    let parts = [
        ("crah_40", true),
        ("chiller_40", false),
        ("pump_60", false),
        ("pump_60", false),
    ];
    let built = install(Complexity::Technician, &parts);
    let (first, second) = (built.units[2], built.units[3]);
    let both = built.heated(|_| {});
    let full = carried(&both, built.units[0]);
    assert!(full > 25_000, "{full}");
    let one = built.heated(|g| g.plant_mut().spoil(first));
    assert_eq!(
        one.plant().item(first).unwrap().climate.state,
        UnitState::Broken
    );
    assert!(carried(&one, built.units[0]) > 25_000);
    let none = built.heated(|g| {
        g.plant_mut().spoil(first);
        g.plant_mut().spoil(second);
    });
    assert_eq!(carried(&none, built.units[0]), 0);
    assert_eq!(
        none.plant().item(built.units[1]).unwrap().climate.state,
        UnitState::NoFlow
    );
}

#[test]
fn by_hand_water_needs_a_way_out_and_a_way_back() {
    let built = install(
        Complexity::Expert,
        &[("chiller_aio_30", false), ("crah_40", true)],
    );
    let mut world = built.world;
    let (chiller, crah) = (built.units[0], built.units[1]);
    assert!(
        !world
            .game()
            .plant()
            .links()
            .any(|(_, l)| matches!(l.a, End::Pipe { .. }))
    );
    let end = |gear, back| End::Pipe {
        gear,
        port: 0,
        back,
    };
    let pipe = |a, b| LinkSpec::new(a, b, id("cable/water_pipe"));
    assert_eq!(
        world.refused(Command::Connect {
            links: vec![pipe(end(chiller, false), end(crah, true))]
        }),
        E::PipesCrossed
    );
    let plant = world.game().plant();
    let supply = plant
        .pipe_to(&world.registry, chiller, crah, false)
        .unwrap();
    // Indoors to outdoors by hand goes along pipe hangers.
    assert_eq!(
        world.refused(Command::Connect {
            links: vec![supply.clone()]
        }),
        E::NoTray
    );
    world.lay("pipe_overhead", &run_of(FLOOR[0], (27, 29)));
    world.run(2 * DAY);
    world.apply_any(Command::Connect {
        links: vec![supply],
    });
    world.run(5 * DAY);
    let state = |w: &World| w.game().plant().item(crah).unwrap().climate.state;
    // One pipe is no loop.
    assert_eq!(state(&world), UnitState::NoLines);
    let back = world
        .game()
        .plant()
        .pipe_to(&world.registry, chiller, crah, true)
        .unwrap();
    world.apply_any(Command::Connect { links: vec![back] });
    world.run(5 * DAY);
    let flow = world.game().power_flow(&world.registry);
    assert!(flow.coolers[&chiller].live, "{:?}", flow.coolers);
    assert!(
        matches!(state(&world), UnitState::Idle | UnitState::Working),
        "{:?}",
        state(&world)
    );
}

const TOWERED: [(&str, bool); 4] = [
    ("crah_40", true),
    ("wchiller_80", true),
    ("tower_120", false),
    ("pump_60", false),
];

#[test]
fn a_cooling_tower_needs_water_from_a_line_or_a_tank() {
    let mut parts = TOWERED.to_vec();
    parts.push(("water_tank_5000", false));
    let built = install(Complexity::Technician, &parts);
    let tower = built.units[2];
    // No water line and an empty tank.
    let dry = built.heated(|_| {});
    assert_eq!(
        dry.plant().item(tower).unwrap().climate.state,
        UnitState::NoWater
    );
    // What a tower does without water, it cannot do free of the chiller.
    assert_eq!(carried(&dry, built.units[0]), 0);
    let registry = &built.world.registry;
    let filled = built.heated(|g| g.plant_mut().fill_water(registry));
    assert!(carried(&filled, built.units[0]) > 25_000);
    let water = filled.plant().water();
    assert!(water.used_ml > 0, "{water:?}");
    assert!(water.tank_ml < 5_000_000, "{water:?}");
}

#[test]
fn a_heat_wave_makes_it_hotter_outside() {
    let built = install(Complexity::Technician, &PACKAGED);
    let mut game = built.world.game().clone();
    let usual = game.outside_temperature(&built.world.registry);
    let today = game.day_number();
    game.weather_mut().bring_now(today, 5, 9_000);
    // The first day of one is two thirds of its height, and more on what
    // would have been a cold day, as no day of a heat wave is a cold one.
    let hot = game.outside_temperature(&built.world.registry);
    assert!(hot >= usual + 6_000, "{usual} {hot}");
    assert!(hot <= usual + 6_000 + 4_000, "{usual} {hot}");
    // Nothing is forecast where nothing goes wrong.
    assert!(
        !built
            .world
            .game()
            .business()
            .news()
            .any(|n| n.event == Event::HeatWaveForecast)
    );
}

#[test]
fn water_from_the_line_is_paid_for_by_what_is_used() {
    let mut built = install(Complexity::Technician, &TOWERED);
    let order = Command::OrderHookup {
        plan: id("utility_plan/millbrook_20"),
        edge: Edge::new(24, 37, Axis::X),
        express: false,
    };
    built.world.apply(order);
    built.world.run(60 * DAY);
    let game = built.world.game();
    assert_eq!(game.campus().capacity(Service::Water), 20);
    // A hot room with the line in: the tower drinks from it.
    let mut hot = built.heated(|_| {});
    assert!(hot.plant().water().used_ml > 0, "{:?}", hot.plant().water());
    assert!(carried(&hot, built.units[0]) > 25_000);
    let registry = &built.world.registry;
    for _ in 0..DAY {
        hot.step(registry);
    }
    let paid = hot.history().last().unwrap().ledger.water;
    assert!(paid.cents() > 0, "{paid:?}");
}

#[test]
fn equipment_outdoors_loses_ground_in_great_heat() {
    assert_eq!(derate(20_000), 100);
    assert_eq!(derate(32_000), 100);
    assert_eq!(derate(37_000), 90);
    assert_eq!(derate(90_000), 50);
}

fn state(game: &opendc_sim::GameState, unit: u32) -> UnitState {
    game.plant().item(unit).unwrap().climate.state
}

fn draws(built: &Loop, game: &opendc_sim::GameState, unit: u32) -> u32 {
    game.power_flow(&built.world.registry).coolers[&unit].watts
}

const TWO_ROOM_UNITS: [(&str, bool); 5] = [
    ("crah_40", true),
    ("crah_40", true),
    ("chiller_40", false),
    ("pump_60", false),
    ("water_tank_5000", false),
];

#[test]
fn cooling_gear_and_tanks_want_looking_after() {
    let mut built = install(Complexity::Engineer, &TWO_ROOM_UNITS);
    let (crah, tank) = (built.units[0], built.units[4]);
    let refuse =
        |built: &mut Loop, gear, job| built.world.refused(Command::OrderUpkeep { gear, job });
    // A room unit has nothing to load test, and a tank nothing to service.
    assert_eq!(refuse(&mut built, crah, Job::Test), E::NothingToDo);
    assert_eq!(refuse(&mut built, tank, Job::Service), E::NothingToDo);
    assert_eq!(refuse(&mut built, crah, Job::Repair), E::NothingToDo);
    // The units have worked since they went in, and a check shows how much.
    let care = built.world.game().plant().item(crah).unwrap().care;
    assert!(care.wear > 0, "{care:?}");
    assert_eq!(care.seen_wear, 0);
    built.world.apply(Command::OrderUpkeep {
        gear: crah,
        job: Job::Check,
    });
    built.world.run(DAY);
    let care = built.world.game().plant().item(crah).unwrap().care;
    assert!(care.seen_wear > 0, "{care:?}");
    // A service takes the wear off again.
    built.world.apply(Command::OrderUpkeep {
        gear: crah,
        job: Job::Service,
    });
    built.world.run(DAY);
    let after = built.world.game().plant().item(crah).unwrap().care.wear;
    assert!(after < care.seen_wear, "{after}");
}

#[test]
fn a_neglected_or_faulty_unit_does_less_and_in_the_end_stops() {
    let built = install(Complexity::Technician, &TWO_ROOM_UNITS);
    let crah = built.units[0];
    let fresh = built.heated(|g| g.plant_mut().set_wear(crah, 0));
    let worn = built.heated(|g| g.plant_mut().set_wear(crah, 4 * WEAR_DUE));
    assert!(
        carried(&worn, crah) < carried(&fresh, crah) * 85 / 100,
        "{} {}",
        carried(&worn, crah),
        carried(&fresh, crah)
    );
    let faulty = built.heated(|g| g.plant_mut().spoil(crah));
    // The two share what the chiller makes, so the sound one gains a little.
    assert!(carried(&faulty, crah) < carried(&fresh, crah) * 90 / 100);
    assert!(carried(&faulty, crah) > 0);
    let broken = built.heated(|g| g.plant_mut().wreck(crah));
    assert_eq!(carried(&broken, crah), 0);
    assert_eq!(state(&broken, crah), UnitState::Broken);
    assert_eq!(draws(&built, &broken, crah), 0);
    // Putting right what has stopped costs twice as much.
    let registry = &built.world.registry;
    let price = |g: &opendc_sim::GameState| g.upkeep_cost(registry, crah, Job::Repair);
    assert_eq!(price(&broken).cents(), 2 * price(&faulty).cents());
}

#[test]
fn a_unit_standing_by_starts_when_another_fails() {
    let mut built = install(Complexity::Technician, &TWO_ROOM_UNITS);
    let (first, spare) = (built.units[0], built.units[1]);
    built.world.apply(Command::SetRunMode {
        gear: spare,
        mode: RunMode::Standby,
    });
    built.world.run(2 * DAY);
    let game = built.world.game();
    assert_eq!(state(game, spare), UnitState::Standby);
    assert!(draws(&built, game, spare) < 100);
    let mut game = game.clone();
    game.plant_mut().wreck(first);
    for _ in 0..3 {
        game.step(&built.world.registry);
    }
    assert_ne!(state(&game, spare), UnitState::Standby);
    // Off is off, and draws nothing, whatever happens.
    built.world.apply(Command::SetRunMode {
        gear: spare,
        mode: RunMode::Off,
    });
    let off = built.heated(|g| g.plant_mut().wreck(first));
    assert_eq!(state(&off, spare), UnitState::Off);
    assert_eq!(carried(&off, spare), 0);
    assert_eq!(draws(&built, &off, spare), 0);
    // A tank cannot be switched.
    assert_eq!(
        built.world.refused(Command::SetRunMode {
            gear: built.units[4],
            mode: RunMode::Off
        }),
        E::NothingToDo
    );
}

#[test]
fn a_spare_pump_standing_by_takes_over() {
    let parts = [
        ("crah_40", true),
        ("chiller_40", false),
        ("pump_60", false),
        ("pump_60", false),
    ];
    let mut built = install(Complexity::Technician, &parts);
    let (first, second) = (built.units[2], built.units[3]);
    built.world.apply(Command::SetRunMode {
        gear: second,
        mode: RunMode::Standby,
    });
    let normal = built.heated(|_| {});
    assert_eq!(state(&normal, second), UnitState::Standby);
    let failed = built.heated(|g| g.plant_mut().spoil(first));
    assert_ne!(state(&failed, second), UnitState::Standby);
    assert!(carried(&failed, built.units[0]) > 25_000);
}

#[test]
fn at_expert_the_units_of_a_room_can_take_turns() {
    let mut built = install(Complexity::Expert, &[]);
    let command = Command::SetRotation {
        tile: FLOOR[0],
        on: true,
    };
    built.world.apply(command.clone());
    assert_eq!(built.world.refused(command), E::NothingToDo);
    let mut engineer = install(Complexity::Engineer, &[]);
    assert_eq!(
        engineer.world.refused(Command::SetRotation {
            tile: FLOOR[0],
            on: true
        }),
        E::NeedsExpertCooling
    );
}

#[test]
fn a_cracked_water_tank_uses_more_water() {
    let built = install(Complexity::Engineer, &TWO_ROOM_UNITS);
    let tank = built.units[4];
    // What the tank holds, and what has been drawn from the line to fill it.
    let left = |spoil: bool| {
        let game = built.heated(|g| {
            g.plant_mut().fill_water(&built.world.registry);
            if spoil {
                g.plant_mut().spoil(tank);
            }
        });
        let water = *game.plant().water();
        water.tank_ml as i64 - water.drawn_ml as i64
    };
    assert_eq!(left(false) - left(true), 30 * WATER_LEAK_ML as i64);
}

/// The west end of the room, which `wall_off` makes a room of its own.
fn west_end() -> Vec<(i32, i32)> {
    (19..21)
        .flat_map(|x| (29..37).map(move |y| (x, y)))
        .collect()
}

fn wall_off(built: &mut Loop) {
    built.world.apply(Command::BuildWalls {
        edges: (29..37).map(|y| Edge::new(21, y, Axis::Y)).collect(),
        kind: id("wall/block"),
    });
    built.world.settle();
}

/// How warm the west end is after an hour that it starts hot.
fn west_after_an_hour(built: &Loop) -> i32 {
    let mut game = built.world.game().clone();
    for tile in west_end() {
        game.plant_mut().set_air(tile, 40_000);
    }
    for _ in 0..60 {
        game.step(&built.world.registry);
    }
    let tiles = west_end();
    let sum: i32 = tiles.iter().map(|&t| game.plant().air_at(t)).sum();
    sum / tiles.len() as i32
}

/// Lays a vent, for which a technician at once runs a duct, and pays for it.
fn lay_vent(built: &mut Loop, kind: &str, tile: (i32, i32)) {
    built.world.apply_any(Command::LayTrays {
        tiles: vec![tile],
        kind: id(&format!("tray/{kind}")),
    });
}

fn duct_tiles(built: &Loop, carries: TrayCarries) -> usize {
    let campus = built.world.game().campus();
    campus
        .trays()
        .filter(|(slot, t)| slot.carries == carries && t.todo == 0)
        .count()
}

#[test]
fn another_room_is_cooled_through_ducts_and_best_through_both() {
    let mut built = install(Complexity::Technician, &PACKAGED);
    wall_off(&mut built);
    let unducted = west_after_an_hour(&built);
    lay_vent(&mut built, "supply_vent", (19, 32));
    built.world.run(DAY);
    // The technician ran a duct to the vent from a unit.
    assert!(duct_tiles(&built, TrayCarries::ColdDuct) > 5);
    assert_eq!(duct_tiles(&built, TrayCarries::HotDuct), 0);
    let supplied = west_after_an_hour(&built);
    let vents = |built: &Loop| {
        let game = built.world.game();
        built
            .units
            .clone()
            .into_iter()
            .fold((0, 0, 0), |sum, unit| {
                let plant = game.plant();
                let tile = plant.tile_of(unit).unwrap();
                let found = plant.duct_vents(&built.world.registry, game.campus(), tile);
                (
                    sum.0 + found.supply.len(),
                    sum.1 + found.returns.len(),
                    sum.2 + found.one_sided,
                )
            })
    };
    assert_eq!(vents(&built), (1, 0, 1));
    lay_vent(&mut built, "return_vent", (19, 33));
    built.world.run(DAY);
    assert!(duct_tiles(&built, TrayCarries::HotDuct) > 5);
    // Both went to the same unit, so the room gets all the good of it.
    assert_eq!(vents(&built), (1, 1, 0));
    let both = west_after_an_hour(&built);
    assert!(
        unducted > supplied + 500 && supplied > both + 500,
        "{unducted} {supplied} {both}"
    );
}

#[test]
fn by_hand_a_vent_has_no_duct_until_one_is_laid() {
    let mut built = install(Complexity::Engineer, &PACKAGED);
    built.world.lay("supply_vent", &[(19, 32)]);
    built.world.run(DAY);
    assert_eq!(duct_tiles(&built, TrayCarries::ColdDuct), 1);
}

#[test]
fn a_grille_lets_a_units_air_into_the_next_room() {
    let mut built = install(Complexity::Technician, &PACKAGED);
    wall_off(&mut built);
    let walled = west_after_an_hour(&built);
    built.world.apply(Command::BuildWalls {
        edges: vec![Edge::new(21, 32, Axis::Y)],
        kind: id("wall/vent_wall"),
    });
    built.world.settle();
    let grilled = west_after_an_hour(&built);
    assert!(walled > grilled + 500, "{walled} {grilled}");
}

#[test]
fn a_contained_aisle_needs_a_vent() {
    let mut built = install(Complexity::Technician, &PACKAGED);
    built.world.apply(Command::BuildWalls {
        edges: (29..37).map(|y| Edge::new(21, y, Axis::Y)).collect(),
        kind: id("wall/aisle_panel"),
    });
    built.world.settle();
    let closed = west_after_an_hour(&built);
    // It is in the same room, so one return is all it takes.
    lay_vent(&mut built, "return_vent", (19, 32));
    built.world.run(DAY);
    let vented = west_after_an_hour(&built);
    assert!(closed > vented + 2_000, "{closed} {vented}");
}
