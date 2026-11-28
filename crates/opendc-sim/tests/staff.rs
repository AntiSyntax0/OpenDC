mod common;

use common::{DAY, id, options, room};
use opendc_data::defs::StaffJob;
use opendc_sim::{Command, CommandError as E, Money};

#[test]
fn hiring_costs_a_fee_and_then_wages_by_the_day() {
    let mut room = room("na");
    let world = &mut room.world;
    let before = world.session.state().company().cash;
    let role = id("staff/support");
    world.apply(Command::Hire { role: role.clone() });
    let after = world.session.state().company().cash;
    assert_eq!(before.minus(after), Money::from_units(300));
    world.run(30 * DAY);
    let business = world.session.state().business();
    let paid = world
        .session
        .state()
        .history()
        .fold(Money::ZERO, |sum, d| sum.plus(d.ledger.wages));
    // The fee, and twelve three hundred and sixty-fifths of a year's pay for
    // each of thirty days.
    let days = Money::from_cents(45_000 * 12 * 30 / 365);
    let all = paid.cents() - 30_000;
    assert!((all - days.cents()).abs() <= 45_000 / 30, "{all}");

    let number = business.staff()[0].number;
    world.apply(Command::Dismiss { number });
    assert!(world.session.state().business().staff().is_empty());
    assert_eq!(world.refused(Command::Dismiss { number }), E::NothingToDo);
}

#[test]
fn logistics_and_technicians_make_things_quicker() {
    let mut room = room("na");
    let world = &mut room.world;
    let slow = world.session.state().shop().hurried(1000);
    for role in ["staff/logistics", "staff/logistics"] {
        world.apply(Command::Hire { role: id(role) });
    }
    assert_eq!(slow, 1000);
    // Two of them, but the most they can take off is two fifths.
    assert_eq!(world.session.state().shop().hurried(1000), 600);
    for _ in 0..5 {
        world.apply(Command::Hire {
            role: id("staff/senior_technician"),
        });
    }
    let power = world
        .session
        .state()
        .business()
        .staff_power(&world.registry, StaffJob::Technician);
    assert_eq!(power, 300);
}

#[test]
fn every_ticket_case_has_one_right_answer() {
    let mut options = options("na");
    options.company_name = "Desk".to_owned();
    let world = common::World::with(options);
    for (key, entry) in &world.registry.ticket {
        let hands_on = entry.spec.hands_on;
        assert_eq!(entry.spec.cases.is_empty(), hands_on, "{key}");
    }
}
