//! Planning: changes that are drawn up first and carried out later.

mod common;

use common::*;
use opendc_data::geom::Rect;
use opendc_sim::planning::{Lock, Planned, PlannedWorld, is_planned};
use opendc_sim::plant::{End, Facing, Kind, LinkSpec, Place, Placement};
use opendc_sim::{Command, CommandError as E, GameState};

const PLAN: u32 = 1;

/// The usual room, with money to spare and an empty plan.
fn planning_room() -> Room {
    let mut room = room("na");
    let company = room.world.game().company();
    let amount = company.loan_limit.minus(company.loan);
    room.world.apply_any(Command::TakeLoan { amount });
    room.world.apply(Command::NewSitePlan {
        name: "More".into(),
    });
    room
}

fn edit(world: &mut World, edit: Command) {
    world.apply(Command::PlanEdit {
        plan: PLAN,
        edit: Box::new(edit),
    });
}

fn shown(world: &World) -> PlannedWorld {
    world.game().planned_world(&world.registry, PLAN).unwrap()
}

fn items(world: &World) -> Vec<(u32, Planned)> {
    world
        .game()
        .plan(PLAN)
        .unwrap()
        .items()
        .map(|(id, i)| (id, i.change.clone()))
        .collect()
}

/// The gear of one part that a plan has, in its own store or in place.
fn planned_of(game: &GameState, part: &str) -> Vec<u32> {
    let wanted = id(part);
    game.plant()
        .gear()
        .filter(|&(n, g)| is_planned(n) && g.kind.part() == Some(&wanted))
        .map(|(n, _)| n)
        .collect()
}

/// Plans a second rack with a web server in it, cabled to the first rack's
/// switch.
fn plan_a_rack(room: &mut Room) {
    let world = &mut room.world;
    edit(
        world,
        Command::OrderParts {
            part: id("rack/open_42"),
            length_m: 0,
            count: 1,
        },
    );
    let rack = planned_of(&shown(world).game, "rack/open_42")[0];
    edit(
        world,
        Command::Install {
            items: vec![Placement {
                gear: rack,
                place: Place::Floor {
                    tile: RACK_B,
                    facing: Facing::PosY,
                },
            }],
        },
    );
    edit(
        world,
        Command::LayTrays {
            tiles: run_of((21, 31), RACK_B),
            kind: id("tray/data_overhead"),
        },
    );
    edit(
        world,
        Command::OrderServers {
            name: "More web".into(),
            design: web(&world.registry),
            count: 1,
        },
    );
    let server = shown(world)
        .game
        .plant()
        .gear()
        .find(|(n, g)| is_planned(*n) && matches!(g.kind, Kind::Server { .. }))
        .unwrap()
        .0;
    edit(
        world,
        Command::Install {
            items: vec![Placement {
                gear: server,
                place: Place::Rack { rack, unit: 1 },
            }],
        },
    );
    edit(
        world,
        Command::Connect {
            links: vec![LinkSpec::new(
                End::Net {
                    gear: server,
                    port: 0,
                },
                End::Net {
                    gear: room.switch,
                    port: 5,
                },
                id("cable/cat6"),
            )],
        },
    );
}

/// What is built, as far as planning could change it.
fn built(game: &GameState) -> impl PartialEq + std::fmt::Debug + use<> {
    (
        game.campus().clone(),
        game.plant().clone(),
        game.shop().clone(),
        game.company().cash,
    )
}

#[test]
fn planning_builds_buys_and_touches_nothing() {
    let mut room = planning_room();
    let before = built(room.world.game());
    plan_a_rack(&mut room);
    assert_eq!(built(room.world.game()), before);

    let world = shown(&room.world);
    assert!(world.blocked.is_empty(), "{:?}", world.blocked);
    let rack = planned_of(&world.game, "rack/open_42")[0];
    assert!(world.game.plant().mounted(rack).count() == 1);
    // Three tiles of tray, a rack, a server and a cable.
    let found = items(&room.world);
    assert_eq!(
        found
            .iter()
            .filter(|(_, c)| matches!(c, Planned::New { .. }))
            .count(),
        2
    );
    assert_eq!(
        found
            .iter()
            .filter(|(_, c)| matches!(c, Planned::Cable { .. }))
            .count(),
        1,
        "{found:?}"
    );
    assert!(found.iter().any(|(_, c)| matches!(c, Planned::Tray { .. })));
}

