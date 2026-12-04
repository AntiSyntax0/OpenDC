//! Construction, using the sites and prices of the base game.

use std::path::Path;

use opendc_data::defs::{Service, TrayCarries, TrayMount};
use opendc_data::geom::{Axis, Edge, Rect};
use opendc_data::{Id, Limits, Registry, discover, load};
use opendc_sim::campus::{
    BOARDING_MINUTES, CREW_ARRIVAL_MINUTES, CREW_DRIVE_MINUTES, CREW_LEAVING_MINUTES, Caller,
    CrewPhase, FRONT_MINUTES, Land, Piece, TraySlot,
};
use opendc_sim::server::{CARRY_MINUTES, Design};
use opendc_sim::{Command, CommandError as E, GameState, Money, NewGame, Session, TICKS_PER_DAY};

fn registry() -> Registry {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (sources, errors) = discover(&mods, Limits::default());
    assert!(errors.is_empty(), "{errors:?}");
    load(sources, None)
        .unwrap_or_else(|e| panic!("{e}"))
        .registry
}

/// The same content, loaded once, for helpers that only pass time.
fn content() -> &'static Registry {
    static CONTENT: std::sync::OnceLock<Registry> = std::sync::OnceLock::new();
    CONTENT.get_or_init(registry)
}

fn id(text: &str) -> Id {
    text.parse().unwrap()
}

fn options(start: &str) -> NewGame {
    NewGame {
        start: id(&format!("base:start/{start}")),
        region: "base:region/na".parse().unwrap(),
        place: None,
        company_name: "Test Co".into(),
        failure_percent: 100,
        late_percent: 0,
        terms: Default::default(),
        complexity: Default::default(),
        levels: None,
        seed: 1,
    }
}

fn game(registry: &Registry, start: &str) -> GameState {
    GameState::new(registry, &options(start)).unwrap()
}

/// Applies a command and returns what it cost, checking that the quote agreed.
fn pay(state: &mut GameState, registry: &Registry, command: Command) -> Money {
    let quote = state.quote(registry, &command);
    let before = state.company().cash;
    assert_eq!(quote.error, None, "{command:?}");
    state.apply(registry, &command).unwrap();
    let cost = before.minus(state.company().cash);
    assert_eq!(cost, quote.cost, "{command:?}");
    cost
}

/// Checks that a command is refused for the stated reason and changes nothing.
fn refused(state: &mut GameState, registry: &Registry, command: Command, error: E) {
    let before = state.clone();
    assert_eq!(state.quote(registry, &command).error, Some(error));
    assert_eq!(state.apply(registry, &command), Err(error), "{command:?}");
    assert_eq!(*state, before);
}

fn units(n: i64) -> Money {
    Money::from_units(n)
}

fn price(registry: &Registry, floor: &str) -> i64 {
    registry.flooring[&id(floor)].spec.price
}

const CONCRETE: &str = "base:flooring/concrete";
const RAISED: &str = "base:flooring/raised";
const BLOCK: &str = "base:wall/block";
const DOOR: &str = "base:wall/door";

/// A walled and floored room on the greenfield plot, near its street side.
const ROOM: Rect = Rect::new(24, 44, 6, 5);

fn build_room(state: &mut GameState, registry: &Registry) {
    pay(
        state,
        registry,
        Command::LayFloor {
            area: ROOM,
            kind: id(CONCRETE),
        },
    );
    pay(
        state,
        registry,
        Command::BuildWalls {
            edges: ROOM.perimeter().collect(),
            kind: id(BLOCK),
        },
    );
}

/// The room's wall that faces the street.
fn front(x: i32) -> Edge {
    Edge::new(x, ROOM.y + ROOM.height, Axis::X)
}

#[test]
fn the_starter_room_is_built_and_connected() {
    let r = registry();
    let state = game(&r, "starter_room");
    let campus = state.campus();
    assert_eq!(campus.indoor_tiles(), 80);
    assert_eq!(campus.walls().count(), 36);
    assert_eq!(campus.walls().filter(|(_, w)| w.door).count(), 1);
    assert_eq!(campus.owned_tiles(), 256);
    assert_eq!(campus.capacity(Service::Power), 17);
    assert_eq!(campus.capacity(Service::Internet), 1000);
    assert!(campus.hookups().all(|(_, h)| h.trench() > 0));
}

