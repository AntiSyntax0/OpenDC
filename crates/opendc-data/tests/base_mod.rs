//! Checks the base game that ships in `mods/base`.

use std::path::Path;

use opendc_data::defs::{DriveForm, DriveInterface, Service, TrayCarries, TrayMount};
use opendc_data::{Limits, LoadOutcome, Registry, discover, load};

fn base() -> LoadOutcome {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (sources, errors) = discover(&mods, Limits::default());
    assert!(errors.is_empty(), "{errors:?}");
    load(sources, None).unwrap_or_else(|e| panic!("{e}"))
}

fn registry() -> Registry {
    base().registry
}

#[test]
fn loads_cleanly() {
    let report = base().report;
    assert!(report.disabled.is_empty(), "{:?}", report.disabled);
    assert!(report.conflicts.is_empty());
}

#[test]
fn offers_both_ways_to_start() {
    let r = registry();
    let built: Vec<bool> = r
        .start
        .values()
        .map(|s| r.site[&s.spec.site].spec.building.is_some())
        .collect();
    assert!(built.contains(&true) && built.contains(&false));
}

#[test]
fn offers_a_choice_of_utilities() {
    let r = registry();
    for service in [Service::Power, Service::Internet] {
        let providers: std::collections::BTreeSet<_> = r
            .utility_plan
            .values()
            .filter(|p| p.spec.service == service)
            .map(|p| &p.spec.provider)
            .collect();
        assert!(providers.len() >= 2, "{service:?}");
    }
    for plan in r.utility_plan.values().map(|p| &p.spec) {
        // A medium voltage line, with its switchgear, takes weeks.
        assert!((2..=30).contains(&plan.install_days));
        assert!(plan.express_days.is_none_or(|days| days >= 2));
    }
}

#[test]
fn has_every_sort_of_cable_tray() {
    let r = registry();
    for mount in [TrayMount::Overhead, TrayMount::Underfloor] {
        for carries in [TrayCarries::Power, TrayCarries::Data] {
            assert!(
                r.tray
                    .values()
                    .any(|t| t.spec.mount == mount && t.spec.carries == carries)
            );
        }
    }
}

#[test]
fn has_a_broad_catalog() {
    let count = registry().part_count();
    assert!((95..=500).contains(&count), "{count} parts");
}

/// Every CPU must be usable in at least one complete, compatible server.
#[test]
fn every_cpu_can_be_built_into_a_server() {
    let r = registry();
    for (id, cpu) in &r.cpu {
        let cpu = &cpu.spec.item;
        let possible = r.motherboard.values().map(|b| &b.spec.item).any(|board| {
            board.socket == cpu.socket
                && cpu.memory_types.contains(&board.memory_type)
                && r.memory.values().any(|m| {
                    let m = &m.spec.item;
                    m.memory_type == board.memory_type && m.capacity_gb <= board.max_dimm_gb
                })
                && r.chassis.values().map(|c| &c.spec.item).any(|case| {
                    case.board_form_factors.contains(&board.form_factor)
                        && r.psu
                            .values()
                            .any(|p| p.spec.item.form_factor == case.psu_form_factor)
                        && r.cooler.values().map(|c| &c.spec.item).any(|cooler| {
                            cooler.sockets.contains(&cpu.socket)
                                && cooler.max_tdp_w >= cpu.tdp_w
                                && cooler.height_mm <= case.max_cooler_height_mm
                                && (!cooler.passive
                                    || case.airflow == opendc_data::defs::Airflow::High)
                        })
                })
        });
        assert!(possible, "{id} cannot be used");
    }
}

