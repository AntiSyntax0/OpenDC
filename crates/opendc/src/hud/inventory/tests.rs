use opendc_sim::Command;
use opendc_ui::Event;

use super::*;
use crate::hud::tests::Harness;

fn found(h: &Harness, filter: Filter) -> Vec<Entry> {
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    entries(&world, filter)
}

/// Draws every filter, and every line under it.
fn look_at_everything(h: &mut Harness) {
    for filter in Filter::ALL {
        h.hud.inventory.filter = filter;
        h.hud.inventory.chosen = None;
        h.pass(Event::Idle, 0);
        for entry in found(h, filter) {
            h.hud.inventory.chosen = Some(entry);
            h.pass(Event::Idle, 0);
        }
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_inventory_follows_goods_from_order_to_store() {
    let mut h = Harness::new();
    Screen::Inventory.open(&mut h.ui);
    look_at_everything(&mut h);
    assert!(found(&h, Filter::All).is_empty());

    let rack: Id = h.registry.rack.keys().next().unwrap().clone();
    // One that a new company can buy.
    let switch: Id = h
        .registry
        .switch
        .iter()
        .find_map(|(id, s)| (s.spec.listing.reputation == 0).then(|| id.clone()))
        .unwrap();
    let (cable, length) = h
        .registry
        .cable
        .iter()
        .find_map(|(id, c)| Some((id.clone(), *c.spec.item.lengths_m.first()?)))
        .unwrap();
    for (part, length_m, count) in [(rack, 0, 1), (switch, 0, 1), (cable, length, 12)] {
        let command = Command::OrderParts {
            part,
            length_m,
            count,
        };
        h.clock.apply(&h.registry, &command).unwrap();
    }
    assert_eq!(found(&h, Filter::Coming).len(), 3);
    assert!(found(&h, Filter::Parts).is_empty());
    look_at_everything(&mut h);

    h.clock.skip(&h.registry, 30 * 24 * 60);
    assert!(found(&h, Filter::Coming).is_empty());
    assert_eq!(found(&h, Filter::Racks).len(), 1);
    assert_eq!(found(&h, Filter::Devices).len(), 1);
    assert!(matches!(
        found(&h, Filter::Parts).as_slice(),
        [Entry::Spare(_, 12)]
    ));
    assert_eq!(found(&h, Filter::All).len(), 3);
    look_at_everything(&mut h);
}
