//! The 1.0 leftovers of staff and career: pinned tickets, delivery times
//! that vary, the support trade, maintenance plans, research that opens
//! software and clients, the researchers' log, AI training and tidiness.

mod common;

use common::*;
use opendc_sim::business::{
    Assignee, Equipment, LOG_KEPT, PIN_WAIT_MINUTES, PLAN_WAIT_MINUTES, Rule, Shift, Target,
};
use opendc_sim::plant::{Every, Job, Task, Trade};
use opendc_sim::server::{LEAD_SPREAD, goods_minutes};
use opendc_sim::{Command, CommandError as E, Complexity, GameState};

fn pool(world: &mut World, name: &str, system: &str) -> u32 {
    world.apply(Command::CreatePool {
        name: name.into(),
        system: id(&format!("os/{system}")),
    });
    world.game().business().pools().last().unwrap().number
}

fn hire(world: &mut World, role: &str) -> u32 {
    world.apply(Command::Hire { role: id(role) });
    world.game().business().staff().last().unwrap().number
}

fn run(world: &World, game: &mut GameState, minutes: u64) {
    for _ in 0..minutes {
        game.step(&world.registry);
    }
}

// Pinned tickets and the support desk.

/// A room selling virtual servers, with every kind of ticket pinned to the
/// night team, which nobody is on. The company's own desk is left to the
/// player, so only the one support person answers.
fn pinned_desk() -> (Room, u32) {
    let mut room = room("na");
    let servers = room.servers.clone();
    let world = &mut room.world;
    let vps = pool(world, "Virtual", "trestle");
    for gear in servers {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(vps),
        });
    }
    for name in ["vps_small", "vps_medium"] {
        let mut terms = opendc_sim::business::terms_from_template(
            &world.registry,
            &id(&format!("plan_template/{name}")),
        )
        .unwrap();
        terms.pool = Some(vps);
        world.apply(Command::SavePlan {
            number: None,
            terms: Box::new(terms),
            keep_old_prices: false,
        });
    }
    world.apply(Command::SetDeskByHand { on: true });
    let first = hire(world, "staff/support");
    let kinds: Vec<_> = world.registry.ticket.keys().cloned().collect();
    for kind in kinds {
        world.apply(Command::PinTickets {
            kind,
            to: Assignee::Team(Shift::Night),
        });
    }
    (room, first)
}

#[test]
fn a_pinned_ticket_waits_for_its_people_then_anyone_takes_it() {
    let (mut room, _) = pinned_desk();
    let world = &mut room.world;
    let kind = world.registry.ticket.keys().next().unwrap().clone();
    let night = Assignee::Team(Shift::Night);
    assert_eq!(world.game().business().pin(&kind), night);
    let again = Command::PinTickets {
        kind: kind.clone(),
        to: night,
    };
    assert_eq!(world.refused(again), E::NothingToDo);
    let nobody = Command::PinTickets {
        kind,
        to: Assignee::Person(999),
    };
    assert_eq!(world.refused(nobody), E::NothingToDo);
    // A fresh ticket for the desk, early enough in the desk's day.
    let mut minutes = 0;
    let (number, left) = loop {
        let game = world.game();
        let day = (8 * 60..19 * 60).contains(&game.minute_of_day());
        let fresh = game
            .business()
            .tickets()
            .iter()
            .find(|t| !t.hands_on && game.tick() - t.opened <= 1 && day);
        if let Some(t) = fresh {
            break (t.number, t.left);
        }
        world.run(1);
        minutes += 1;
        assert!(minutes < 120 * DAY, "no ticket came");
    };
    let left_of = |world: &World| {
        world
            .game()
            .business()
            .tickets()
            .iter()
            .find(|t| t.number == number)
            .map(|t| t.left)
    };
    // The desk leaves it alone while it waits for the night team.
    world.run(PIN_WAIT_MINUTES - 5);
    assert_eq!(left_of(world), Some(left));
    // Then it is anyone's.
    world.run(30);
    assert!(left_of(world).is_none_or(|l| l < left));
}