#[test]
fn what_came_with_the_start_returns_nothing() {
    let r = registry();
    let mut state = game(&r, "starter_room");
    let number = state.campus().hookups().next().unwrap().0;
    for command in [
        Command::RemoveHookup { hookup: number },
        Command::RemoveWalls {
            edges: vec![Edge::new(23, 37, Axis::X)],
        },
        Command::RemoveFloor {
            area: Rect::new(20, 30, 2, 2),
        },
    ] {
        assert_eq!(pay(&mut state, &r, command), Money::ZERO);
    }
    refused(
        &mut state,
        &r,
        Command::SellLand {
            area: Rect::new(16, 26, 2, 2),
        },
        E::LandNotForSale,
    );
}

#[test]
fn the_countryside_follows_the_seed() {
    let r = registry();
    let mut other = options("empty_land");
    other.seed = 2;
    let a = game(&r, "empty_land");
    assert_eq!(a, game(&r, "empty_land"));
    assert_ne!(a.campus(), GameState::new(&r, &other).unwrap().campus());
}

#[test]
fn land_is_bought_next_to_what_you_own_and_sold_in_full() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let each = state.campus().land_price();
    let start = state.company().cash;

    let away = Command::BuyLand {
        area: Rect::new(2, 2, 2, 2),
    };
    refused(&mut state, &r, away, E::NotNextToYourLand);
    let road = Command::BuyLand {
        area: Rect::new(20, 56, 1, 1),
    };
    refused(&mut state, &r, road, E::OnRoad);
    let outside = Command::BuyLand {
        area: Rect::new(60, 60, 9, 9),
    };
    refused(&mut state, &r, outside, E::OutsideSite);

    // Three columns, the first of which is already owned.
    let area = Rect::new(43, 32, 3, 1);
    let cost = pay(&mut state, &r, Command::BuyLand { area });
    assert_eq!(cost, each.plus(each));
    assert_eq!(state.campus().land((45, 32)), Land::Bought);

    // Selling the nearer tile would cut off the farther one.
    let near = Command::SellLand {
        area: Rect::new(44, 32, 1, 1),
    };
    refused(&mut state, &r, near, E::WouldSplitLand);
    pay(&mut state, &r, Command::SellLand { area });
    assert_eq!(state.company().cash, start);
}

#[test]
fn building_and_demolishing_cost_nothing_overall() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let start = state.company().cash;
    build_room(&mut state, &r);
    let spent = start.minus(state.company().cash);
    let wall = r.wall[&id(BLOCK)].spec.price;
    assert_eq!(spent, units(30 * price(&r, CONCRETE) + 22 * wall));

    // Upgrading the floor charges the difference.
    let upgrade = Command::LayFloor {
        area: ROOM,
        kind: id(RAISED),
    };
    let cost = pay(&mut state, &r, upgrade);
    assert_eq!(cost, units(30 * (price(&r, RAISED) - price(&r, CONCRETE))));

    pay(
        &mut state,
        &r,
        Command::RemoveWalls {
            edges: ROOM.perimeter().collect(),
        },
    );
    pay(&mut state, &r, Command::RemoveFloor { area: ROOM });
    assert_eq!(state.company().cash, start);
}

