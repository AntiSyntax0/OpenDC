use opendc_data::{Id, ModSource, Registry, load};
use opendc_sim::{
    Command, CommandError, GameState, Money, NewGame, ReplayError, Session, TICKS_PER_DAY,
    TICKS_PER_SECOND,
};

fn registry() -> Registry {
    let base = ModSource::from_files(
        "base",
        [
            (
                "mod.toml",
                "id = \"base\"\nname = \"b\"\nversion = \"1.0.0\"\napi = 1",
            ),
            (
                "data/start.toml",
                r#"
                [[start]]
                id = "test"
                name = "Test"
                site = "base:site/field"
                date = "2027-01-30"
                cash = 1000
                loan = 10000
                loan_limit = 20000
                loan_rate_bps = 750

                [[region]]
                id = "na"
                name = "Here"
                phase_volts = 120
                line_volts = 208
                hertz = 60
                continuous_percent = 80
                hold_percent = 100

                [[site]]
                id = "field"
                name = "Field"
                width = 20
                height = 20
                land_price = 100
                tree_percent = 10
                roads = [{ x = 0, y = 18, width = 20, height = 2 }]
                plot = { x = 4, y = 4, width = 8, height = 8 }
                "#,
            ),
        ],
    );
    load(vec![base], None).unwrap().registry
}

fn options() -> NewGame {
    NewGame {
        start: "base:start/test".parse::<Id>().unwrap(),
        region: "base:region/na".parse().unwrap(),
        place: None,
        company_name: "Test Co".into(),
        failure_percent: 100,
        late_percent: 0,
        terms: Default::default(),
        complexity: Default::default(),
        levels: None,
        seed: 7,
    }
}

fn units(n: i64) -> Money {
    Money::from_units(n)
}

fn run_days(state: &mut GameState, days: u32) {
    let registry = registry();
    for _ in 0..days * TICKS_PER_DAY {
        state.step(&registry);
    }
}

#[test]
fn a_day_takes_two_minutes_at_normal_speed() {
    assert_eq!(TICKS_PER_DAY / TICKS_PER_SECOND, 120);
}

#[test]
fn a_new_game_follows_its_start() {
    let state = GameState::new(&registry(), &options()).unwrap();
    assert_eq!(state.company().cash, units(11_000));
    assert_eq!(state.company().loan, units(10_000));
    assert_eq!(state.date().to_string(), "2027-01-30");
}

#[test]
fn a_new_game_rejects_bad_choices() {
    let registry = registry();
    let mut bad = options();
    bad.company_name = "  ".into();
    assert!(GameState::new(&registry, &bad).is_err());
    let mut bad = options();
    bad.start = "base:start/none".parse().unwrap();
    assert!(GameState::new(&registry, &bad).is_err());
}

#[test]
fn days_roll_over_and_charge_exact_interest() {
    let registry = registry();
    let mut state = GameState::new(&registry, &options()).unwrap();
    for _ in 0..TICKS_PER_DAY - 1 {
        state.step(&registry);
    }
    assert_eq!(state.date().to_string(), "2027-01-30");
    state.step(&registry);
    assert_eq!(
        (state.date().to_string().as_str(), state.minute_of_day()),
        ("2027-01-31", 0)
    );

    // A year of 7.5% on 10,000 is 750, with no cents lost to rounding.
    run_days(&mut state, 364);
    assert_eq!(state.company().cash, units(11_000 - 750));
}

#[test]
fn history_is_bounded() {
    let mut state = GameState::new(&registry(), &options()).unwrap();
    run_days(&mut state, 100);
    assert_eq!(state.history().count(), 90);
    assert_eq!(
        state.history().next().unwrap().date.to_string(),
        "2027-02-09"
    );
}