#[test]
fn dismissing_someone_unpins_their_tickets() {
    let (mut room, _) = pinned_desk();
    let world = &mut room.world;
    let second = hire(world, "staff/support");
    let kind = world.registry.ticket.keys().next().unwrap().clone();
    world.apply(Command::PinTickets {
        kind: kind.clone(),
        to: Assignee::Person(second),
    });
    assert_eq!(world.game().business().pin(&kind), Assignee::Person(second));
    world.apply(Command::Dismiss { number: second });
    assert_eq!(world.game().business().pin(&kind), Assignee::Anyone);
}

#[test]
fn the_desk_teaches_support_and_a_level_makes_the_desk_quicker() {
    let (mut room, first) = pinned_desk();
    let world = &mut room.world;
    let speed = |world: &World| {
        let e = world
            .game()
            .business()
            .staff()
            .iter()
            .find(|e| e.number == first);
        e.unwrap().desk_speed(&world.registry)
    };
    assert_eq!(speed(world), 100);
    for _ in 0..90 {
        let e = world
            .game()
            .business()
            .staff()
            .iter()
            .find(|e| e.number == first);
        if e.unwrap().xp[Trade::Support.index()] > 0 {
            break;
        }
        world.run(DAY);
    }
    let e = world
        .game()
        .business()
        .staff()
        .iter()
        .find(|e| e.number == first);
    assert!(
        e.unwrap().xp[Trade::Support.index()] > 0,
        "never at the desk"
    );
    world.apply(Command::SendOnCourse {
        number: first,
        trade: Trade::Support,
    });
    world.run(6 * DAY);
    let e = world
        .game()
        .business()
        .staff()
        .iter()
        .find(|e| e.number == first);
    assert_eq!(e.unwrap().level(&world.registry, Trade::Support), 2);
    assert_eq!(speed(world), 125);
}

// Delivery times.

#[test]
fn delivery_waits_vary_within_the_spread_and_rush_halves_them() {
    let mut world = World::new("na");
    let part = id("drive/m2_480");
    let usual = goods_minutes(
        &world.registry,
        &opendc_sim::server::Goods::Part {
            part: part.clone(),
            length_m: 0,
        },
    );
    let mut waits = Vec::new();
    for _ in 0..20 {
        // Two orders on one day have the same luck.
        for _ in 0..2 {
            world.apply(Command::OrderParts {
                part: part.clone(),
                length_m: 0,
                count: 1,
            });
        }
        let orders = world.game().shop().orders();
        let [a, b] = [&orders[orders.len() - 2], &orders[orders.len() - 1]];
        assert_eq!(a.arrives_tick, b.arrives_tick);
        waits.push(b.arrives_tick - b.ordered_tick);
        world.run(DAY);
    }
    for &wait in &waits {
        assert!(wait >= usual * LEAD_SPREAD.0 / 100, "{wait} of {usual}");
        assert!(wait <= usual * LEAD_SPREAD.1 / 100, "{wait} of {usual}");
    }
    let mut different = waits.clone();
    different.sort_unstable();
    different.dedup();
    assert!(different.len() >= 4, "{waits:?}");
    // Rush delivery halves whatever the dice gave.
    world.apply(Command::SetRush { rush: true });
    world.apply(Command::OrderParts {
        part,
        length_m: 0,
        count: 1,
    });
    let order = world.game().shop().orders().last().unwrap();
    let wait = order.arrives_tick - order.ordered_tick;
    assert!(wait <= usual * LEAD_SPREAD.1 / 200, "{wait} of {usual}");
}

// Maintenance plans.

/// A room on a rack UPS, a day on so that the gear has started to age.
fn ups_room(complexity: Complexity) -> Room {
    let mut room = room_using(options("na"), "pdu/na_ups_120v");
    if complexity != Complexity::Engineer {
        room.world.apply(Command::SetComplexity { complexity });
    }
    room.world.run(DAY);
    room
}

