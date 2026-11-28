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