#[test]
fn floors_and_walls_stay_on_your_own_land() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let floor = Command::LayFloor {
        area: Rect::new(10, 10, 2, 2),
        kind: id(CONCRETE),
    };
    refused(&mut state, &r, floor, E::NotYourLand);
    let wall = Command::BuildWalls {
        edges: vec![Edge::new(10, 10, Axis::X)],
        kind: id(BLOCK),
    };
    refused(&mut state, &r, wall, E::NotYourLand);
    let nothing = Command::RemoveFloor { area: ROOM };
    refused(&mut state, &r, nothing, E::NothingToDo);
    let unknown = Command::LayFloor {
        area: ROOM,
        kind: id("base:flooring/gold"),
    };
    refused(&mut state, &r, unknown, E::UnknownItem);
    let too_many = Command::BuildWalls {
        edges: vec![front(24); 1025],
        kind: id(BLOCK),
    };
    refused(&mut state, &r, too_many, E::TooMuchAtOnce);
    // The edge of your land can be walled.
    let boundary = Command::BuildWalls {
        edges: vec![Edge::new(20, 32, Axis::Y)],
        kind: id(BLOCK),
    };
    pay(&mut state, &r, boundary);
    let sell = Command::SellLand {
        area: Rect::new(19, 32, 1, 1),
    };
    refused(&mut state, &r, sell, E::NothingToDo);
}

#[test]
fn money_limits_construction_but_not_refunds() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let everything = Command::BuyLand {
        area: Rect::new(0, 0, 64, 56),
    };
    refused(&mut state, &r, everything.clone(), E::NotEnoughCash);
    // The price is still quoted, so the player can see how far off they are.
    assert!(state.quote(&r, &everything).cost > state.company().cash);
}

#[test]
fn trays_need_floors_and_under_floor_ones_need_a_raised_floor() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    build_room(&mut state, &r);
    let lay = |kind: &str, tile| Command::LayTrays {
        tiles: vec![tile],
        kind: id(&format!("base:tray/{kind}")),
    };
    let tile = (ROOM.x, ROOM.y);
    refused(
        &mut state,
        &r,
        lay("data_overhead", (21, 33)),
        E::NeedsFloor,
    );
    let under = lay("data_underfloor", tile);
    refused(&mut state, &r, under.clone(), E::NeedsRaisedFloor);
    pay(&mut state, &r, lay("data_overhead", tile));
    pay(&mut state, &r, lay("power_overhead", tile));
    pay(
        &mut state,
        &r,
        Command::LayFloor {
            area: ROOM,
            kind: id(RAISED),
        },
    );
    pay(&mut state, &r, under);
    assert_eq!(state.campus().trays().count(), 3);

    // A tray holds up the floor it needs.
    let downgrade = Command::LayFloor {
        area: ROOM,
        kind: id(CONCRETE),
    };
    refused(&mut state, &r, downgrade, E::TraysInTheWay);
    let strip = Command::RemoveFloor { area: ROOM };
    refused(&mut state, &r, strip, E::TraysInTheWay);

    let slot = TraySlot {
        tile,
        mount: TrayMount::Overhead,
        carries: TrayCarries::Data,
    };
    assert!(state.campus().tray(slot).is_some());
    let back = pay(
        &mut state,
        &r,
        Command::RemoveTrays {
            tiles: vec![tile],
            mount: slot.mount,
            carries: slot.carries,
        },
    );
    assert_eq!(
        back,
        units(-r.tray[&id("base:tray/data_overhead")].spec.price)
    );
    assert!(state.campus().tray(slot).is_none());
    assert_eq!(state.campus().trays().count(), 2);
}

fn order(plan: &str, x: i32, express: bool) -> Command {
    Command::OrderHookup {
        plan: id(&format!("base:utility_plan/{plan}")),
        edge: front(x),
        express,
    }
}

fn run(state: &mut GameState, ticks: u64) {
    for _ in 0..ticks {
        state.step(content());
    }
}

const DAY: u64 = TICKS_PER_DAY as u64;

#[test]
fn connections_cost_by_distance_and_take_days() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    build_room(&mut state, &r);
    let plan = &r.utility_plan[&id("base:utility_plan/brightwater_60")].spec;
    // The wall is at row 49 and the road at row 56.
    let trench = 56 - 49;
    let cost = pay(&mut state, &r, order("brightwater_60", 25, false));
    assert_eq!(cost, units(plan.install_fee + trench * plan.trench_fee));
    assert_eq!(state.campus().capacity(Service::Power), 0);

    run(&mut state, u64::from(plan.install_days) * DAY - 1);
    assert_eq!(state.campus().capacity(Service::Power), 0);
    run(&mut state, 1);
    assert_eq!(state.campus().capacity(Service::Power), 60);
    // Fees start once it is in service.
    assert_eq!(
        state.history().last().unwrap().ledger.utilities,
        Money::ZERO
    );
}