#[test]
fn rules_count_what_is_built_and_what_is_planned_together() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    let taken = room.world.refused(Command::PlanEdit {
        plan: PLAN,
        edit: Box::new(Command::Connect {
            links: vec![LinkSpec::new(
                End::Net {
                    gear: room.servers[1],
                    port: 1,
                },
                End::Net {
                    gear: room.switch,
                    port: 5,
                },
                id("cable/cat6"),
            )],
        }),
    });
    assert_eq!(taken, E::PortTaken);
    // Another plan knows nothing of this one.
    room.world.apply(Command::NewSitePlan {
        name: "Other".into(),
    });
    room.world.apply(Command::PlanEdit {
        plan: 2,
        edit: Box::new(Command::Connect {
            links: vec![LinkSpec::new(
                End::Net {
                    gear: room.servers[1],
                    port: 1,
                },
                End::Net {
                    gear: room.switch,
                    port: 5,
                },
                id("cable/cat6"),
            )],
        }),
    });
}

#[test]
fn what_is_taken_out_of_a_plan_takes_what_needs_it_along() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    let rack = items(&room.world)
        .into_iter()
        .find(|(_, c)| matches!(c, Planned::New { gear, .. } if matches!(**gear, Kind::Rack(_))))
        .unwrap()
        .0;
    room.world.apply(Command::Unplan {
        plan: PLAN,
        items: vec![rack],
    });
    let left = items(&room.world);
    // The trays stand by themselves.
    assert!(
        left.iter().all(|(_, c)| matches!(c, Planned::Tray { .. })),
        "{left:?}"
    );
}

#[test]
fn planned_removal_waits_and_removing_planned_gear_forgets_it() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    let before = items(&room.world).len();
    let rack = planned_of(&shown(&room.world).game, "rack/open_42")[0];
    let server = shown(&room.world)
        .game
        .plant()
        .mounted(rack)
        .next()
        .unwrap()
        .0;
    edit(&mut room.world, Command::Remove { gear: vec![server] });
    assert!(shown(&room.world).game.plant().item(server).is_none());
    // The server and its cable have gone.
    assert_eq!(items(&room.world).len(), before - 2);

    let real = room.servers[0];
    edit(&mut room.world, Command::Remove { gear: vec![real] });
    let there = room.world.game().plant().item(real).unwrap().place;
    assert!(matches!(there, Place::Rack { .. }));
    let then = shown(&room.world).game.plant().item(real).unwrap().place;
    assert_eq!(then, Place::Store);
    // Putting it back where it was leaves nothing planned for it.
    edit(
        &mut room.world,
        Command::Install {
            items: vec![Placement {
                gear: real,
                place: there,
            }],
        },
    );
    assert!(
        !items(&room.world)
            .iter()
            .any(|(_, c)| matches!(c, Planned::Place { .. })),
        "{:?}",
        items(&room.world)
    );
}

#[test]
fn a_plan_that_is_carried_out_orders_what_is_missing_and_gets_built() {
    for together in [false, true] {
        let mut room = planning_room();
        plan_a_rack(&mut room);
        let world = &mut room.world;
        let review = world
            .game()
            .review_plan(&world.registry, PLAN, &[], together)
            .unwrap();
        assert_eq!(review.error, None, "{review:?}");
        assert!(review.locked.is_empty());
        assert_eq!(review.usable.len(), items(world).len());
        assert_eq!(review.gear_to_order.iter().map(|g| g.1).sum::<u32>(), 2);
        assert!(!review.parts_to_order.is_empty(), "{review:?}");
        assert!(review.cost > opendc_sim::Money::ZERO);
        let cash = world.game().company().cash;
        world.apply(Command::CarryOut {
            plan: PLAN,
            items: Vec::new(),
            together,
        });
        assert_eq!(cash.minus(world.game().company().cash), review.cost);
        assert!(world.game().plan(PLAN).unwrap().is_being_carried_out());
        // The racks are not here yet.
        assert_eq!(world.all("rack/open_42").len(), 1);
        let cash = world.game().company().cash;
        let mut rack_first = false;
        for _ in 0..30 * DAY {
            world.run(1);
            let plan = world.game().plan(PLAN).unwrap();
            let waiting = |servers: bool| {
                plan.items().any(|(_, i)| {
                    matches!(&i.change, Planned::New { gear, .. }
                        if matches!(**gear, Kind::Server { .. }) == servers)
                })
            };
            rack_first |= !waiting(false) && waiting(true);
            if plan.is_empty() {
                break;
            }
        }
        // One step at a time, the rack goes in while the server is on its way.
        assert_eq!(rack_first, !together);
        assert!(
            world.game().plan(PLAN).unwrap().is_empty(),
            "{:?}",
            items(world)
        );
        world.settle();
        assert_eq!(world.all("rack/open_42").len(), 2);
        let new_rack = world.all("rack/open_42")[1];
        let plant = world.game().plant();
        let (server, _) = plant.mounted(new_rack).next().expect("a server in it");
        assert!(!is_planned(server));
        let (_, cable) = plant
            .link_at(End::Net {
                gear: server,
                port: 0,
            })
            .expect("cabled");
        assert!(cable.installed);
        // Nothing but fees and bills has been paid since.
        assert!(cash.minus(world.game().company().cash) < opendc_sim::Money::from_units(500));
    }
}

