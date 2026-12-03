//! Parts on sale.

mod common;

use common::*;
use opendc_sim::business::Event;
use opendc_sim::server::Goods;

#[test]
fn a_kind_of_part_goes_on_sale_for_a_few_days() {
    let mut room = room("na");
    let world = &mut room.world;
    let list = |world: &World, kind: &str| {
        let part = world.registry.cpu.keys().next().unwrap().clone();
        let _ = kind;
        world
            .game()
            .shop()
            .goods_price(&world.registry, &Goods::Part { part, length_m: 0 })
            .unwrap()
    };
    let before = list(world, "cpu");
    let mut seen = None;
    for _ in 0..200 {
        world.run(DAY);
        if let Some((kind, off)) = world.game().shop().sale() {
            seen = Some((kind.to_owned(), off));
            break;
        }
    }
    let (kind, off) = seen.expect("a sale in 200 days");
    assert!((15..=35).contains(&off));
    assert!(world.game().business().sale_days() >= 3);
    if kind == "cpu" {
        assert!(list(world, "cpu") < before);
    }
    let told = world
        .game()
        .business()
        .news()
        .any(|n| n.event == Event::SaleBegins);
    assert!(told);
    world.run(6 * DAY);
    assert!(world.game().shop().sale().is_none());
    assert_eq!(list(world, "cpu"), before);
}
