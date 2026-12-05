//! Selling things out of the store.

mod common;

use common::*;
use opendc_sim::business::Event;
use opendc_sim::plant::{
    Component, Facing, Kind, Place, Placement, RESALE_PERCENT, SCRAP_PERCENT, SaleItem, WEAR_DUE,
};
use opendc_sim::{Command, CommandError as E, Money};

/// A company with some money and parts delivered to its store.
fn stocked(parts: &[(&str, u16)]) -> World {
    let mut world = World::new("na");
    world.apply_any(Command::TakeLoan {
        amount: Money::from_units(60_000),
    });
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: (19..26).map(|x| (x, 32)).collect(),
        kind: id("shelving/steel"),
    });
    world.run(DAY);
    for &(part, count) in parts {
        world.part(part, count);
    }
    world.run(30 * DAY);
    world
}

fn sell(items: Vec<SaleItem>) -> Command {
    Command::Sell { items }
}

fn listed(world: &World, part: &str) -> Money {
    let listing = world.registry.listing(&id(part)).unwrap();
    world
        .game()
        .shop()
        .charged(Money::from_units(listing.price))
}

fn share(amount: Money, percent: u32) -> Money {
    Money::from_cents(amount.cents() * i64::from(percent) / 100)
}

fn quote(world: &World, item: &SaleItem) -> Money {
    world.game().sale_quote(&world.registry, item).unwrap()
}

/// What buyers have paid in all.
fn takings(world: &World) -> Money {
    let business = world.game().business();
    let days = [business.this_month(), business.today()];
    let past = business.months().map(|m| &m.ledger);
    past.chain(days)
        .fold(Money::ZERO, |sum, l| sum.plus(l.resale))
}

fn told(world: &World, event: Event) -> bool {
    world.game().business().news().any(|n| n.event == event)
}

#[test]
fn a_rack_fetches_three_quarters_once_it_is_collected() {
    let mut world = stocked(&[("rack/open_42", 2)]);
    let rack = world.all("rack/open_42")[0];
    let item = SaleItem::Gear(rack);
    let offer = share(listed(&world, "rack/open_42"), RESALE_PERCENT);
    assert_eq!(quote(&world, &item), offer);
    let cash = world.game().company().cash;
    world.apply(sell(vec![item.clone()]));
    // It is gone from the store, and nothing is paid yet.
    assert_eq!(world.all("rack/open_42").len(), 1);
    assert_eq!(world.refused(sell(vec![item])), E::NoSuchGear);
    let sale = &world.game().shop().sales()[0];
    assert_eq!((sale.count(), sale.price()), (1, offer));
    let wait = sale.collects_tick - sale.sold_tick;
    assert!((DAY..=2 * DAY).contains(&wait), "{wait}");
    assert_eq!(world.game().company().cash, cash);
    assert_eq!(takings(&world), Money::ZERO);
    // What is sold before the truck sets out goes with it.
    let other = world.all("rack/open_42")[0];
    world.apply(sell(vec![SaleItem::Gear(other)]));
    assert_eq!(world.game().shop().sales().len(), 1);
    world.run(3 * DAY);
    assert!(world.game().shop().sales().is_empty());
    assert_eq!(takings(&world), offer.plus(offer));
    assert!(told(&world, Event::Sold));
    assert!(!told(&world, Event::SoldForLess));
}

#[test]
fn spares_sell_by_the_piece_and_cable_not_at_all() {
    let mut world = stocked(&[("breaker/na_20a_1p", 3)]);
    let part = id("breaker/na_20a_1p");
    let some = |count| SaleItem::Spare {
        part: part.clone(),
        count,
    };
    let each = share(listed(&world, "breaker/na_20a_1p"), RESALE_PERCENT);
    assert_eq!(quote(&world, &some(2)), each.plus(each));
    assert_eq!(world.refused(sell(vec![some(4)])), E::NoSuchSpare);
    assert_eq!(world.refused(sell(vec![some(0)])), E::NoSuchSpare);
    world.apply(sell(vec![some(3)]));
    assert_eq!(world.refused(sell(vec![some(1)])), E::NoSuchSpare);
    let cable = SaleItem::Spare {
        part: id("cable/cord_c13"),
        count: 1,
    };
    assert_eq!(world.refused(sell(vec![cable])), E::CannotSell);
    assert_eq!(world.refused(sell(Vec::new())), E::NothingToDo);
}

#[test]
fn what_is_worn_or_broken_fetches_less() {
    let part = "cooling_unit/indoor_7";
    let mut world = stocked(&[(part, 1)]);
    // The start gives one too, so take the newest.
    let unit = *world.all(part).last().unwrap();
    let item = SaleItem::Gear(unit);
    let full = share(listed(&world, part), RESALE_PERCENT);
    let worth = |change: &dyn Fn(&mut opendc_sim::GameState)| {
        let mut game = world.game().clone();
        change(&mut game);
        game.sale_quote(&world.registry, &item).unwrap()
    };
    assert_eq!(worth(&|_| {}), full);
    let broken = worth(&|g| g.plant_mut().wreck(unit));
    assert_eq!(broken, share(listed(&world, part), SCRAP_PERCENT));
    let faulty = worth(&|g| {
        g.plant_mut().spoil(unit);
        g.plant_mut().reveal_for_test(unit);
    });
    assert!(faulty < full && faulty > broken, "{faulty:?}");
    // A fault nobody knows of is not in the offer, but the buyer finds it.
    assert_eq!(worth(&|g| g.plant_mut().spoil(unit)), full);
    let mut game = world.game().clone();
    game.plant_mut().spoil(unit);
    game.apply(&world.registry, &sell(vec![item.clone()]))
        .unwrap();
    let sale = &game.shop().sales()[0];
    assert!(sale.price() < sale.quoted(), "{sale:?}");
    for _ in 0..3 * DAY {
        game.step(&world.registry);
    }
    let news = game.business().news();
    assert!(news.into_iter().any(|n| n.event == Event::SoldForLess));
    // Wear that has been seen counts, and more of it counts for more.
    world.apply(Command::SetLevel {
        skill: opendc_sim::Skill::Chores,
        level: opendc_sim::Complexity::Technician,
    });
    let worn = |wear| {
        let mut game = world.game().clone();
        game.plant_mut().set_wear(unit, wear);
        game.sale_quote(&world.registry, &item).unwrap()
    };
    assert!(worn(WEAR_DUE) < full);
    assert!(worn(2 * WEAR_DUE) < worn(WEAR_DUE));
    assert_eq!(worn(5 * WEAR_DUE), worn(2 * WEAR_DUE));
}

