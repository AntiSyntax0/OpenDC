use opendc_data::Id;
use opendc_data::defs::SlotKind;
use opendc_sim::server::{Design, Slot, report, slot_count};
use opendc_ui::Event;

use super::builder::{Builder, Stage};
use super::*;
use crate::hud::tests::Harness;

const KINDS: [SlotKind; 9] = [
    SlotKind::Cpu,
    SlotKind::Cooler,
    SlotKind::Memory,
    SlotKind::Card,
    SlotKind::LffBay,
    SlotKind::SffBay,
    SlotKind::U2Bay,
    SlotKind::M2Slot,
    SlotKind::Psu,
];

fn open() -> Harness {
    let mut h = Harness::new();
    Screen::Servers.open(&mut h.ui);
    h
}

fn id(text: &str) -> Id {
    text.parse().unwrap()
}

/// The top left of the window's contents.
fn corner(h: &Harness) -> (i32, i32) {
    let window = h.ui.window_rect(Screen::Servers.id()).unwrap();
    (window.x + 4, window.y + 16)
}

/// Draws once, then lets whatever it asked for happen.
fn draw(h: &mut Harness) {
    let actions = h.pass(Event::Idle, 0);
    apply(h, actions);
}

fn apply(h: &mut Harness, actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::Issue(command) => h.clock.apply(&h.registry, &command).unwrap(),
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn click(h: &mut Harness, at: (i32, i32)) {
    let actions = h.click(at);
    apply(h, actions);
}

fn builder(h: &Harness) -> &Builder {
    h.hud.servers.builder.as_ref().unwrap()
}

fn design(h: &Harness) -> &Design {
    builder(h).design.as_ref().unwrap()
}

#[test]
fn every_ready_made_design_can_be_ordered_as_it_is() {
    let h = open();
    let found = presets(&h.registry);
    assert_eq!(found.len(), h.registry.server_design.len());
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
    };
    for (id, design) in found {
        let stop = blocked(&world, &h.hud.strings, "x", &design, 1);
        assert_eq!(stop, None, "{id}");
    }
}