fn batteries(job: Job, every_days: u16) -> Rule {
    Rule {
        target: Target::Kind(Equipment::Batteries),
        job,
        every_days,
        shift: None,
        assignee: Assignee::Anyone,
    }
}

fn save(world: &mut World, rule: Rule) -> u32 {
    world.apply(Command::SaveMaintenancePlan { number: None, rule });
    world
        .game()
        .business()
        .maintenance_plans()
        .last()
        .unwrap()
        .number
}

#[test]
fn a_plan_takes_over_from_the_equipments_own_schedule() {
    let room = ups_room(Complexity::Engineer);
    let (mut world, pdu) = (room.world, room.pdu);
    // Its own schedule would service it each month.
    world.apply(Command::SetUpkeep {
        gear: pdu,
        every: Every::Monthly,
    });
    let first = world
        .game()
        .plant()
        .item(pdu)
        .unwrap()
        .care
        .serviced
        .unwrap();
    // A plan for a year leaves it be for forty days,
    let plan = save(&mut world, batteries(Job::Service, 365));
    let game = world.game();
    let reading = game.business().plan_reading(
        &world.registry,
        game.plant(),
        game.campus(),
        &batteries(Job::Service, 365),
        game.tick(),
    );
    assert_eq!(reading.gear, vec![pdu]);
    assert_eq!(reading.overdue, 0);
    let mut game = world.game().clone();
    run(&world, &mut game, 40 * DAY);
    assert_eq!(game.plant().item(pdu).unwrap().care.serviced, Some(first));
    assert!(!game.upkeep_behind(&world.registry, pdu));
    // and one for every fortnight has it done sooner than the month.
    world.apply(Command::SaveMaintenancePlan {
        number: Some(plan),
        rule: batteries(Job::Service, 14),
    });
    let mut game = world.game().clone();
    run(&world, &mut game, 16 * DAY);
    let next = game.plant().item(pdu).unwrap().care.serviced.unwrap();
    assert!(next > first + 13 * DAY, "{first} {next}");
}

#[test]
fn a_plan_gives_its_work_out_in_its_shift() {
    let room = ups_room(Complexity::Engineer);
    let (mut world, pdu) = (room.world, room.pdu);
    let mut rule = batteries(Job::Check, 7);
    rule.shift = Some(Shift::Night);
    save(&mut world, rule);
    let mut game = world.game().clone();
    for _ in 0..20 * DAY {
        game.step(&world.registry);
        if game.plant().upkeep_job(pdu).is_some() {
            break;
        }
    }
    assert_eq!(game.plant().upkeep_job(pdu), Some(Job::Check));
    assert!(game.minute_of_day() < 8 * 60, "{}", game.minute_of_day());
}

#[test]
fn work_given_to_a_team_waits_for_it_then_anyone_takes_it() {
    let room = ups_room(Complexity::Engineer);
    let (mut world, pdu) = (room.world, room.pdu);
    // Nobody is on the night team.
    let mut rule = batteries(Job::Check, 7);
    rule.assignee = Assignee::Team(Shift::Night);
    save(&mut world, rule);
    let mut game = world.game().clone();
    for _ in 0..20 * DAY {
        game.step(&world.registry);
        if game.plant().upkeep_job(pdu).is_some() {
            break;
        }
    }
    let given = game.tick();
    let task = Task::Upkeep {
        gear: pdu,
        job: Job::Check,
    };
    let waiting = |game: &GameState| {
        game.plant()
            .jobs()
            .flat_map(|w| &w.tasks)
            .any(|(t, _)| *t == task)
    };
    run(&world, &mut game, PLAN_WAIT_MINUTES - 10);
    assert!(waiting(&game), "taken before its time");
    for _ in 0..DAY {
        if !waiting(&game) {
            break;
        }
        game.step(&world.registry);
    }
    assert!(!waiting(&game));
    assert!(game.tick() - given >= PLAN_WAIT_MINUTES);
}

