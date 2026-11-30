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
    // What the start gave is there already.
    let given = [Filter::All, Filter::Racks, Filter::Devices, Filter::Parts]
        .map(|filter| found(&h, filter).len());
    let [all, racks, devices, parts] = given;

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
    assert_eq!(found(&h, Filter::Parts).len(), parts);
    look_at_everything(&mut h);

    h.clock.skip(&h.registry, 30 * 24 * 60);
    assert!(found(&h, Filter::Coming).is_empty());
    assert_eq!(found(&h, Filter::Racks).len(), racks + 1);
    assert_eq!(found(&h, Filter::Devices).len(), devices + 1);
    assert_eq!(found(&h, Filter::Parts).len(), parts + 1);
    assert!(
        found(&h, Filter::Parts)
            .iter()
            .any(|e| matches!(e, Entry::Spare(_, 12)))
    );
    assert_eq!(found(&h, Filter::All).len(), all + 3);
    look_at_everything(&mut h);
}

#[test]
fn what_is_in_the_store_can_be_sold() {
    let mut h = Harness::new();
    Screen::Inventory.open(&mut h.ui);
    let rack: Id = h.registry.rack.keys().next().unwrap().clone();
    // One that suits the region.
    let breaker: Id = h
        .registry
        .breaker
        .keys()
        .find(|&id| {
            let command = Command::OrderParts {
                part: id.clone(),
                length_m: 0,
                count: 1,
            };
            let quote = h.clock.game().quote(&h.registry, &command);
            quote.error.is_none()
        })
        .unwrap()
        .clone();
    let drive: Id = h
        .registry
        .drive
        .iter()
        .find_map(|(id, d)| (d.spec.listing.reputation == 0).then(|| id.clone()))
        .unwrap();
    let (cable, length) = h
        .registry
        .cable
        .iter()
        .find_map(|(id, c)| Some((id.clone(), *c.spec.item.lengths_m.first()?)))
        .unwrap();
    for (part, length_m, count) in [
        (rack, 0, 1),
        (breaker, 0, 2),
        (drive, 0, 3),
        (cable, length, 2),
    ] {
        let command = Command::OrderParts {
            part,
            length_m,
            count,
        };
        h.clock.apply(&h.registry, &command).unwrap();
    }
    h.clock.skip(&h.registry, 30 * 24 * 60);
    look_at_everything(&mut h);
    // Everything but the cable has a price, one at a time or all at once.
    h.hud.inventory.filter = Filter::All;
    let mut sold = 0;
    let mut refused = 0;
    loop {
        let next = found(&h, Filter::All).into_iter().find_map(|entry| {
            let world = World {
                registry: &h.registry,
                game: h.clock.game(),
                real: h.clock.game(),
            };
            let offers = offers(&world, &entry);
            let (_, items) = offers.into_iter().next_back()?;
            let command = Command::Sell { items };
            h.clock
                .game()
                .quote(&h.registry, &command)
                .error
                .is_none()
                .then_some(command)
        });
        let Some(command) = next else {
            break;
        };
        h.clock.apply(&h.registry, &command).unwrap();
        sold += 1;
        assert!(sold < 40);
    }
    for entry in found(&h, Filter::All) {
        refused += usize::from(matches!(&entry, Entry::Spare(stock, _)
            if h.registry.cable.contains_key(&stock.part)));
    }
    assert!(sold >= 3, "{sold}");
    assert!(refused >= 1);
    assert!(
        found(&h, Filter::Coming)
            .iter()
            .any(|e| matches!(e, Entry::Sale(_)))
    );
    look_at_everything(&mut h);
    let cash = h.clock.game().company().cash;
    h.clock.skip(&h.registry, 3 * 24 * 60);
    assert!(found(&h, Filter::Coming).is_empty());
    assert!(h.clock.game().company().cash > cash);
    look_at_everything(&mut h);
    // The books and the news, where the sale shows.
    Screen::Business.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    for key in [
        "ui.inventory.sell_sure",
        "ui.business.news.sold_for_less",
        "ui.business.books.resale",
        "error.cannot_sell",
        "error.no_such_spare",
        "error.sell_from_pool",
    ] {
        h.hud.strings.get(key);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}
