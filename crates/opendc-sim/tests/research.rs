mod common;

use common::{DAY, World, id, room};
use opendc_sim::business::Standing;
use opendc_sim::{Command, CommandError as E, Money};

fn furnish(world: &mut World, desks: &[(i32, i32)], benches: &[(i32, i32)]) {
    if !desks.is_empty() {
        world.apply(Command::LayShelving {
            along_y: false,
            tiles: desks.to_vec(),
            kind: id("shelving/lab_desk"),
        });
    }
    if !benches.is_empty() {
        world.apply(Command::LayShelving {
            along_y: false,
            tiles: benches.to_vec(),
            kind: id("shelving/lab_bench"),
        });
    }
    world.settle();
}

fn hire(world: &mut World, role: &str, count: usize) {
    for _ in 0..count {
        world.apply(Command::Hire { role: id(role) });
    }
}

fn start(world: &mut World, project: &str) {
    world.apply(Command::StartResearch {
        project: id(&format!("research/{project}")),
    });
}

fn lab_of(world: &World) -> opendc_sim::business::Lab {
    let game = world.game();
    let power = game.power_flow(&world.registry);
    game.business()
        .lab(&world.registry, game.plant(), game.campus(), &power)
}

fn done(world: &World, project: &str) -> bool {
    world
        .game()
        .business()
        .researched(&id(&format!("research/{project}")))
}

#[test]
fn a_lab_needs_a_desk_and_a_bench_in_one_room() {
    let mut room = room("na");
    let world = &mut room.world;
    let project = id("research/net_25g");
    let ask = Command::StartResearch {
        project: project.clone(),
    };
    assert_eq!(world.refused(ask.clone()), E::NeedsLab);
    furnish(world, &[(20, 34)], &[]);
    assert!(!lab_of(world).is_lab());
    assert_eq!(world.refused(ask.clone()), E::NeedsLab);
    furnish(world, &[], &[(22, 34)]);
    let lab = lab_of(world);
    assert!(lab.is_lab());
    assert_eq!((lab.seats, lab.benches), (1, 1));
    // The two servers in the rack are running and belong to nobody.
    assert_eq!(lab.servers, 2);
    let cash = world.game().company().cash;
    world.apply(ask);
    assert_eq!(
        cash.minus(world.game().company().cash),
        Money::from_units(8000)
    );
}

#[test]
fn projects_take_days_and_open_parts_for_sale() {
    let mut room = room("na");
    let world = &mut room.world;
    furnish(world, &[(20, 34)], &[(22, 34)]);
    hire(world, "staff/researcher", 1);
    let card = "transceiver/sfp28_sr";
    // Until the lab has worked it out, the card cannot be ordered.
    assert_eq!(
        world.refused(Command::OrderParts {
            part: id(card),
            length_m: 0,
            count: 1,
        }),
        E::NeedsResearch
    );
    start(world, "net_25g");
    // 20 days of work for one researcher, sped up by two test servers: 20% more.
    world.run(15 * DAY);
    assert!(!done(world, "net_25g"));
    let lab = lab_of(world);
    let standing =
        world
            .game()
            .business()
            .project_standing(&world.registry, &id("research/net_25g"), &lab);
    assert!(
        matches!(standing, Standing::Working(p) if p > 50),
        "{standing:?}"
    );
    world.run(5 * DAY);
    assert!(done(world, "net_25g"));
    assert!(world.game().business().research_active().is_empty());
    world.part(card, 1);
    // The news says so.
    let told = world
        .game()
        .business()
        .news()
        .rfind(|n| n.event == opendc_sim::business::Event::ResearchDone)
        .unwrap();
    assert_eq!(told.plan, "25 GbE networking");
}

#[test]
fn what_a_project_follows_must_be_done_first() {
    let mut room = room("na");
    let world = &mut room.world;
    furnish(world, &[(20, 34)], &[(22, 34), (23, 34)]);
    let next = Command::StartResearch {
        project: id("research/net_100g"),
    };
    assert_eq!(world.refused(next), E::NeedsResearch);
}

#[test]
fn each_bench_runs_one_project_and_stopping_keeps_the_work() {
    let mut room = room("na");
    let world = &mut room.world;
    furnish(world, &[(20, 34)], &[(22, 34)]);
    hire(world, "staff/researcher", 1);
    start(world, "net_25g");
    let other = Command::StartResearch {
        project: id("research/gpu_cards"),
    };
    assert_eq!(world.refused(other.clone()), E::NoFreeBench);
    world.run(5 * DAY);
    world.apply(Command::StopResearch {
        project: id("research/net_25g"),
    });
    let lab = lab_of(world);
    let work = world.game().business().research_points();
    assert!(work > 0);
    let standing =
        world
            .game()
            .business()
            .project_standing(&world.registry, &id("research/net_25g"), &lab);
    assert!(
        matches!(standing, Standing::Stopped(p) if p > 0),
        "{standing:?}"
    );
    world.apply(other);
    world.run(DAY);
    world.apply(Command::StopResearch {
        project: id("research/gpu_cards"),
    });
    // Taking the first up again costs nothing: it was paid for.
    let cash = world.game().company().cash;
    start(world, "net_25g");
    assert_eq!(cash, world.game().company().cash);
    assert_eq!(
        world.refused(Command::StopResearch {
            project: id("research/gpu_cards")
        }),
        E::NothingToDo
    );
}

#[test]
fn only_researchers_at_desks_work_and_test_servers_speed_them_up() {
    let mut room = room("na");
    let world = &mut room.world;
    furnish(world, &[(20, 34)], &[(22, 34)]);
    hire(world, "staff/researcher", 3);
    start(world, "net_25g");
    world.run(DAY);
    // One desk, so one researcher: 100 points, and 20% more for two servers.
    assert_eq!(world.game().business().research_points(), 120);
    furnish(world, &[(21, 34), (19, 34)], &[]);
    world.run(DAY);
    assert_eq!(world.game().business().research_points(), 360);
}

#[test]
fn a_lab_costs_to_keep_and_the_fees_are_in_the_books() {
    let mut room = room("na");
    let world = &mut room.world;
    furnish(world, &[(20, 34)], &[(22, 34)]);
    start(world, "net_25g");
    world.run(30 * DAY);
    let spent = world
        .game()
        .history()
        .fold(Money::ZERO, |sum, d| sum.plus(d.ledger.lab));
    // The fee, and a month of upkeep: $25 and $60 a month.
    let upkeep = spent.cents() - 800_000;
    assert!((upkeep - 8_500).abs() < 400, "{upkeep}");
}

#[test]
fn nothing_gets_done_without_a_researcher() {
    let mut room = room("na");
    let world = &mut room.world;
    furnish(world, &[(20, 34)], &[(22, 34)]);
    start(world, "net_25g");
    world.run(40 * DAY);
    assert!(!done(world, "net_25g"));
    assert_eq!(world.game().business().research_points(), 0);
}