#[test]
fn plans_are_for_the_engineer_level_and_can_be_made_from_schedules() {
    let room = ups_room(Complexity::Technician);
    let mut world = room.world;
    let ask = Command::SaveMaintenancePlan {
        number: None,
        rule: batteries(Job::Service, 91),
    };
    assert_eq!(world.refused(ask.clone()), E::NothingToDo);
    assert_eq!(
        world.refused(Command::ImportUpkeepSchedules),
        E::NothingToDo
    );
    world.apply(Command::SetComplexity {
        complexity: Complexity::Engineer,
    });
    let mut bad = batteries(Job::Repair, 91);
    assert_eq!(
        world.refused(Command::SaveMaintenancePlan {
            number: None,
            rule: bad
        }),
        E::BadPlan
    );
    bad.job = Job::Service;
    bad.every_days = 1;
    assert_eq!(
        world.refused(Command::SaveMaintenancePlan {
            number: None,
            rule: bad
        }),
        E::BadPlan
    );
    // The rack UPS's own quarterly service and monthly check become plans.
    world.apply(Command::ImportUpkeepSchedules);
    let plans = world.game().business().maintenance_plans().to_vec();
    assert_eq!(plans.len(), 2);
    assert!(plans.iter().any(|p| p.rule == batteries(Job::Service, 91)));
    assert!(plans.iter().any(|p| p.rule == batteries(Job::Check, 30)));
    assert_eq!(
        world.refused(Command::ImportUpkeepSchedules),
        E::NothingToDo
    );
    world.apply(Command::DeleteMaintenancePlan {
        number: plans[0].number,
    });
    assert_eq!(world.game().business().maintenance_plans().len(), 1);
}

// Research that opens software, clients and jobs, and the researchers' log.

#[test]
fn some_systems_wait_for_the_lab() {
    let mut world = World::new("na");
    let ask = Command::CreatePool {
        name: "Hardened".into(),
        system: id("os/bastion"),
    };
    assert_eq!(world.refused(ask.clone()), E::NeedsResearch);
    let mut options = options("na");
    options.terms.all_unlocked = true;
    let mut sandbox = World::with(options);
    sandbox.apply(ask);
    // Every system the lab opens is wanted by some kind of client.
    for (os, entry) in &world.registry.os {
        if entry.spec.research.is_some() {
            let wanted = world
                .registry
                .segment
                .values()
                .any(|s| s.spec.systems.contains(os));
            assert!(wanted, "nobody wants {os}");
        }
    }
}

#[test]
fn stricter_clients_come_from_the_lab_and_pay_more() {
    let world = World::new("na");
    let strict: Vec<_> = world
        .registry
        .segment
        .values()
        .filter(|s| s.spec.research.is_some())
        .collect();
    assert!(strict.len() >= 4);
    for segment in strict {
        assert!(segment.spec.pay_percent > 100, "{}", segment.name);
        let research = segment.spec.research.as_ref().unwrap();
        assert!(!world.game().business().researched(research));
    }
}

/// Leaves one kind of job on the board and waits up to some days for it.
fn posted(world: &mut World, template: &str, research: bool, days: u64) -> bool {
    let wanted = id(&format!("contract/{template}"));
    world.registry.contract.retain(|name, _| *name == wanted);
    let spec = &mut world.registry.contract.get_mut(&wanted).unwrap().spec;
    spec.min_reputation = 0;
    if !research {
        spec.research = None;
    }
    for _ in 0..days * 24 {
        if world
            .game()
            .business()
            .offers()
            .iter()
            .any(|o| o.job.template == wanted)
        {
            return true;
        }
        world.run(60);
    }
    false
}

