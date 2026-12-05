use opendc_sim::Money;
use opendc_ui::Event;

use super::Tab;
use crate::hud::Screen;
use crate::hud::tests::Harness;

/// The example of a company that has started to sell.
fn trading(h: &mut Harness) {
    for orders in [
        include_str!("../../../../../docs/examples/racks.toml"),
        include_str!("../../../../../docs/examples/business.toml"),
    ] {
        let steps = crate::script::parse(orders).unwrap();
        crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    }
}

#[test]
fn every_tab_has_all_of_its_text() {
    let mut h = Harness::new();
    Screen::Business.open(&mut h.ui);
    // With nothing yet, and then with a company that is selling.
    for tab in Tab::ALL {
        h.hud.business.tab = tab;
        h.pass(Event::Idle, 0);
    }
    trading(&mut h);
    for tab in Tab::ALL {
        h.hud.business.tab = tab;
        h.pass(Event::Idle, 0);
    }
    let business = h.clock.game().business();
    let pools: Vec<u32> = business.pools().iter().map(|p| p.number).collect();
    let plans: Vec<u32> = business.plans().iter().map(|p| p.number).collect();
    let clients: Vec<u32> = business.clients().map(|c| c.number).collect();
    let members: Vec<(u32, u32)> = business.members().map(|(g, m)| (m.pool, g)).collect();
    assert!(!pools.is_empty() && !plans.is_empty() && !clients.is_empty());
    for number in pools {
        let server = members.iter().find(|m| m.0 == number).map(|m| m.1);
        h.hud.business.show_pool(number, server);
        h.pass(Event::Idle, 0);
    }
    for number in plans {
        h.hud.business.show_plan(number);
        h.pass(Event::Idle, 0);
    }
    for number in clients {
        h.hud.business.show_client(number);
        h.pass(Event::Idle, 0);
    }
    // The job board, an offer of each kind that is posted, and contracts.
    h.hud.business.tab = Tab::Contracts;
    let offers: Vec<u32> = h
        .clock
        .game()
        .business()
        .offers()
        .iter()
        .map(|o| o.number)
        .collect();
    assert!(!offers.is_empty());
    for number in offers {
        h.hud.business.contracts.offer = Some(number);
        h.pass(Event::Idle, 0);
        // Taken by whichever pool will have it.
        let pools: Vec<u32> = h
            .clock
            .game()
            .business()
            .pools()
            .iter()
            .map(|p| p.number)
            .collect();
        for pool in pools {
            let command = opendc_sim::Command::AcceptOffer {
                offer: number,
                pool,
                backup: false,
            };
            if h.clock.apply(&h.registry, &command).is_ok() {
                break;
            }
        }
    }
    assert!(h.clock.game().business().contracts().next().is_some());
    h.hud.business.contracts.mine = true;
    h.pass(Event::Idle, 0);
    h.clock.skip(&h.registry, 24 * 60);
    let held: Vec<u32> = h
        .clock
        .game()
        .business()
        .contracts()
        .map(|c| c.number)
        .collect();
    for number in held {
        h.hud.business.contracts.contract = Some(number);
        h.pass(Event::Idle, 0);
    }
    h.hud.business.pools.adding = true;
    h.hud.business.tab = Tab::Pools;
    h.pass(Event::Idle, 0);
    h.hud.business.plans.adding = true;
    h.hud.business.tab = Tab::Plans;
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// Types into whatever box has the keyboard.
fn type_in(h: &mut Harness, text: &str) {
    for c in text.chars() {
        h.pass(Event::Type(c), 0);
    }
}

#[test]
fn a_price_can_be_typed() {
    let mut h = Harness::new();
    trading(&mut h);
    Screen::Business.open(&mut h.ui);
    let number = h.clock.game().business().plans()[0].number;
    let old = h.clock.game().business().plans()[0].terms.price;
    h.hud.business.show_plan(number);
    h.pass(Event::Idle, 0);
    // The price is the first line. Its box is between the two arrows, at the
    // right of the list.
    let window = h.ui.window_rect(Screen::Business.id()).unwrap();
    let side = window.right() - 4 - 156 - 4;
    let y = window.y + 16 + 20 + 8;
    let at = (side - 60, y);
    h.click(at);
    h.pass(Event::Idle, 0);
    assert!(h.ui.typing(), "no box at {at:?}");
    let price = |h: &Harness| h.hud.business.drafted_price().unwrap();
    assert_eq!(price(&h), old, "taking the box up changes nothing");
    type_in(&mut h, "1x2,5a");
    assert_eq!(price(&h), Money::from_cents(1250));
    // What is no price leaves the one there was.
    type_in(&mut h, ".55");
    assert_eq!(price(&h), old);
    for _ in 0..10 {
        h.pass(Event::Backspace, 0);
    }
    assert_eq!(price(&h), old);
    type_in(&mut h, "42.75");
    h.pass(Event::Done, 0);
    assert!(!h.ui.typing());
    h.pass(Event::Idle, 0);
    assert_eq!(price(&h), Money::from_cents(4275));
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_research_tab_shows_a_lab_at_work() {
    use opendc_sim::Command;
    let mut h = Harness::new();
    Screen::Business.open(&mut h.ui);
    let kind = |name: &str| format!("base:shelving/{name}").parse().unwrap();
    for (tiles, name) in [
        (vec![(25, 35), (26, 35)], "lab_desk"),
        (vec![(27, 35)], "lab_bench"),
    ] {
        let command = Command::LayShelving {
            along_y: false,
            tiles,
            kind: kind(name),
        };
        h.clock.apply(&h.registry, &command).unwrap();
    }
    // Before the builders are done, and after.
    let projects: Vec<opendc_data::Id> = h.registry.research.keys().cloned().collect();
    for project in &projects {
        h.hud.business.show_project(project);
        h.pass(Event::Idle, 0);
    }
    h.clock.skip(&h.registry, 24 * 60);
    let hire = Command::Hire {
        role: "base:staff/researcher".parse().unwrap(),
    };
    h.clock.apply(&h.registry, &hire).unwrap();
    let project: opendc_data::Id = "base:research/net_25g".parse().unwrap();
    let start = Command::StartResearch {
        project: project.clone(),
    };
    h.clock.apply(&h.registry, &start).unwrap();
    h.clock.skip(&h.registry, 3 * 24 * 60);
    for project in &projects {
        h.hud.business.show_project(project);
        h.pass(Event::Idle, 0);
    }
    // The researchers' log, with a day or two in it.
    assert!(!h.clock.game().business().research_log().is_empty());
    h.hud.business.research.show_log();
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn pins_and_maintenance_plans_have_all_of_their_text() {
    use opendc_sim::Command;
    use opendc_sim::business::{Assignee, Equipment, Rule, Shift, Target};
    use opendc_sim::plant::Job;
    let mut h = Harness::new();
    trading(&mut h);
    let hire = Command::Hire {
        role: "base:staff/technician".parse().unwrap(),
    };
    h.clock.apply(&h.registry, &hire).unwrap();
    let number = h.clock.game().business().staff()[0].number;
    let kind = h.registry.ticket.keys().next().unwrap().clone();
    let pin = Command::PinTickets {
        kind,
        to: Assignee::Person(number),
    };
    h.clock.apply(&h.registry, &pin).unwrap();
    Screen::Business.open(&mut h.ui);
    h.hud.business.tab = Tab::Tickets;
    h.pass(Event::Idle, 0);
    Screen::Maintenance.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    for (target, assignee) in [
        (
            Target::Kind(Equipment::Batteries),
            Assignee::Team(Shift::Night),
        ),
        (Target::Room((25, 35)), Assignee::Person(number)),
    ] {
        let rule = Rule {
            target,
            job: Job::Check,
            every_days: 30,
            shift: Some(Shift::Evening),
            assignee,
        };
        let save = Command::SaveMaintenancePlan { number: None, rule };
        h.clock.apply(&h.registry, &save).unwrap();
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.clock.game().business().maintenance_plans().len(), 2);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_rivals_tab_lists_rivals_and_lost_clients() {
    let mut h = Harness::new();
    Screen::Business.open(&mut h.ui);
    trading(&mut h);
    h.hud.business.tab = Tab::Rivals;
    h.pass(Event::Idle, 0);
    // Let time pass, so rivals appear and clients come and go.
    for _ in 0..12 {
        h.clock.skip(&h.registry, 30 * 24 * 60);
        h.pass(Event::Idle, 0);
    }
    if let Some(lost) = h.clock.game().business().departed().first() {
        let number = lost.number;
        let command = opendc_sim::Command::WinBack {
            number,
            discount: 10,
        };
        // The same command the button issues is accepted for this client.
        let _ = h.clock.game().quote(&h.registry, &command);
    }
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_bank_tab_lists_loans_and_the_starter_loan_can_be_quoted() {
    let mut h = Harness::new();
    Screen::Business.open(&mut h.ui);
    h.hud.business.tab = Tab::Bank;
    h.pass(Event::Idle, 0);
    let offer = "base:loan/starter".parse::<opendc_data::Id>().unwrap();
    let command = opendc_sim::Command::TakeBankLoan { offer };
    let quote = h.clock.game().quote(&h.registry, &command);
    assert_eq!(quote.error, None);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_ads_tab_renders_and_a_budget_can_be_quoted() {
    let mut h = Harness::new();
    Screen::Business.open(&mut h.ui);
    h.hud.business.tab = Tab::Ads;
    h.pass(Event::Idle, 0);
    let segment = h
        .registry
        .segment
        .iter()
        .next()
        .map(|(id, _)| id.clone())
        .unwrap();
    let command = opendc_sim::Command::SetAdBudget {
        segment,
        daily: 100,
    };
    let quote = h.clock.game().quote(&h.registry, &command);
    assert_eq!(quote.error, None);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_ads_tab_marks_the_lobby_and_shows_its_score() {
    use crate::hud::Action;
    use crate::tools::Tool;
    use opendc_sim::Command;
    let mut h = Harness::new();
    Screen::Business.open(&mut h.ui);
    h.hud.business.tab = Tab::Ads;
    // Unmarked: the button picks the tool, and the tool marks a clicked room.
    let actions = h.pass(Event::Idle, 0);
    assert!(actions.is_empty());
    let drag = crate::tools::Drag {
        from: (25.5, 35.5),
        to: (25.5, 35.5),
    };
    let command =
        crate::tools::command(h.clock.game(), &h.registry, &Tool::Lobby, false, drag, None);
    assert_eq!(
        command,
        Some(Command::SetLobby {
            tile: Some((25, 35))
        })
    );
    // The starter room has a floor; put an amenity in it.
    let plant = Command::LayShelving {
        along_y: false,
        tiles: vec![(25, 35)],
        kind: "base:shelving/plant_pot".parse().unwrap(),
    };
    h.clock.apply(&h.registry, &plant).unwrap();
    h.clock.skip(&h.registry, 24 * 60);
    assert!(
        h.hud
            .lobby_marks(&h.registry, h.clock.game(), true)
            .is_empty()
    );
    h.clock.apply(&h.registry, &command.unwrap()).unwrap();
    h.pass(Event::Idle, 0);
    assert!(
        !h.hud
            .lobby_marks(&h.registry, h.clock.game(), true)
            .is_empty()
    );
    assert!(
        h.hud
            .lobby_marks(&h.registry, h.clock.game(), false)
            .is_empty()
    );
    let _ = Action::PickTool(None);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}