#[test]
fn rejected_commands_change_nothing() {
    let registry = registry();
    let mut state = GameState::new(&registry, &options()).unwrap();
    let before = state.clone();
    let cases = [
        (
            Command::TakeLoan {
                amount: units(10_001),
            },
            CommandError::OverLoanLimit,
        ),
        (
            Command::TakeLoan {
                amount: Money::ZERO,
            },
            CommandError::AmountNotPositive,
        ),
        (
            Command::TakeLoan {
                amount: Money::from_cents(i64::MAX),
            },
            CommandError::OverLoanLimit,
        ),
        (
            Command::RepayLoan {
                amount: units(10_001),
            },
            CommandError::OverRepayment,
        ),
        (
            Command::RepayLoan { amount: units(-1) },
            CommandError::AmountNotPositive,
        ),
        (
            Command::RenameCompany {
                name: "a\nb".into(),
            },
            CommandError::InvalidName,
        ),
        (
            Command::RenameCompany {
                name: "x".repeat(41),
            },
            CommandError::InvalidName,
        ),
    ];
    for (command, error) in cases {
        assert_eq!(state.apply(&registry, &command), Err(error), "{command:?}");
        assert_eq!(state, before);
    }
}

#[test]
fn repaying_needs_cash() {
    let registry = registry();
    let mut state = GameState::new(&registry, &options()).unwrap();
    state
        .apply(
            &registry,
            &Command::RepayLoan {
                amount: units(10_000),
            },
        )
        .unwrap();
    state
        .apply(
            &registry,
            &Command::TakeLoan {
                amount: units(20_000),
            },
        )
        .unwrap();
    assert_eq!(state.company().cash, units(21_000));
    run_days(&mut state, 365);
    // Interest of 1,500 came out of cash, but 20,000 is still affordable.
    assert_eq!(state.company().cash, units(19_500));
    assert_eq!(
        state.apply(
            &registry,
            &Command::RepayLoan {
                amount: units(20_000)
            }
        ),
        Err(CommandError::NotEnoughCash)
    );
}

fn scripted_session(registry: &Registry) -> Session {
    let mut session = Session::new(registry, options()).unwrap();
    let script = [
        (
            0,
            Command::TakeLoan {
                amount: units(5_000),
            },
        ),
        (
            100,
            Command::RenameCompany {
                name: "Renamed".into(),
            },
        ),
        (
            100,
            Command::RepayLoan {
                amount: units(1_234),
            },
        ),
        (
            2_000,
            Command::BuyLand {
                area: opendc_data::geom::Rect::new(12, 4, 3, 2),
            },
        ),
        (
            9_999,
            Command::TakeLoan {
                amount: Money::from_cents(1),
            },
        ),
    ];
    for (tick, command) in script {
        while session.state().tick() < tick {
            session.step(registry);
        }
        session.issue(registry, command).unwrap();
    }
    for _ in 0..50_000 {
        session.step(registry);
    }
    session
}

#[test]
fn replays_reproduce_the_game() {
    let registry = registry();
    let session = scripted_session(&registry);
    let replay = session.replay();
    assert_eq!(&replay.run(&registry).unwrap(), session.state());

    // The state survives serialization, which saving will rely on.
    let bytes = postcard::to_stdvec(session.state()).unwrap();
    let restored: GameState = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(restored.hash(), replay.final_hash);
}

/// CI runs this on Linux, macOS and Windows, which checks that all three
/// compute the same game. If the state's layout or rules change on purpose,
/// update the number.
#[test]
fn the_scripted_game_has_the_same_hash_everywhere() {
    let session = scripted_session(&registry());
    assert_eq!(
        session.state().hash(),
        GOLDEN_HASH,
        "{:#x}",
        session.state().hash()
    );
}

// If this changes because the layout of the state did, so that earlier saves no
// longer load, raise `SAVE_VERSION` too: the updater warns players by it.
const GOLDEN_HASH: u64 = 0xacdc_057c_eae2_8dab;

#[test]
fn tampered_replays_are_detected() {
    let registry = registry();
    let good = scripted_session(&registry).replay();

    let mut replay = good.clone();
    replay.commands.remove(0);
    assert!(matches!(
        replay.run(&registry),
        Err(ReplayError::Diverged | ReplayError::Rejected { .. })
    ));

    let mut replay = good.clone();
    replay.commands.reverse();
    assert_eq!(replay.run(&registry), Err(ReplayError::BadOrder));

    let mut replay = good;
    replay.content_fingerprint ^= 1;
    assert_eq!(replay.run(&registry), Err(ReplayError::DifferentContent));
}