#[test]
fn ai_jobs_come_on_the_board_once_researched_and_only_cards_train() {
    let mut world = World::new("na");
    assert!(!posted(&mut world, "ai_finetune", true, 10));
    let mut cards_room = room_serving(options("na"), "pdu/na_120v_20a", "inference");
    let servers = cards_room.servers.clone();
    let world = &mut cards_room.world;
    let cards = pool(world, "Cards", "pane_server");
    for gear in servers {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(cards),
        });
    }
    world.run(DAY / 4);
    assert!(posted(world, "ai_finetune", false, 30));
    let wanted = id("contract/ai_finetune");
    let offers = world.game().business().offers();
    let offer = offers
        .iter()
        .find(|o| o.job.template == wanted)
        .unwrap()
        .clone();
    let network = world.game().network(&world.registry);
    let game = world.game();
    let ai = game
        .business()
        .idle_power(&world.registry, game.plant(), &network, (cards, 0, true));
    let cpu =
        game.business()
            .idle_power(&world.registry, game.plant(), &network, (cards, 0, false));
    assert!(ai > 0 && ai != cpu, "{ai} {cpu}");
    world.apply(Command::AcceptOffer {
        offer: offer.number,
        pool: cards,
        backup: false,
    });
    world.run(61);
    let contract = world.game().business().contracts().next().unwrap();
    assert!(contract.last_hour > 0);
    assert!(contract.last_hour <= ai);

    // Servers without cards get nowhere with it.
    let mut plain = room("na");
    let servers = plain.servers.clone();
    let world = &mut plain.world;
    let pool = pool(world, "Plain", "pane_server");
    for gear in servers {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    world.run(DAY / 4);
    let network = world.game().network(&world.registry);
    let game = world.game();
    let ai = game
        .business()
        .idle_power(&world.registry, game.plant(), &network, (pool, 0, true));
    assert_eq!(ai, 0);
}

#[test]
fn the_log_says_who_worked_on_what_and_who_finished_it() {
    let mut room = room("na");
    let world = &mut room.world;
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(20, 34), (21, 34)],
        kind: id("shelving/lab_desk"),
    });
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(23, 34)],
        kind: id("shelving/lab_bench"),
    });
    world.settle();
    let a = hire(world, "staff/researcher");
    let b = hire(world, "staff/senior_researcher");
    let project = id("research/net_25g");
    world.apply(Command::StartResearch {
        project: project.clone(),
    });
    for _ in 0..60 {
        if world.game().business().researched(&project) {
            break;
        }
        world.run(DAY);
    }
    assert!(world.game().business().researched(&project));
    let log = world.game().business().research_log();
    assert!(log.len() <= LOG_KEPT);
    for number in [a, b] {
        let theirs: Vec<_> = log.iter().filter(|e| e.researcher == number).collect();
        assert_eq!(theirs.len(), 1, "{log:?}");
        let entry = theirs[0];
        assert_eq!(entry.project, project);
        assert!(entry.finished);
        assert!(entry.days >= 2);
        assert!(entry.began < entry.last);
    }
}

// Tidiness.

#[test]
fn an_untidy_site_counts_the_lobby_for_less() {
    let mut room = room("na");
    let world = &mut room.world;
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(20, 34), (21, 34), (22, 34)],
        kind: id("shelving/lobby_desk"),
    });
    world.settle();
    world.apply(Command::SetLobby {
        tile: Some((20, 34)),
    });
    let score = |game: &GameState| {
        let site = (game.plant(), game.campus());
        let business = game.business();
        (
            business.tidiness(&world.registry, site, game.tick()).score,
            business.tour_score(&world.registry, site, game.tick()),
            business.amenity_score(&world.registry, game.campus()),
        )
    };
    let (tidy, tour, amenities) = score(world.game());
    assert_eq!(tidy, 100);
    assert!(amenities > 0);
    assert_eq!(tour, amenities);
    // Dust in both servers.
    let mut game = world.game().clone();
    for &gear in &room.servers {
        game.plant_mut()
            .break_part(gear, Some(opendc_sim::plant::Component::Dust));
    }
    let (tidy, tour, _) = score(&game);
    assert!(tidy < 100);
    assert!(tour < amenities);
}
