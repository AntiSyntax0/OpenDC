//! The server rules, figures and orders, with the base mod's hardware.

use std::path::Path;

use opendc_data::defs::SlotKind;
use opendc_data::{Id, Limits, Registry, discover, load};
use opendc_sim::server::{
    ASSEMBLY_MINUTES, Design, Reason, Report, Slot, check, delivery_minutes, faults, price, report,
};
use opendc_sim::{Command, CommandError, GameState, Money, NewGame};

fn registry() -> Registry {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (sources, errors) = discover(&mods, Limits::default());
    assert!(errors.is_empty(), "{errors:?}");
    let outcome = load(sources, None).unwrap();
    assert!(outcome.report.disabled.is_empty(), "{:?}", outcome.report);
    outcome.registry
}

fn id(text: &str) -> Id {
    format!("base:{text}").parse().unwrap()
}

fn slot(kind: SlotKind, index: u8) -> Slot {
    Slot::new(kind, index)
}

fn bare(chassis: &str, board: &str) -> Design {
    Design::new(
        id(&format!("chassis/{chassis}")),
        id(&format!("motherboard/{board}")),
    )
}

/// Fits parts one at a time, each of which must be accepted.
fn fit(registry: &Registry, design: &mut Design, kind: SlotKind, part: &str, count: u8) {
    let fitted = design.fill(registry, kind, &id(part), count);
    assert_eq!(fitted, Ok(count), "{part}");
}

