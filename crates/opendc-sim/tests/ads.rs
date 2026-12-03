//! Advertising: budgets, their cost and what they bring.

mod common;

use common::*;
use opendc_sim::business::{MOST_DAILY, extra_percent};
use opendc_sim::{Command, CommandError as E, Money};

#[test]
fn a_budget_is_paid_by_the_day_and_pays_back_less_for_each_coin() {
    let mut room = room("na");
    let world = &mut room.world;
    let segment = id("segment/small_business");
    assert!(extra_percent(100) < extra_percent(200));
    // Twice the money does not bring twice the shoppers.
    assert!(extra_percent(400) < 2 * extra_percent(200));
    assert!(extra_percent(MOST_DAILY) <= 150);
    world.apply_any(Command::SetAdBudget {
        segment: segment.clone(),
        daily: 100,
    });
    assert_eq!(world.game().business().ad_budget(&segment), 100);
    assert_eq!(
        world.game().business().ad_spending(),
        Money::from_units(100)
    );
    let before = world.game().company().cash;
    world.run(DAY);
    let spent = before.minus(world.game().company().cash);
    assert!(spent >= Money::from_units(100));
    let ledger = world.game().history().last().unwrap().ledger;
    assert_eq!(ledger.ads, Money::from_units(100));
    world.apply_any(Command::SetAdBudget {
        segment: segment.clone(),
        daily: 0,
    });
    assert_eq!(world.game().business().ad_spending(), Money::ZERO);
    assert_eq!(
        world.refused(Command::SetAdBudget {
            segment,
            daily: MOST_DAILY + 1
        }),
        E::TooMuchAtOnce
    );
}
