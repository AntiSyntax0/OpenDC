//! Bank loans: tiers, repayment and what a missed payment costs.

mod common;

use common::*;
use opendc_sim::business::Event;
use opendc_sim::{Command, CommandError as E, Money};

fn offer(name: &str) -> opendc_data::Id {
    id(&format!("loan/{name}"))
}

#[test]
fn a_loan_is_repaid_by_the_day_with_interest() {
    let mut room = room("na");
    let world = &mut room.world;
    let cash = world.game().company().cash;
    world.apply_any(Command::TakeBankLoan {
        offer: offer("starter"),
    });
    assert_eq!(
        world.game().company().cash,
        cash.plus(Money::from_units(20_000))
    );
    assert_eq!(world.game().business().bank_loans().len(), 1);
    // The same loan cannot be taken twice.
    assert_eq!(
        world.refused(Command::TakeBankLoan {
            offer: offer("starter")
        }),
        E::LoanTaken
    );
    let days = world
        .registry
        .loan
        .get(&offer("starter"))
        .unwrap()
        .spec
        .days;
    world.run((u64::from(days) + 1) * DAY);
    assert!(world.game().business().bank_loans().is_empty());
    // Every payment was made on its day.
    let news: Vec<Event> = world.game().business().news().map(|n| n.event).collect();
    assert!(!news.contains(&Event::LoanMissed), "{news:?}");
    // Paid back with some interest on top.
    let after = world.game().company().cash;
    assert!(after < cash.plus(Money::from_units(20_000)));
}

#[test]
fn bigger_loans_wait_for_a_higher_level() {
    let mut room = room("na");
    let world = &mut room.world;
    assert_eq!(
        world.refused(Command::TakeBankLoan {
            offer: offer("flagship")
        }),
        E::NeedsReputation
    );
    assert_eq!(
        world.refused(Command::TakeBankLoan {
            offer: offer("nothing")
        }),
        E::UnknownLoan
    );
}

#[test]
fn a_loan_can_be_paid_off_early() {
    let mut room = room("na");
    let world = &mut room.world;
    world.apply_any(Command::TakeBankLoan {
        offer: offer("starter"),
    });
    world.apply_any(Command::RepayBankLoan {
        offer: offer("starter"),
    });
    assert!(world.game().business().bank_loans().is_empty());
    assert_eq!(
        world.refused(Command::RepayBankLoan {
            offer: offer("starter")
        }),
        E::UnknownLoan
    );
}

#[test]
fn missed_payments_end_in_a_default_and_a_lock() {
    let mut room = room("na");
    let world = &mut room.world;
    world.apply_any(Command::TakeBankLoan {
        offer: offer("starter"),
    });
    // Spend what there is on other things, so that payments cannot be made.
    for y in (-40..120).step_by(2) {
        for x in (-40..120).step_by(2) {
            let _ = world.game_mut_try(Command::BuyLand {
                area: opendc_data::geom::Rect::new(x, y, 2, 2),
            });
        }
    }
    while world
        .game_mut_try(Command::Hire {
            role: id("staff/senior_support"),
        })
        .is_ok()
    {}
    assert!(world.game().company().cash < Money::from_units(600));
    world.run(8 * DAY);
    let news: Vec<Event> = world.game().business().news().map(|n| n.event).collect();
    assert!(news.contains(&Event::LoanMissed), "{news:?}");
    assert!(news.contains(&Event::LoanDefault), "{news:?}");
    assert!(world.game().business().bank_loans().is_empty());
    assert!(world.game().business().loans_locked_days() > 80);
    assert_eq!(
        world.refused(Command::TakeBankLoan {
            offer: offer("starter")
        }),
        E::LoanLocked
    );
}