fn preset(registry: &Registry, name: &str) -> Design {
    let entry = &registry.server_design[&id(&format!("server_design/{name}"))];
    Design::from_preset(registry, &entry.spec).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn refusal(registry: &Registry, design: &Design, at: Slot, part: &str) -> Reason {
    check(registry, design, at, &id(part)).expect_err(part)
}

fn keys(reasons: &[Reason]) -> Vec<&str> {
    reasons.iter().map(|r| r.key).collect()
}

fn warnings(report: &Report) -> Vec<&str> {
    keys(&report.warnings)
}

#[test]
fn every_ready_made_design_is_complete_and_free_of_warnings() {
    let registry = registry();
    assert!(registry.server_design.len() >= 3);
    for (name, entry) in &registry.server_design {
        let design =
            Design::from_preset(&registry, &entry.spec).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let report = report(&registry, &design);
        assert!(report.complete(), "{name}: {report:?}");
        assert_eq!(report.warnings, [], "{name}");
        assert!(price(&registry, &design).unwrap() > Money::ZERO);
    }
}

#[test]
fn processors_and_coolers_must_match() {
    use SlotKind::{Cooler, Cpu};
    let registry = registry();
    let mut design = bare("r110", "ostrel_m47d");
    let why = |design: &Design, at, part| refusal(&registry, design, at, part).key;
    assert_eq!(
        why(&design, slot(Cpu, 0), "cpu/sprig_360"),
        "rule.cpu_socket"
    );
    assert_eq!(
        why(&design, slot(Cpu, 1), "cpu/ridgeline_5516"),
        "rule.first_socket"
    );
    assert_eq!(
        why(&design, slot(Cooler, 0), "cooler/m47_1u"),
        "rule.cooler_needs_cpu"
    );
    fit(&registry, &mut design, Cpu, "cpu/ridgeline_5516", 1);
    assert_eq!(
        why(&design, slot(Cpu, 1), "cpu/ridgeline_6524"),
        "rule.cpu_mixed"
    );
    assert_eq!(
        why(&design, slot(Cooler, 0), "cooler/m17_1u"),
        "rule.cooler_socket"
    );
    let tall = refusal(&registry, &design, slot(Cooler, 0), "cooler/server_tower");
    assert_eq!(tall.key, "rule.cooler_height");
    assert_eq!(tall.args, ["120", "28"]);
    assert_eq!(
        why(&design, slot(Cpu, 5), "cpu/ridgeline_5516"),
        "rule.no_such_slot"
    );
    assert_eq!(
        why(&design, slot(Cpu, 0), "memory/ddr5r_32"),
        "rule.not_a_cpu"
    );
}

#[test]
fn memory_must_suit_the_board_and_its_processor() {
    use SlotKind::{Cpu, Memory};
    let registry = registry();
    let mut design = bare("r110", "ostrel_m47d");
    let why = |design: &Design, at, part| refusal(&registry, design, at, part).key;
    fit(&registry, &mut design, Cpu, "cpu/ridgeline_5516", 1);
    assert_eq!(
        why(&design, slot(Memory, 0), "memory/ddr4r_32"),
        "rule.memory_type"
    );
    assert_eq!(
        why(&design, slot(Memory, 0), "memory/ddr5r_256"),
        "rule.memory_size"
    );
    // The second half of the slots belongs to the second processor.
    assert_eq!(
        why(&design, slot(Memory, 8), "memory/ddr5r_32"),
        "rule.memory_needs_cpu"
    );
    // So only half can be filled with one processor.
    assert_eq!(
        design.fill(&registry, Memory, &id("memory/ddr5r_32"), 16),
        Ok(8)
    );
}

#[test]
fn filling_memory_spreads_it_over_both_processors() {
    use SlotKind::{Cpu, Memory};
    let registry = registry();
    let mut design = bare("r110", "ostrel_m47d");
    fit(&registry, &mut design, Cpu, "cpu/ridgeline_5516", 2);
    fit(&registry, &mut design, Memory, "memory/ddr5r_32", 4);
    let used: Vec<u8> = design
        .parts()
        .iter()
        .filter(|f| f.slot.kind == Memory)
        .map(|f| f.slot.index)
        .collect();
    assert_eq!(used, [0, 1, 8, 9]);
}

#[test]
fn unused_and_uneven_channels_cost_performance() {
    use SlotKind::Memory;
    let registry = registry();
    let full = preset(&registry, "compute");
    let best = report(&registry, &full).figures;
    assert_eq!(best.compute, best.compute_best);
    assert_eq!(best.memory_mbs, best.memory_best_mbs);
    assert_eq!(best.memory_gb, 512);

    let mut half = full.clone();
    for index in [4, 5, 6, 7, 12, 13, 14, 15] {
        half.remove(slot(Memory, index));
    }
    let starved = report(&registry, &half);
    assert_eq!(warnings(&starved), ["warn.channels", "warn.channels"]);
    assert_eq!(starved.figures.memory_mbs * 2, best.memory_mbs);
    assert!(starved.figures.compute < best.compute);

    let mut uneven = full.clone();
    uneven.set(slot(Memory, 0), id("memory/ddr5r_64"));
    let lopsided = report(&registry, &uneven);
    assert_eq!(warnings(&lopsided), ["warn.uneven", "warn.uneven_sockets"]);
    assert!(lopsided.figures.compute < best.compute);
}

/// The web server as it would be on a current entry platform.
fn modern(registry: &Registry) -> Design {
    use SlotKind::{Cooler, Cpu, M2Slot, Memory, Psu};
    let mut design = bare("r104", "tern_m17a");
    fit(registry, &mut design, Cpu, "cpu/sprig_360", 1);
    fit(registry, &mut design, Cooler, "cooler/m17_1u", 1);
    fit(registry, &mut design, Memory, "memory/ddr5u_32", 2);
    fit(registry, &mut design, M2Slot, "drive/m2_480", 2);
    fit(registry, &mut design, Psu, "psu/crps_550", 2);
    design
}

#[test]
fn cooling_decides_how_fast_a_processor_runs() {
    use SlotKind::{Cooler, Cpu};
    let registry = registry();
    let mut weak = modern(&registry);
    weak.set(slot(Cpu, 0), id("cpu/sprig_4120"));
    let slowed = report(&registry, &weak);
    assert!(slowed.complete());
    assert_eq!(warnings(&slowed), ["warn.weak_cooler"]);
    assert_eq!(slowed.warnings[0].args[1], "76");
    assert!(slowed.figures.compute < slowed.figures.compute_best);

    // A heatsink with no fan of its own needs the case to move the air.
    let mut quiet = bare("e208", "tern_m17a");
    fit(&registry, &mut quiet, Cpu, "cpu/sprig_360", 1);
    fit(&registry, &mut quiet, Cooler, "cooler/m17_1u", 1);
    assert!(warnings(&report(&registry, &quiet)).contains(&"warn.passive_cooler"));
}

#[test]
fn cards_must_fit_the_case_and_the_slot() {
    use SlotKind::{Card, Cpu};
    let registry = registry();
    let mut small = preset(&registry, "web");
    let why = |design: &Design, at, part| refusal(&registry, design, at, part).key;
    assert_eq!(
        why(&small, slot(Card, 0), "accelerator/blaze_w6"),
        "rule.card_height"
    );
    fit(&registry, &mut small, Card, "nic/gbe_2", 2);
    assert_eq!(
        why(&small, slot(Card, 2), "nic/gbe_2"),
        "rule.card_openings"
    );

    let mut gpus = bare("g448", "varga_cv6g");
    fit(&registry, &mut gpus, Cpu, "cpu/rook_9448", 1);
    assert_eq!(
        why(&gpus, slot(Card, 4), "nic/gbe_2"),
        "rule.slot_needs_cpus"
    );
    fit(&registry, &mut gpus, Cpu, "cpu/rook_9448", 1);
    gpus.set(slot(Card, 0), id("accelerator/blaze_w6"));
    assert_eq!(faults(&registry, &gpus), []);
    // It is two slots wide, from either side.
    assert_eq!(why(&gpus, slot(Card, 1), "nic/gbe_2"), "rule.slot_covered");
    gpus.set(slot(Card, 3), id("nic/gbe_2"));
    assert_eq!(
        why(&gpus, slot(Card, 2), "accelerator/blaze_w6"),
        "rule.card_wide"
    );
}

#[test]
fn a_slow_slot_is_allowed_with_a_warning() {
    use SlotKind::Card;
    let registry = registry();
    let mut design = modern(&registry);
    // 100 gigabit ports in a four lane slot of the fourth generation.
    design.set(slot(Card, 1), id("nic/qsfp28_2"));
    let report = report(&registry, &design);
    assert!(report.complete());
    assert_eq!(warnings(&report), ["warn.slow_slot"]);
    // 63 of 200 Gb/s, and the two ports on the board.
    assert_eq!(report.figures.network_mbps, 63_008 + 2_000);
}

#[test]
fn drives_need_the_right_bay_and_a_port() {
    use SlotKind::{Card, LffBay, M2Slot, SffBay, U2Bay};
    let registry = registry();
    let mut design = preset(&registry, "storage");
    let why = |design: &Design, at, part| refusal(&registry, design, at, part).key;
    design.remove(slot(M2Slot, 0));
    assert_eq!(
        why(&design, slot(M2Slot, 0), "drive/hdd_sata_4t"),
        "rule.bay_m2"
    );
    assert_eq!(
        why(&design, slot(SffBay, 0), "drive/hdd_sata_4t"),
        "rule.bay_sff"
    );
    assert_eq!(
        why(&design, slot(SffBay, 0), "drive/nvme_u2_3t8"),
        "rule.bay_not_nvme"
    );
    // Eight on the board and sixteen on the adapter leave room.
    assert_eq!(
        check(
            &registry,
            &design,
            slot(SffBay, 0),
            &id("drive/ssd_sata_480")
        ),
        Ok(())
    );
    // Without the adapter, four disks have nowhere to go, and SAS none at all.
    let mut bare_board = design.clone();
    bare_board.remove(slot(Card, 0));
    let lost = faults(&registry, &bare_board);
    assert_eq!(lost.len(), 4);
    assert!(lost.iter().all(|f| f.reason.key == "rule.no_sata_port"));
    assert_eq!(lost[0].slot, slot(LffBay, 8));
    bare_board.remove(slot(LffBay, 0));
    assert_eq!(
        why(&bare_board, slot(LffBay, 0), "drive/hdd_sas_8t"),
        "rule.no_sas_port"
    );
    // Taking out the adapter by swapping it for a network card would stop them.
    assert_eq!(why(&design, slot(Card, 0), "nic/gbe_2"), "rule.would_stop");

    let nvme = bare("r224", "tern_m36s");
    assert_eq!(
        why(&nvme, slot(U2Bay, 0), "drive/ssd_sata_480"),
        "rule.bay_u2"
    );
    assert_eq!(
        why(&nvme, slot(U2Bay, 0), "drive/nvme_u2_3t8"),
        "rule.no_u2_port"
    );
}

#[test]
fn power_supplies_must_match_and_carry_the_load() {
    use SlotKind::{Card, Psu};
    let registry = registry();
    let design = preset(&registry, "web");
    let why = |design: &Design, at, part| refusal(&registry, design, at, part).key;
    assert_eq!(why(&design, slot(Psu, 1), "psu/atx_750"), "rule.psu_size");
    assert_eq!(why(&design, slot(Psu, 1), "psu/crps_800"), "rule.psu_mixed");

    let mut single = design.clone();
    single.remove(slot(Psu, 1));
    assert_eq!(warnings(&report(&registry, &single)), ["warn.one_supply"]);
    let mut none = single.clone();
    none.remove(slot(Psu, 0));
    assert_eq!(keys(&report(&registry, &none).missing), ["need.psu"]);

    // Two processors, 16 modules and a hungry accelerator.
    let mut hungry = preset(&registry, "compute");
    hungry.chassis = id("chassis/g448");
    assert!(report(&registry, &hungry).complete());
    hungry.set(slot(Card, 3), id("accelerator/nova_x9"));
    let overloaded = report(&registry, &hungry);
    assert!(overloaded.figures.max_w > 800);
    assert_eq!(warnings(&overloaded), ["warn.not_redundant"]);
    hungry.remove(slot(Psu, 1));
    assert_eq!(
        keys(&report(&registry, &hungry).missing),
        ["need.more_power"]
    );

    let figures = report(&registry, &design).figures;
    assert!(figures.idle_w < figures.max_w);
    // Supplies lose a little on the way.
    assert!(figures.wall_w > figures.max_w);
    assert!(figures.wall_w < figures.max_w * 12 / 10);
}

#[test]
fn a_board_must_fit_the_case() {
    let registry = registry();
    let design = bare("pizzabox_s", "ostrel_m47d");
    assert_eq!(
        keys(&report(&registry, &design).missing)[0],
        "rule.board_size"
    );
    let why = refusal(
        &registry,
        &design,
        slot(SlotKind::Cpu, 0),
        "cpu/ridgeline_5516",
    );
    assert_eq!(why.key, "rule.board_size");
}

fn new_game(registry: &Registry) -> GameState {
    GameState::new(
        registry,
        &NewGame {
            start: id("start/starter_room"),
            region: id("region/na"),
            place: None,
            company_name: "Test".into(),
            failure_percent: 100,
            late_percent: 0,
            terms: Default::default(),
            complexity: Default::default(),
            levels: None,
            seed: 7,
        },
    )
    .unwrap()
}

fn order(design: &Design, count: u8) -> Command {
    Command::OrderServers {
        name: "Web".into(),
        design: design.clone(),
        count,
    }
}

#[test]
fn ordered_servers_arrive_when_their_slowest_part_does() {
    let registry = registry();
    let mut game = new_game(&registry);
    // What the start gave is in the store already.
    let given = game.plant().stored().count();
    let design = preset(&registry, "web");
    let each = price(&registry, &design).unwrap();
    let cash = game.company().cash;
    assert_eq!(
        game.quote(&registry, &order(&design, 2)).cost.cents(),
        each.cents() * 2
    );
    game.apply(&registry, &order(&design, 2)).unwrap();
    assert_eq!(cash.minus(game.company().cash).cents(), each.cents() * 2);

    // The case and board take twelve hours; everything else is quicker.
    let wait = delivery_minutes(&registry, &design);
    assert_eq!(wait, 12 * 60 + ASSEMBLY_MINUTES);
    for _ in 1..wait {
        game.step(&registry);
    }
    assert_eq!(
        (
            game.shop().orders().len(),
            game.plant().stored().collect::<Vec<_>>().len()
        ),
        (1, given)
    );
    game.step(&registry);
    assert_eq!(
        (
            game.shop().orders().len(),
            game.plant().stored().collect::<Vec<_>>().len()
        ),
        (0, given + 2)
    );
    let numbers: Vec<u32> = game
        .plant()
        .stored()
        .filter(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Server { .. }))
        .map(|(number, _)| number)
        .collect();
    assert_ne!(numbers[0], numbers[1]);

    // Large or high-end parts take days.
    let mut large = preset(&registry, "compute");
    for index in 0..2 {
        large.set(slot(SlotKind::Cpu, index), id("cpu/ridgeline_8548"));
        large.set(slot(SlotKind::Cooler, index), id("cooler/m47_1u"));
    }
    assert_eq!(
        delivery_minutes(&registry, &large),
        72 * 60 + ASSEMBLY_MINUTES
    );
}