#[test]
fn hurrying_costs_more() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    build_room(&mut state, &r);
    let plan = &r.utility_plan[&id("base:utility_plan/brightwater_60")].spec;
    let slow = state.quote(&r, &order("brightwater_60", 25, false)).cost;
    let fast = pay(&mut state, &r, order("brightwater_60", 25, true));
    assert_eq!(fast, slow.plus(units(plan.express_fee.unwrap())));
    run(&mut state, u64::from(plan.express_days.unwrap()) * DAY);
    assert_eq!(state.campus().capacity(Service::Power), 60);
    let none = order("hedgerow_1g", 26, true);
    refused(&mut state, &r, none, E::NoExpress);
}

#[test]
fn connections_enter_through_outer_walls_only() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let bare = order("brightwater_17", 25, false);
    refused(&mut state, &r, bare.clone(), E::NeedsOuterWall);
    build_room(&mut state, &r);
    pay(
        &mut state,
        &r,
        Command::BuildWalls {
            edges: vec![front(24)],
            kind: id(DOOR),
        },
    );
    let door = order("brightwater_17", 24, false);
    refused(&mut state, &r, door, E::NeedsOuterWall);
    pay(&mut state, &r, bare);
    let taken = order("hedgerow_1g", 25, false);
    refused(&mut state, &r, taken, E::HookupHere);

    // Nothing may be built that leaves the connection without an outer wall.
    for command in [
        Command::RemoveWalls {
            edges: vec![front(25)],
        },
        Command::BuildWalls {
            edges: vec![front(25)],
            kind: id(DOOR),
        },
        Command::RemoveFloor { area: ROOM },
        Command::LayFloor {
            area: Rect::new(25, 49, 1, 1),
            kind: id(CONCRETE),
        },
    ] {
        refused(&mut state, &r, command, E::HookupInTheWay);
    }
}

#[test]
fn trenches_go_around_walls_or_not_at_all() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    build_room(&mut state, &r);
    // A connection on the far wall has to go around the building.
    let back = Edge::new(26, ROOM.y, Axis::X);
    let route = state.campus().trench_route(back).unwrap();
    let direct = (56 - ROOM.y) as usize;
    assert!(route.len() > direct, "{}", route.len());
    assert!(route.iter().all(|&t| state.campus().floor(t).is_none()));

    // Walled in completely, there is no way to the street.
    pay(
        &mut state,
        &r,
        Command::BuildWalls {
            edges: Rect::new(23, 43, 8, 7).perimeter().collect(),
            kind: id(BLOCK),
        },
    );
    let walled = order("brightwater_17", 25, false);
    refused(&mut state, &r, walled, E::NoRouteToStreet);
}