#[test]
fn every_part_has_somewhere_to_go() {
    let r = registry();
    let boards: Vec<_> = r.motherboard.values().map(|b| &b.spec.item).collect();
    let cases: Vec<_> = r.chassis.values().map(|c| &c.spec.item).collect();
    for (id, board) in &r.motherboard {
        let form = &board.spec.item.form_factor;
        assert!(
            cases.iter().any(|c| c.board_form_factors.contains(form)),
            "{id}"
        );
    }
    for (id, memory) in &r.memory {
        let m = &memory.spec.item;
        let fits = boards
            .iter()
            .any(|b| b.memory_type == m.memory_type && m.capacity_gb <= b.max_dimm_gb);
        assert!(fits, "{id}");
    }
    for (id, drive) in &r.drive {
        let d = &drive.spec.item;
        let fits = match (d.form, d.interface) {
            (DriveForm::M2, _) => boards.iter().any(|b| b.m2_slots > 0),
            (_, DriveInterface::NvmeU2) => cases.iter().any(|c| c.u2_bays > 0),
            (DriveForm::Lff, _) => cases.iter().any(|c| c.lff_bays > 0),
            (DriveForm::Sff, _) => cases.iter().any(|c| c.sff_bays > 0),
        };
        assert!(fits, "{id}");
        if d.interface == DriveInterface::Sas {
            let driven = r
                .controller
                .values()
                .any(|c| c.spec.item.interfaces.contains(&d.interface));
            assert!(driven, "{id} has no controller");
        }
    }
    for (id, nic) in &r.nic {
        let n = &nic.spec.item;
        let fits = cases
            .iter()
            .any(|c| c.max_card_length_mm >= n.length_mm && (c.full_height_cards || n.low_profile));
        assert!(fits, "{id}");
    }
    for (id, card) in &r.accelerator {
        let a = &card.spec.item;
        let fits = cases.iter().any(|c| {
            c.max_card_length_mm >= a.length_mm
                && c.expansion_slots >= a.slots
                && (c.full_height_cards || a.low_profile)
        });
        assert!(fits, "{id}");
    }
}

/// A new game must be able to start with hardware to buy on every platform.
#[test]
fn every_socket_has_parts_on_sale_at_the_start() {
    let r = registry();
    let date = r.start.values().map(|s| s.spec.date).min().unwrap();
    let on_sale = |from: Option<opendc_data::Date>| from.is_none_or(|f| f <= date);
    for socket in r.socket.keys() {
        assert!(
            r.cpu
                .values()
                .any(|c| &c.spec.item.socket == socket && on_sale(c.spec.listing.available_from)),
            "{socket} has no CPU"
        );
        assert!(
            r.motherboard
                .values()
                .any(|b| &b.spec.item.socket == socket && on_sale(b.spec.listing.available_from)),
            "{socket} has no board"
        );
    }
}

/// What goes wrong when a mod changes a base board in some way.
fn patched_board(set: &str) -> String {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (mut sources, _) = discover(&mods, Limits::default());
    let manifest = "id = \"tweak\"\nname = \"Tweak\"\nversion = \"1.0.0\"\napi = 1\n\
                    dependencies = { base = \"*\" }\n";
    let patch = format!("[[patch]]\ntarget = \"base:motherboard/tern_m17a\"\n{set}\n");
    sources.push(opendc_data::ModSource::from_files(
        "tweak",
        [("mod.toml", manifest.to_owned()), ("data/a.toml", patch)],
    ));
    match load(sources, None) {
        Ok(outcome) => format!("{:?}", outcome.report.disabled),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_board_layout_must_match_its_board() {
    let cases = [
        ("set = { dimm_slots = 6 }", "places 4 but the board has 6"),
        ("set = { layout = { color = \"green\" } }", "#rrggbb"),
        ("set = { layout = { socket_mm = 40 } }", "socket_mm"),
        ("set = { layout = { cpus = [[200, 40]] } }", "does not fit"),
        (
            "set = { layout = { m2 = [[14, 176], [132, 252]] } }",
            "overlaps",
        ),
    ];
    for (set, wanted) in cases {
        let told = patched_board(set);
        assert!(told.contains(wanted), "{set}: {told}");
    }
    // Without a layout the slots may be changed freely.
    let told = patched_board("set = { dimm_slots = 6 }\nunset = [\"layout\"]");
    assert_eq!(told, "[]");
}
