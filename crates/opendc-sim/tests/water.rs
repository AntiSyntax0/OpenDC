//! Chilled water, the water it takes, and heat waves.

mod common;

use common::*;
use opendc_data::defs::Service;
use opendc_data::geom::{Axis, Edge};
use opendc_sim::business::Event;
use opendc_sim::plant::{End, Facing, LinkSpec, Place, Placement, UnitState, derate};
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
    // The first day of one is two thirds of its height.
    assert_eq!(
        game.outside_temperature(&built.world.registry),
        usual + 6_000
    );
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