#[test]
fn an_older_drive_fetches_less() {
    // One drive sold new, and one sold used.
    let registry = registry();
    let pick = |used: bool| {
        registry
            .drive
            .iter()
            .find(|(_, d)| d.spec.listing.used == used && d.spec.listing.reputation == 0)
            .map(|(i, _)| i.clone())
            .unwrap()
    };
    for used in [false, true] {
        let part = pick(used);
        let full = part.to_string();
        let short = full.split_once(':').unwrap().1;
        let mut world = stocked(&[(short, 4)]);
        let offers: Vec<(u32, u32, Money)> = (0..4)
            .map(|index| {
                let wear = world.game().plant().spare_drives(&part)[index as usize];
                let item = SaleItem::Drive {
                    part: part.clone(),
                    index,
                };
                (wear.hours, wear.written_ppm, quote(&world, &item))
            })
            .collect();
        let most = share(listed(&world, short), RESALE_PERCENT);
        assert!(offers.iter().all(|o| o.2 <= most), "{offers:?}");
        if !used {
            assert!(offers.iter().all(|o| o.2 == most), "{offers:?}");
        }
        // A drive no more worn and no older is worth no less.
        for a in &offers {
            for b in &offers {
                if a.0 <= b.0 && a.1 <= b.1 {
                    assert!(a.2 >= b.2, "{offers:?}");
                }
            }
        }
        let all = (0..4)
            .rev()
            .map(|index| SaleItem::Drive {
                part: part.clone(),
                index,
            })
            .collect();
        world.apply(sell(all));
        let sale = &world.game().shop().sales()[0];
        let sum = offers.iter().fold(Money::ZERO, |s, o| s.plus(o.2));
        assert_eq!((sale.count(), sale.quoted()), (4, sum));
        assert!(world.game().plant().spare_drives(&part).is_empty());
    }
}

#[test]
fn a_whole_server_sells_for_its_parts_once_out_of_its_pool() {
    let mut room = room("na");
    let server = room.servers[0];
    let item = SaleItem::Gear(server);
    let world = &mut room.world;
    assert_eq!(world.refused(sell(vec![item.clone()])), E::NotInStore);
    world.apply(Command::CreatePool {
        name: "Web".into(),
        system: id("os/trestle"),
    });
    let pool = world.game().business().pools()[0].number;
    let assign = |pool| Command::AssignServer { gear: server, pool };
    world.apply(assign(Some(pool)));
    world.apply_any(Command::Remove { gear: vec![server] });
    world.settle();
    assert_eq!(world.refused(sell(vec![item.clone()])), E::SellFromPool);
    world.apply(assign(None));
    let Some(Kind::Server { design, .. }) = world.game().plant().item(server).map(|g| &g.kind)
    else {
        panic!("not a server");
    };
    let price = world.game().shop().price(&world.registry, design).unwrap();
    let offer = quote(world, &item);
    let most = share(price, RESALE_PERCENT);
    // Rounding each part down loses a few cents.
    assert!(
        offer <= most && offer >= share(price, 40),
        "{offer:?} {price:?}"
    );
    let mut dead = world.game().clone();
    dead.plant_mut().break_part(server, Some(Component::Fan));
    assert!(dead.sale_quote(&world.registry, &item).unwrap() <= offer);
    world.apply(sell(vec![item]));
    assert!(world.game().plant().item(server).is_none());
    world.run(3 * DAY);
    assert_eq!(takings(world), offer);
}

#[test]
fn a_plan_survives_the_sale_of_what_it_meant_to_use() {
    let mut world = stocked(&[("rack/open_42", 1)]);
    let rack = world.all("rack/open_42")[0];
    world.apply(Command::NewSitePlan {
        name: "More".into(),
    });
    let install = Command::Install {
        items: vec![Placement {
            gear: rack,
            place: Place::Floor {
                tile: RACK_B,
                facing: Facing::PosY,
            },
        }],
    };
    world.apply(Command::PlanEdit {
        plan: 1,
        edit: Box::new(install),
    });
    let in_plan = Command::PlanEdit {
        plan: 1,
        edit: Box::new(sell(vec![SaleItem::Gear(rack)])),
    };
    assert_eq!(world.refused(in_plan), E::NotInPlans);
    world.apply(sell(vec![SaleItem::Gear(rack)]));
    let shown = world.game().planned_world(&world.registry, 1).unwrap();
    assert!(shown.game.plant().item(rack).is_none());
    world.run(3 * DAY);
}
