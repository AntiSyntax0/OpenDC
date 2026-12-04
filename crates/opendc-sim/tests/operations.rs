//! Spares kept in the store, and rush delivery.

mod common;

use common::*;
use opendc_sim::server::Goods;
use opendc_sim::{Command, CommandError as E, Complexity};

fn a_drive(world: &World) -> opendc_data::Id {
    world.registry.drive.keys().min().unwrap().clone()
}

#[test]
fn the_store_orders_up_to_the_least_it_should_keep() {
    let mut world = World::new("na");
    let part = a_drive(&world);
    world.apply(Command::SetSpareFloor {
        part: part.clone(),
        least: 3,
    });
    world.run(2 * 60);
    let coming: u16 = world
        .game()
        .shop()
        .orders()
        .iter()
        .flat_map(|o| &o.lines)
        .filter(|l| matches!(&l.goods, Goods::Part { part: p, .. } if *p == part))
        .map(|l| l.count)
        .sum();
    assert_eq!(coming, 3);
    // Once they have come, nothing more is ordered.
    world.settle();
    world.run(3 * 60);
    assert!(world.game().shop().orders().is_empty());
    // Zero stops it.
    world.apply(Command::SetSpareFloor { part, least: 0 });
    assert_eq!(world.game().business().spare_floors().count(), 0);
}

#[test]
fn rush_delivery_halves_the_wait_and_costs_half_as_much_again() {
    let mut world = World::new("na");
    let part = id("switch/gig_24");
    let wait_and_price = |world: &mut World| {
        let before = world.game().company().cash;
        world.part("switch/gig_24", 1);
        let paid = before.minus(world.game().company().cash);
        let order = world.game().shop().orders().last().unwrap();
        (order.arrives_tick - order.ordered_tick, paid.cents())
    };
    let (usual_wait, usual_price) = wait_and_price(&mut world);
    world.apply(Command::SetRush { rush: true });
    let (rush_wait, rush_price) = wait_and_price(&mut world);
    assert!(rush_wait <= usual_wait / 2 + 1, "{rush_wait} {usual_wait}");
    assert_eq!(rush_price, usual_price * 3 / 2);
    assert_eq!(
        world.refused(Command::SetRush { rush: true }),
        E::NothingToDo
    );
    let _ = part;
}

#[test]
fn these_tools_are_for_the_engineer_level_and_up() {
    let mut world = World::new("na");
    world.apply(Command::SetComplexity {
        complexity: Complexity::Technician,
    });
    assert_eq!(
        world.refused(Command::SetRush { rush: true }),
        E::NothingToDo
    );
    let part = a_drive(&world);
    assert_eq!(
        world.refused(Command::SetSpareFloor { part, least: 1 }),
        E::NothingToDo
    );
}