#[test]
fn the_servers_window_has_all_of_its_text() {
    let mut h = open();
    // With nothing saved or ordered.
    for tab in [Tab::Designs, Tab::Builder, Tab::Orders] {
        h.hud.servers.tab = tab;
        draw(&mut h);
    }
    h.hud.servers.tab = Tab::Designs;
    for (preset, _) in presets(&h.registry) {
        h.hud.servers.chosen = Some(Entry::Preset(preset.clone()));
        draw(&mut h);
        // Every slot of each, with every part on offer for it.
        assert!(h.hud.build_preset(&h.registry, &preset));
        for kind in KINDS {
            for index in 0..slot_count(&h.registry, design(&h), kind) {
                let slot = Slot::new(kind, index);
                h.hud.servers.builder.as_mut().unwrap().slot = slot;
                draw(&mut h);
            }
        }
        for stage in [Stage::Case, Stage::Board] {
            h.hud.servers.builder.as_mut().unwrap().stage = stage;
            draw(&mut h);
        }
        h.hud.servers.tab = Tab::Designs;
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// Every case, board and part, picked out one after another, so that each
/// description, refusal and warning is put into words.
#[test]
fn every_part_can_be_picked_out() {
    let mut h = open();
    assert!(
        h.hud
            .build_preset(&h.registry, &id("base:server_design/web"))
    );
    let parts: Vec<Id> = h.hud.parts.keys().cloned().collect();
    for part in &parts {
        for stage in [Stage::Case, Stage::Board, Stage::Parts] {
            let builder = h.hud.servers.builder.as_mut().unwrap();
            builder.stage = stage;
            builder.candidate = Some(part.clone());
            draw(&mut h);
        }
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// Parts thrown into slots that cannot take them are named as faults and put
/// into words.
#[test]
fn a_broken_design_explains_itself() {
    let mut h = open();
    assert!(
        h.hud
            .build_preset(&h.registry, &id("base:server_design/web"))
    );
    let parts: Vec<Id> = h.hud.parts.keys().cloned().collect();
    for part in parts {
        let mut broken = design(&h).clone();
        for kind in KINDS {
            if slot_count(&h.registry, &broken, kind) > 0 {
                broken.set(Slot::new(kind, 0), part.clone());
            }
        }
        for fault in report(&h.registry, &broken).faults {
            let text = say(&h.hud.strings, &fault.reason);
            assert!(!text.contains('{') && !text.contains("rule."), "{text}");
        }
        h.hud.servers.builder.as_mut().unwrap().design = Some(broken);
        draw(&mut h);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_ready_made_design_can_be_copied_and_ordered() {
    let mut h = open();
    draw(&mut h);
    let (x, y) = corner(&h);
    let window = h.ui.window_rect(Screen::Servers.id()).unwrap();
    let right = x + LIST_WIDTH + 4;
    let foot = window.bottom() - 4 - BUTTON / 2;
    // "Save a copy", the middle button of the bottom line.
    let third = (window.right() - 4 - right) / 3;
    click(&mut h, (right + third + third / 2, foot));
    let saved = h.clock.game().shop().designs().len();
    assert_eq!(saved, 1, "at {x},{y}");
    draw(&mut h);
    // One more, then order both.
    let line = foot - BUTTON - 3;
    click(&mut h, (right + 48, line));
    assert_eq!(h.hud.servers.extra, 1);
    click(&mut h, (right + 100, line));
    let orders = h.clock.game().shop().orders();
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].count, 2);
    assert_eq!(h.hud.servers.tab, Tab::Orders);

    draw(&mut h);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    // Cancel it again.
    click(&mut h, (x + 60, foot));
    assert!(h.clock.game().shop().orders().is_empty());
}

#[test]
fn the_storage_list_fills_as_orders_arrive() {
    let mut h = open();
    let (_, design) = presets(&h.registry).swap_remove(0);
    let command = Command::OrderServers {
        name: "Web".to_owned(),
        design,
        count: 3,
    };
    h.clock.apply(&h.registry, &command).unwrap();
    h.hud.servers.tab = Tab::Orders;
    draw(&mut h);
    h.clock.skip(30 * 24 * 60);
    draw(&mut h);
    assert_eq!(h.clock.game().shop().storage().len(), 3);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_new_design_goes_case_then_board_then_parts() {
    let mut h = open();
    draw(&mut h);
    let (x, y) = corner(&h);
    let window = h.ui.window_rect(Screen::Servers.id()).unwrap();
    let foot = window.bottom() - 4 - BUTTON / 2;
    // "New design", under the list.
    click(&mut h, (x + 50, foot));
    assert_eq!(h.hud.servers.tab, Tab::Builder);
    assert_eq!(builder(&h).stage, Stage::Case);
    // The first case offered, then "Use this case".
    draw(&mut h);
    let first_row = (x + 40, y + 19 + 13 + 15 + 8);
    click(&mut h, first_row);
    let use_it = (window.right() - 60, foot);
    click(&mut h, use_it);
    assert_eq!(builder(&h).stage, Stage::Board);
    // Boards that fit come first.
    draw(&mut h);
    click(&mut h, first_row);
    click(&mut h, use_it);
    assert_eq!(builder(&h).stage, Stage::Parts);
    assert!(design(&h).parts().is_empty());
    assert!(
        builder(&h).name.ends_with(" design"),
        "{}",
        builder(&h).name
    );

    // The cheapest processor that fits, then "Fit".
    draw(&mut h);
    click(&mut h, (x + 40, y + 19 + 41 + 15 + 8));
    let fit = (x + 26, window.bottom() - 4 - BUTTON - 3 - BUTTON / 2);
    click(&mut h, fit);
    assert_eq!(design(&h).parts().len(), 1);
    assert!(report(&h.registry, design(&h)).faults.is_empty());
    assert!(builder(&h).unsaved());

    // "Save" keeps it, and it is no longer unsaved.
    click(&mut h, (window.right() - 4 - 140 + 27, foot));
    draw(&mut h);
    assert_eq!(h.clock.game().shop().designs().len(), 1);
    assert!(!builder(&h).unsaved());
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn unsaved_work_is_only_thrown_away_when_asked_twice() {
    let mut h = open();
    assert!(
        h.hud
            .build_preset(&h.registry, &id("base:server_design/web"))
    );
    assert!(!builder(&h).unsaved());
    let builder_mut = h.hud.servers.builder.as_mut().unwrap();
    let removed = Slot::new(SlotKind::Psu, 0);
    builder_mut.design.as_mut().unwrap().remove(removed);
    assert!(builder(&h).unsaved());

    h.hud.servers.tab = Tab::Designs;
    draw(&mut h);
    let (x, _) = corner(&h);
    let window = h.ui.window_rect(Screen::Servers.id()).unwrap();
    let new = (x + 50, window.bottom() - 4 - BUTTON / 2);
    click(&mut h, new);
    assert_eq!(h.hud.servers.tab, Tab::Designs);
    assert!(builder(&h).design.is_some());
    click(&mut h, new);
    assert_eq!(h.hud.servers.tab, Tab::Builder);
    assert!(builder(&h).design.is_none());
}

#[test]
fn names_are_never_used_twice() {
    let mut h = Harness::new();
    let design = presets(&h.registry).swap_remove(0).1;
    let long = "x".repeat(MAX_NAME_CHARS + 5);
    for _ in 0..3 {
        let world = World {
            registry: &h.registry,
            game: h.clock.game(),
        };
        let command = Command::SaveDesign {
            number: None,
            name: unused_name(&world, &long),
            design: design.clone(),
        };
        h.clock.apply(&h.registry, &command).unwrap();
    }
    let names: Vec<&str> = h
        .clock
        .game()
        .shop()
        .designs()
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names[0].len(), MAX_NAME_CHARS);
    assert!(
        names[1].ends_with(" 2") && names[2].ends_with(" 3"),
        "{names:?}"
    );
}