#[test]
fn a_cancelled_order_is_refunded_in_full() {
    let registry = registry();
    let mut game = new_game(&registry);
    let cash = game.company().cash;
    game.apply(&registry, &order(&preset(&registry, "web"), 3))
        .unwrap();
    let number = game.shop().orders()[0].number;
    game.apply(&registry, &Command::CancelOrder { number })
        .unwrap();
    assert_eq!(game.company().cash, cash);
    assert!(game.shop().orders().is_empty());
    assert_eq!(
        game.apply(&registry, &Command::CancelOrder { number }),
        Err(CommandError::UnknownOrder)
    );
}

#[test]
fn only_complete_designs_of_parts_on_sale_can_be_ordered() {
    let registry = registry();
    let mut game = new_game(&registry);
    let before = game.hash();
    let web = preset(&registry, "web");
    let mut refused = |command: Command| {
        let error = game.apply(&registry, &command).unwrap_err();
        assert_eq!(game.hash(), before);
        error
    };
    let mut unfinished = web.clone();
    unfinished.remove(slot(SlotKind::Cooler, 0));
    assert_eq!(refused(order(&unfinished, 1)), CommandError::BadDesign);
    assert_eq!(refused(order(&web, 0)), CommandError::NothingToDo);
    assert_eq!(refused(order(&web, 21)), CommandError::TooMuchAtOnce);
    // Not on sale until September 2027, and the game begins in January.
    let mut early = preset(&registry, "compute");
    for index in 0..2 {
        early.set(slot(SlotKind::Card, index * 3), id("accelerator/ember_a2"));
    }
    early.chassis = id("chassis/g448");
    early.set(slot(SlotKind::Card, 1), id("accelerator/nova_x9"));
    assert_eq!(refused(order(&early, 1)), CommandError::NotSold);

    let mut dear = preset(&registry, "compute");
    for index in 0..16 {
        dear.set(slot(SlotKind::Memory, index), id("memory/ddr5r_64"));
    }
    assert_eq!(refused(order(&dear, 8)), CommandError::NotEnoughCash);
    // The biggest modules are only sold to firms with a name.
    for index in 0..16 {
        dear.set(slot(SlotKind::Memory, index), id("memory/ddr5r_128"));
    }
    assert_eq!(refused(order(&dear, 1)), CommandError::NeedsReputation);
}