#[test]
fn carrying_out_a_part_takes_what_it_needs_and_leaves_the_rest_planned() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    let world = &mut room.world;
    let server = items(world)
        .into_iter()
        .find(|(_, c)| {
            matches!(c, Planned::New { gear, .. } if matches!(**gear, Kind::Server { .. }))
        })
        .unwrap()
        .0;
    world.apply(Command::CarryOut {
        plan: PLAN,
        items: vec![server],
        together: false,
    });
    let plan = world.game().plan(PLAN).unwrap();
    let carried = plan.items().filter(|(_, i)| i.carried).count();
    // The server and the rack it goes in.
    assert_eq!(carried, 2, "{:?}", items(world));
    world.settle();
    world.run(20);
    let left = items(world);
    assert!(
        left.iter()
            .all(|(_, c)| matches!(c, Planned::Cable { .. } | Planned::Tray { .. })),
        "{left:?}"
    );
    // The cable that was left is now planned to the real server.
    let cable = left
        .iter()
        .find_map(|(_, c)| match c {
            Planned::Cable { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert!(!is_planned(cable.a.gear().unwrap()));
    assert!(shown(world).blocked.is_empty());
}

#[test]
fn nothing_happens_if_it_cannot_all_be_afforded() {
    let mut room = planning_room();
    // Next to nothing is left in the bank.
    let company = room.world.game().company();
    let amount = company.cash.minus(opendc_sim::Money::from_units(1_000));
    room.world.apply_any(Command::RepayLoan {
        amount: amount.min(company.loan),
    });
    let cash = room.world.game().company().cash;
    edit(
        &mut room.world,
        Command::OrderParts {
            part: id("power_unit/generator_500"),
            length_m: 0,
            count: 1,
        },
    );
    assert_eq!(room.world.game().company().cash, cash);
    let review = room
        .world
        .game()
        .review_plan(&room.world.registry, PLAN, &[], false)
        .unwrap();
    assert_eq!(review.error, Some(E::NotEnoughCash), "{review:?}");
    assert!(review.cost > cash);
    let error = room.world.refused(Command::CarryOut {
        plan: PLAN,
        items: Vec::new(),
        together: false,
    });
    assert_eq!(error, E::NotEnoughCash);
}

#[test]
fn land_not_owned_can_be_planned_on_but_not_built_on() {
    let mut room = planning_room();
    let world = &mut room.world;
    let campus = world.game().campus();
    let tile = Rect::new(0, 0, campus.width(), campus.height())
        .tiles()
        .find(|&t| !campus.owns(t) && !campus.is_road(t) && campus.floor(t).is_none())
        .unwrap();
    let floor = world.game().campus().floor(RACK_A).unwrap().kind.clone();
    let area = Rect::new(tile.0, tile.1, 1, 1);
    let lay = Command::LayFloor { area, kind: floor };
    assert_eq!(world.refused(lay.clone()), E::NotYourLand);
    edit(world, lay);
    let review = world
        .game()
        .review_plan(&world.registry, PLAN, &[], false)
        .unwrap();
    assert_eq!(
        review.locked.values().copied().collect::<Vec<_>>(),
        [Lock::Land]
    );
    assert_eq!(review.error, Some(E::NotYourLand));
}

#[test]
fn what_reputation_locks_can_be_planned_but_not_carried_out() {
    let mut room = planning_room();
    let world = &mut room.world;
    let locked = id("power_unit/transformer_2500");
    let order = Command::OrderParts {
        part: locked,
        length_m: 0,
        count: 1,
    };
    assert_eq!(world.refused(order.clone()), E::NeedsReputation);
    edit(world, order);
    plan_a_rack(&mut room);
    let world = &mut room.world;
    let review = world
        .game()
        .review_plan(&world.registry, PLAN, &[], false)
        .unwrap();
    assert_eq!(review.error, None, "{review:?}");
    assert_eq!(
        review.locked.values().copied().collect::<Vec<_>>(),
        [Lock::Reputation(1000)]
    );
    world.apply(Command::CarryOut {
        plan: PLAN,
        items: Vec::new(),
        together: false,
    });
    let plan = world.game().plan(PLAN).unwrap();
    assert!(
        plan.items()
            .any(|(i, item)| { review.locked.contains_key(&i) && !item.carried })
    );
}

#[test]
fn spares_ordered_by_a_plan_each_arrive_and_no_plan_counts_on_anothers() {
    let mut room = planning_room();
    room.world.apply(Command::NewSitePlan {
        name: "Other".into(),
    });
    for plan in [1, 2] {
        room.world.apply(Command::PlanEdit {
            plan,
            edit: Box::new(Command::OrderParts {
                part: id("rack/open_42"),
                length_m: 0,
                count: 2,
            }),
        });
    }
    for plan in [1, 2] {
        room.world.apply(Command::CarryOut {
            plan,
            items: Vec::new(),
            together: false,
        });
    }
    let coming: u16 = room
        .world
        .game()
        .shop()
        .orders()
        .iter()
        .flat_map(|o| &o.lines)
        .map(|l| l.count)
        .sum();
    assert_eq!(coming, 4);
    room.world.settle();
    room.world.run(20);
    assert_eq!(room.world.all("rack/open_42").len(), 5);
    for plan in [1, 2] {
        assert!(room.world.game().plan(plan).unwrap().is_empty());
    }
}

fn carry_all(world: &mut World) {
    world.apply(Command::CarryOut {
        plan: PLAN,
        items: Vec::new(),
        together: false,
    });
}

#[test]
fn what_is_to_be_replaced_stays_until_its_replacement_has_come() {
    let mut room = planning_room();
    let old = room.servers[0];
    let spot = room.world.game().plant().item(old).unwrap().place;
    let design = web(&room.world.registry);
    let world = &mut room.world;
    edit(world, Command::Remove { gear: vec![old] });
    edit(
        world,
        Command::OrderServers {
            name: "Newer".into(),
            design,
            count: 1,
        },
    );
    let new = shown(world)
        .game
        .plant()
        .gear()
        .find(|(n, g)| is_planned(*n) && g.place == Place::Store)
        .unwrap()
        .0;
    edit(
        world,
        Command::Install {
            items: vec![Placement {
                gear: new,
                place: spot,
            }],
        },
    );
    carry_all(world);
    // Nothing has come yet, so the old server and its cables are left alone.
    assert_eq!(world.game().plant().item(old).unwrap().place, spot);
    let end = End::Net { gear: old, port: 0 };
    assert!(world.game().plant().link_at(end).is_some());
    let waits = world.game().plan_waits(&world.registry, PLAN);
    assert!(waits.values().any(|&e| e == E::NotInStore), "{waits:?}");
    world.settle();
    world.run(20);
    world.settle();
    assert!(
        world.game().plan(PLAN).unwrap().is_empty(),
        "{:?}",
        items(world)
    );
    let plant = world.game().plant();
    assert_eq!(plant.item(old).unwrap().place, Place::Store);
    assert!(plant.gear().any(|(n, g)| n != old && g.place == spot));
}

#[test]
fn a_planned_line_gets_its_real_number_and_its_cables_follow() {
    let mut room = planning_room();
    let world = &mut room.world;
    let campus = world.game().campus();
    let (first, line) = campus
        .hookups()
        .find(|(h, _)| campus.handoff(&world.registry, *h).is_some())
        .map(|(h, hookup)| (h, hookup.subscription().plan.clone()))
        .unwrap();
    let edges: Vec<_> = campus.walls().map(|w| w.0).collect();
    let order = edges
        .into_iter()
        .map(|edge| Command::OrderHookup {
            plan: line.clone(),
            edge,
            express: false,
        })
        .find(|order| {
            let planned = Command::PlanEdit {
                plan: PLAN,
                edit: Box::new(order.clone()),
            };
            world
                .game()
                .quote(&world.registry, &planned)
                .error
                .is_none()
        })
        .expect("a wall that takes a second line");
    edit(world, order);
    let planned = shown(world)
        .game
        .campus()
        .hookups()
        .find(|(h, _)| is_planned(*h))
        .unwrap()
        .0;
    carry_all(world);
    assert!(world.game().plan(PLAN).unwrap().is_empty());
    let campus = world.game().campus();
    assert!(campus.hookup(planned).is_none());
    assert_eq!(campus.hookups().filter(|(h, _)| *h != first).count(), {
        // The power line and the new one.
        2
    });
}

#[test]
fn a_plan_that_waits_for_everything_touches_nothing_till_then() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    // A move of what is there already, which could be made at once.
    let world = &mut room.world;
    let spare = room.servers[1];
    edit(
        world,
        Command::Move {
            gear: spare,
            place: Place::Rack {
                rack: room.rack,
                unit: 20,
            },
        },
    );
    let before = world.game().plant().item(spare).unwrap().place;
    world.apply(Command::CarryOut {
        plan: PLAN,
        items: Vec::new(),
        together: true,
    });
    assert_eq!(world.game().plant().item(spare).unwrap().place, before);
    world.settle();
    world.run(20);
    world.settle();
    assert!(
        world.game().plan(PLAN).unwrap().is_empty(),
        "{:?}",
        items(world)
    );
    assert_ne!(world.game().plant().item(spare).unwrap().place, before);
}

#[test]
fn carrying_out_can_be_stopped() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    let world = &mut room.world;
    carry_all(world);
    world.apply(Command::HoldPlan { plan: PLAN });
    assert!(!world.game().plan(PLAN).unwrap().is_being_carried_out());
    let left = items(world).len();
    world.settle();
    world.run(20);
    assert_eq!(items(world).len(), left);
    // What was ordered came, and is not ordered again.
    let review = world
        .game()
        .review_plan(&world.registry, PLAN, &[], false)
        .unwrap();
    assert!(review.gear_to_order.is_empty(), "{review:?}");
}

