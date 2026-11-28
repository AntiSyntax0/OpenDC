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
    h.hud.business.pools.adding = true;
    h.hud.business.tab = Tab::Pools;
    h.pass(Event::Idle, 0);
    h.hud.business.plans.adding = true;
    h.hud.business.tab = Tab::Plans;
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}