#[test]
fn plans_can_be_changed_cancelled_and_removed() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    build_room(&mut state, &r);
    let start = state.company().cash;
    let first = pay(&mut state, &r, order("brightwater_17", 25, false));
    let number = state.campus().hookups().next().unwrap().0;
    let change = |plan: &str| Command::ChangeHookup {
        hookup: number,
        plan: id(&format!("base:utility_plan/{plan}")),
        express: false,
    };
    refused(&mut state, &r, change("brightwater_60"), E::HookupBusy);
    let cancel = Command::CancelHookupChange { hookup: number };
    refused(&mut state, &r, cancel.clone(), E::HookupBusy);
    run(&mut state, 5 * DAY);
    refused(&mut state, &r, change("brightwater_17"), E::SamePlan);
    refused(&mut state, &r, change("kilnside_60"), E::OtherProvider);
    refused(&mut state, &r, change("palisade_1g"), E::OtherProvider);

    let before = state.company().cash;
    let upgrade = pay(&mut state, &r, change("brightwater_60"));
    assert!(upgrade > Money::ZERO);
    // The old plan serves until the new one is ready.
    assert_eq!(state.campus().capacity(Service::Power), 17);
    pay(&mut state, &r, cancel);
    assert_eq!(state.company().cash, before);

    pay(&mut state, &r, change("brightwater_60"));
    run(&mut state, 9 * DAY);
    assert_eq!(state.campus().capacity(Service::Power), 60);
    assert_eq!(
        state.campus().hookup(number).unwrap().paid,
        first.plus(upgrade)
    );

    // Removing it returns everything paid for it. Only the days of service,
    // interest and the room are gone.
    let fees = state.company().cash;
    let back = pay(&mut state, &r, Command::RemoveHookup { hookup: number });
    assert_eq!(back, Money::ZERO.minus(first.plus(upgrade)));
    assert_eq!(state.company().cash, fees.plus(first).plus(upgrade));
    assert!(state.company().cash < start);
    let gone = Command::RemoveHookup { hookup: number };
    refused(&mut state, &r, gone, E::UnknownHookup);
}

#[test]
fn a_year_of_service_costs_twelve_months_of_fees() {
    let r = registry();
    let mut state = game(&r, "starter_room");
    let monthly = state.campus().monthly_fees();
    assert!(monthly > Money::ZERO);
    let start = state.company().cash;
    run(&mut state, 365 * DAY);
    let spent = start.minus(state.company().cash);
    assert_eq!(spent.cents(), monthly.cents() * 12);
}

#[test]
fn construction_replays_exactly() {
    let r = registry();
    let mut session = Session::new(&r, options("empty_land")).unwrap();
    for command in [
        Command::LayFloor {
            area: ROOM,
            kind: id(RAISED),
        },
        Command::BuildWalls {
            edges: ROOM.perimeter().collect(),
            kind: id(BLOCK),
        },
        order("kilnside_17", 25, false),
        Command::LayTrays {
            tiles: vec![(24, 44), (25, 44)],
            kind: id("base:tray/power_underfloor"),
        },
    ] {
        session.issue(&r, command).unwrap();
        for _ in 0..DAY {
            session.step(&r);
        }
    }
    let replay = session.replay();
    assert_eq!(&replay.run(&r).unwrap(), session.state());
    let bytes = postcard::to_stdvec(session.state()).unwrap();
    let restored: GameState = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(&restored, session.state());
}

fn minutes(state: &mut GameState, count: u64) {
    for _ in 0..count {
        state.step(content());
    }
}

#[test]
fn the_builders_drive_up_build_in_turn_and_leave() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let area = Rect::new(24, 44, 2, 1);
    pay(
        &mut state,
        &r,
        Command::LayFloor {
            area,
            kind: id(CONCRETE),
        },
    );
    let each = u64::from(r.flooring[&id(CONCRETE)].spec.build_minutes);
    let (first, second) = (Piece::Floor((24, 44)), Piece::Floor((25, 44)));
    // Ordering takes no time, so nobody has turned up.
    assert!(state.campus().crew().is_none());
    assert_eq!(state.campus().queue().collect::<Vec<_>>(), [first, second]);
    let arrival = u64::from(CREW_ARRIVAL_MINUTES);
    assert_eq!(state.campus().minutes_of_building(), arrival + 2 * each);

    minutes(&mut state, arrival - 1);
    let crew = *state.campus().crew().unwrap();
    assert_eq!(crew.phase, CrewPhase::Arriving);
    assert_eq!(state.street().place_in_line(Caller::Builders), Some(0));
    assert!(state.campus().is_pull_over(state.campus().front_spot()));
    minutes(&mut state, 1);
    assert_eq!(state.campus().crew().unwrap().phase, CrewPhase::Working);
    assert_eq!(u64::from(state.campus().todo(first)), each);

    minutes(&mut state, each);
    assert_eq!(state.campus().todo(first), 0);
    assert_eq!(u64::from(state.campus().todo(second)), each);
    assert_eq!(state.campus().minutes_of_building(), each);

    minutes(&mut state, each);
    assert_eq!(state.campus().queue().len(), 0);
    minutes(&mut state, 1);
    assert_eq!(state.campus().crew().unwrap().phase, CrewPhase::Leaving);
    minutes(&mut state, u64::from(CREW_LEAVING_MINUTES));
    assert!(state.campus().crew().is_none());
}