#[test]
fn what_cannot_be_planned_is_refused() {
    let mut room = planning_room();
    let error = room.world.refused(Command::PlanEdit {
        plan: PLAN,
        edit: Box::new(Command::TakeLoan {
            amount: opendc_sim::Money::from_units(10),
        }),
    });
    assert_eq!(error, E::NotInPlans);
}

#[test]
fn a_planned_change_of_cable_is_made_with_little_downtime() {
    let mut room = planning_room();
    let world = &mut room.world;
    let end = End::Net {
        gear: room.servers[0],
        port: 0,
    };
    let (old, _) = world.game().plant().link_at(end).unwrap();
    edit(world, Command::Disconnect { links: vec![old] });
    edit(
        world,
        Command::Connect {
            links: vec![LinkSpec::new(
                end,
                End::Net {
                    gear: room.switch,
                    port: 7,
                },
                id("cable/cat6"),
            )],
        },
    );
    assert!(world.game().plant().link(old).is_some());
    world.apply(Command::CarryOut {
        plan: PLAN,
        items: Vec::new(),
        together: false,
    });
    // The old cable stays until the technician changes over.
    assert!(world.game().plant().link(old).is_some());
    assert_eq!(world.game().plant().staged().count(), 1);
    assert!(world.game().plan(PLAN).unwrap().is_empty());
    world.settle();
    assert!(world.game().plant().link(old).is_none());
}

#[test]
fn a_plan_is_kept_in_a_save() {
    let mut room = planning_room();
    plan_a_rack(&mut room);
    let game = room.world.game();
    let bytes = rmp_serde::to_vec_named(game).unwrap();
    let back: GameState = rmp_serde::from_slice(&bytes).unwrap();
    assert_eq!(&back, game);
    let replay = room.world.session.replay();
    assert_eq!(
        replay.run(&room.world.registry).unwrap().hash(),
        game.hash()
    );
}