#[test]
fn designs_can_be_saved_replaced_and_deleted() {
    let registry = registry();
    let mut game = new_game(&registry);
    let cash = game.company().cash;
    // An unfinished design can be saved.
    let unfinished = bare("r104", "tern_m17a");
    let save = |number, name: &str, design: &Design| Command::SaveDesign {
        number,
        name: name.into(),
        design: design.clone(),
    };
    game.apply(&registry, &save(None, "First", &unfinished))
        .unwrap();
    let number = game.shop().designs()[0].number;
    let web = preset(&registry, "web");
    game.apply(&registry, &save(Some(number), "Better", &web))
        .unwrap();
    assert_eq!(game.shop().designs().len(), 1);
    assert_eq!(game.shop().design(number).unwrap().name, "Better");
    assert_eq!(game.shop().design(number).unwrap().design, web);
    assert_eq!(
        game.apply(&registry, &save(None, "  ", &web)),
        Err(CommandError::InvalidName)
    );
    game.apply(&registry, &Command::DeleteDesign { number })
        .unwrap();
    assert_eq!(
        game.apply(&registry, &save(Some(number), "Gone", &web)),
        Err(CommandError::UnknownDesign)
    );
    // Designing costs nothing.
    assert_eq!(game.company().cash, cash);
}

#[test]
fn a_dense_case_takes_a_front_full_of_small_drives() {
    let registry = registry();
    for (case, bays) in [("chassis/r112s", 12), ("chassis/r224s", 24)] {
        let case = &registry.chassis[&id(case)].spec.item;
        assert_eq!((case.sff_bays, case.lff_bays, case.u2_bays), (bays, 0, 0));
    }
    for (board, ports) in [
        ("motherboard/tern_m17s", 14),
        ("motherboard/ostrel_m47v", 16),
    ] {
        assert!(registry.motherboard[&id(board)].spec.item.sata_ports == ports);
        assert!(ports >= 12);
    }
}