#[test]
fn cancelling_work_refunds_it_and_sends_the_crew_home() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    let cash = state.company().cash;
    build_room(&mut state, &r);
    minutes(&mut state, 10);
    pay(
        &mut state,
        &r,
        Command::RemoveWalls {
            edges: ROOM.perimeter().collect(),
        },
    );
    pay(&mut state, &r, Command::RemoveFloor { area: ROOM });
    assert_eq!(state.company().cash, cash);
    assert_eq!(state.campus().queue().len(), 0);
    // Nobody has got out, so the truck just does not come.
    minutes(&mut state, 1);
    assert!(state.campus().crew().is_none());
    assert!(state.street().trucks().is_empty());
}

#[test]
fn a_crew_called_off_while_getting_out_walks_back_first() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    build_room(&mut state, &r);
    let out = u64::from(CREW_DRIVE_MINUTES) + 8;
    minutes(&mut state, out);
    pay(
        &mut state,
        &r,
        Command::RemoveWalls {
            edges: ROOM.perimeter().collect(),
        },
    );
    pay(&mut state, &r, Command::RemoveFloor { area: ROOM });
    minutes(&mut state, 1);
    let crew = *state.campus().crew().unwrap();
    assert_eq!(crew.phase, CrewPhase::Leaving);
    // Eight minutes' walk out leaves eight to walk back.
    assert_eq!(crew.minutes, BOARDING_MINUTES - 8 + 1);
    let truck = *state.street().truck(Caller::Builders).unwrap();
    assert!(truck.leaving_tick.is_some());
    minutes(&mut state, u64::from(CREW_LEAVING_MINUTES - crew.minutes));
    assert!(state.campus().crew().is_none());
    minutes(&mut state, 1);
    assert!(state.street().trucks().is_empty());
}

/// Lays one tile of concrete, which brings the builders.
fn one_tile(state: &mut GameState, registry: &Registry, x: i32) {
    pay(
        state,
        registry,
        Command::LayFloor {
            area: Rect::new(x, 44, 1, 1),
            kind: id(CONCRETE),
        },
    );
}

#[test]
fn recalled_builders_walk_back_only_while_the_truck_is_there() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    one_tile(&mut state, &r, 24);
    let each = u64::from(r.flooring[&id(CONCRETE)].spec.build_minutes);
    minutes(&mut state, u64::from(CREW_ARRIVAL_MINUTES) + each + 5);
    assert_eq!(state.campus().crew().unwrap().phase, CrewPhase::Leaving);

    // Five minutes into the walk back.
    one_tile(&mut state, &r, 25);
    minutes(&mut state, 1);
    let crew = *state.campus().crew().unwrap();
    assert_eq!(crew.phase, CrewPhase::Arriving);
    minutes(&mut state, 5);
    assert_eq!(state.campus().crew().unwrap().phase, CrewPhase::Working);

    // Once the truck has set off, it finishes leaving and comes again.
    minutes(&mut state, each + u64::from(BOARDING_MINUTES) + 5);
    one_tile(&mut state, &r, 26);
    minutes(&mut state, 1);
    assert_eq!(state.campus().crew().unwrap().phase, CrewPhase::Leaving);
    minutes(&mut state, u64::from(CREW_LEAVING_MINUTES));
    let crew = *state.campus().crew().unwrap();
    assert_eq!(crew.phase, CrewPhase::Arriving);
    minutes(&mut state, u64::from(CREW_ARRIVAL_MINUTES - crew.minutes));
    assert_eq!(state.campus().crew().unwrap().phase, CrewPhase::Working);
}

