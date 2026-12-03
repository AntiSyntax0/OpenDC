//! Rivals: their moves, the clients they draw away, and winning clients back.

mod common;

use common::*;
use opendc_sim::business::{Event, Leaving, MOST_DISCOUNT};
use opendc_sim::{Command, CommandError as E};

#[test]
fn rivals_compete_by_reputation_and_make_news() {
    let mut room = room("na");
    let world = &mut room.world;
    let ids = |world: &World| -> Vec<String> {
        world
            .game()
            .business()
            .rivals(&world.registry)
            .map(|(id, _)| id.to_string())
            .collect()
    };
    // Those that need a name to be known are not yet in the market.
    let at_first = ids(world);
    assert!(
        at_first.iter().any(|r| r.ends_with("bargain_bytes")),
        "{at_first:?}"
    );
    assert!(
        !at_first.iter().any(|r| r.ends_with("northgate")),
        "{at_first:?}"
    );
    world.run(60 * DAY);
    let moves = world
        .game()
        .business()
        .news()
        .filter(|n| {
            matches!(
                n.event,
                Event::RivalCut | Event::RivalOutage | Event::RivalLaunch
            )
        })
        .count();
    assert!(moves > 0);
}

#[test]
fn rival_prices_follow_their_cuts() {
    let mut room = room("na");
    let world = &mut room.world;
    let registry = &world.registry;
    let rival = id("rival/bargain_bytes");
    let base = opendc_sim::business::Business::rival_price(registry, &rival, Default::default());
    assert_eq!(base, 70);
    let cut = opendc_sim::business::RivalNow {
        cut_days: 3,
        ..Default::default()
    };
    assert!(opendc_sim::business::Business::rival_price(registry, &rival, cut) < base);
}

#[test]
fn nobody_to_win_back_is_refused() {
    let mut room = room("na");
    let world = &mut room.world;
    assert_eq!(
        world.refused(Command::WinBack {
            number: 99,
            discount: 10
        }),
        E::UnknownClient
    );
    let _ = (Leaving::Rival, MOST_DISCOUNT);
}