#[test]
fn the_builders_note_where_they_walk_from() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    one_tile(&mut state, &r, 24);
    one_tile(&mut state, &r, 27);
    let each = u64::from(r.flooring[&id(CONCRETE)].spec.build_minutes);
    minutes(&mut state, u64::from(CREW_ARRIVAL_MINUTES) + each);
    let crew = *state.campus().crew().unwrap();
    assert_eq!(crew.from, crew.at);
    minutes(&mut state, 1);
    let crew = *state.campus().crew().unwrap();
    assert_eq!(crew.from, Piece::Floor((24, 44)));
    assert_eq!(crew.at, Piece::Floor((27, 44)));
    assert_eq!(crew.moved_tick, state.tick());
}

#[test]
fn a_replaced_wall_stands_until_the_new_one_is_built() {
    let r = registry();
    let mut state = game(&r, "starter_room");
    let edge = Edge::new(21, 37, Axis::X);
    let build = |kind: &str| Command::BuildWalls {
        edges: vec![edge],
        kind: id(kind),
    };
    pay(&mut state, &r, build(DOOR));
    let wall = state.campus().wall(edge).unwrap();
    assert_eq!(wall.replaces, Some(id(BLOCK)));
    // Changing your mind before it is built keeps what really stands there.
    pay(&mut state, &r, build(BLOCK));
    pay(&mut state, &r, build(DOOR));
    assert_eq!(state.campus().wall(edge).unwrap().replaces, Some(id(BLOCK)));
    assert_eq!(state.campus().queue().len(), 1);
    minutes(&mut state, u64::from(TICKS_PER_DAY));
    let wall = state.campus().wall(edge).unwrap();
    assert_eq!((wall.todo, wall.replaces.clone()), (0, None));
}

#[test]
fn a_connection_waits_for_its_wall_to_be_built() {
    let r = registry();
    let mut state = game(&r, "empty_land");
    // Plenty of slow work ahead of the room in the queue.
    pay(
        &mut state,
        &r,
        Command::LayFloor {
            area: Rect::new(20, 32, 23, 10),
            kind: id(RAISED),
        },
    );
    build_room(&mut state, &r);
    let plan = "base:utility_plan/hedgerow_1g";
    pay(
        &mut state,
        &r,
        Command::OrderHookup {
            plan: id(plan),
            edge: front(26),
            express: false,
        },
    );
    let wait = u64::from(r.utility_plan[&id(plan)].spec.install_days) * u64::from(TICKS_PER_DAY);
    assert!(state.campus().minutes_of_building() < wait);
    minutes(&mut state, wait);
    let (_, hookup) = state.campus().hookups().next().unwrap();
    assert!(hookup.pending.is_none());
    assert_eq!(hookup.finished_tick, Some(wait));

    // The same order with a wall that is still waiting its turn.
    let mut slow = r.clone();
    slow.wall.get_mut(&id(BLOCK)).unwrap().spec.build_minutes = 1000;
    let mut state = game(&slow, "empty_land");
    build_room(&mut state, &slow);
    pay(
        &mut state,
        &slow,
        Command::OrderHookup {
            plan: id(plan),
            edge: front(29),
            express: false,
        },
    );
    minutes(&mut state, wait);
    let (_, hookup) = state.campus().hookups().next().unwrap();
    assert!(hookup.active.is_none(), "its wall is not built");
    let left = state.campus().minutes_of_building();
    minutes(&mut state, left);
    let (_, hookup) = state.campus().hookups().next().unwrap();
    assert!(hookup.active.is_some());
}

#[test]
fn trucks_take_turns_at_the_front_spot_and_the_wait_is_real() {
    let r = registry();
    let mut state = game(&r, "starter_room");
    // What the start gave is in the store already.
    let given = state.plant().stored().count();
    let preset = &r.server_design[&id("base:server_design/web")].spec;
    let design = Design::from_preset(&r, preset).unwrap();
    // Three orders placed together are all due at the same moment.
    for name in ["One", "Two", "Three"] {
        pay(
            &mut state,
            &r,
            Command::OrderServers {
                name: name.into(),
                design: design.clone(),
                count: 1,
            },
        );
    }
    let due = state.shop().orders()[0].arrives_tick;
    let numbers: Vec<u32> = state.shop().orders().iter().map(|o| o.number).collect();
    let [first, second, third] = [0, 1, 2].map(|i| Caller::Delivery(numbers[i]));

    let ahead = u64::from(CREW_ARRIVAL_MINUTES) + CARRY_MINUTES;
    let drive = u64::from(CREW_DRIVE_MINUTES);
    let front = u64::from(FRONT_MINUTES);
    let to_now = due - ahead + drive;
    minutes(&mut state, to_now);
    let street = state.street();
    assert_eq!(street.place_in_line(first), Some(0));
    assert_eq!(street.place_in_line(second), Some(1));
    assert_eq!(street.place_in_line(third), Some(2));
    assert!(!street.is_waiting(first) && street.is_waiting(third));

    // The first pulls forward and the rest move up.
    minutes(&mut state, front);
    let street = state.street();
    assert_eq!(street.truck(first).unwrap().space, Some(0));
    assert_eq!(street.place_in_line(second), Some(0));
    assert_eq!(street.place_in_line(third), Some(1));

    minutes(&mut state, front);
    assert_eq!(state.street().truck(second).unwrap().space, Some(1));
    assert_eq!(state.street().place_in_line(third), Some(0));

    // Each has to wait for the ones ahead, and is that much later.
    assert_eq!(state.tick(), due);
    assert_eq!(state.plant().stored().count(), given + 1);
    let mut arrived = vec![due];
    while state.plant().stored().count() < given + 3 {
        let before = state.plant().stored().count();
        state.step(content());
        if state.plant().stored().count() > before {
            arrived.push(state.tick());
        }
        assert!(state.tick() < due + 1000);
    }
    assert_eq!(arrived, [due, due + front, due + 2 * front]);

    minutes(&mut state, u64::from(CREW_LEAVING_MINUTES));
    assert!(state.street().trucks().is_empty());
    assert_eq!(state.street().line_length(), 0);
}

#[test]
fn a_cancelled_order_gives_up_its_place_in_the_line() {
    let r = registry();
    let mut state = game(&r, "starter_room");
    let preset = &r.server_design[&id("base:server_design/web")].spec;
    let design = Design::from_preset(&r, preset).unwrap();
    for name in ["One", "Two"] {
        let command = Command::OrderServers {
            name: name.into(),
            design: design.clone(),
            count: 1,
        };
        pay(&mut state, &r, command);
    }
    let due = state.shop().orders()[0].arrives_tick;
    let numbers: Vec<u32> = state.shop().orders().iter().map(|o| o.number).collect();
    minutes(&mut state, due - CARRY_MINUTES - 10);
    assert!(state.street().is_waiting(Caller::Delivery(numbers[1])));
    let cancel = Command::CancelOrder { number: numbers[0] };
    state.apply(&r, &cancel).unwrap();
    minutes(&mut state, 1);
    assert_eq!(state.street().trucks().len(), 1);
    assert_eq!(
        state.street().place_in_line(Caller::Delivery(numbers[1])),
        Some(0)
    );
}

#[test]
fn a_connection_waits_for_its_trucks_turn() {
    let r = registry();
    let mut state = game(&r, "starter_room");
    let plan = id("base:utility_plan/hedgerow_1g");
    for x in [22, 24] {
        let command = Command::OrderHookup {
            plan: plan.clone(),
            edge: Edge::new(x, 37, Axis::X),
            express: false,
        };
        pay(&mut state, &r, command);
    }
    let ready = |state: &GameState| -> Vec<u64> {
        state
            .campus()
            .hookups()
            .filter_map(|(_, h)| h.pending.as_ref().map(|o| o.ready_tick))
            .collect()
    };
    let quoted = ready(&state);
    assert_eq!(quoted[0], quoted[1]);
    minutes(&mut state, quoted[0]);
    let late = ready(&state);
    // The first is done on time; the second started a turn later.
    assert_eq!(late, [quoted[1] + u64::from(FRONT_MINUTES)]);
}
