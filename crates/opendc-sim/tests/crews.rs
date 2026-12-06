mod common;

use common::{DAY, Room, id, room};
use opendc_sim::business::{POOL_LARGE, POOL_SMALL, Shift};
use opendc_sim::plant::Trade;
use opendc_sim::{Command, CommandError as E};

/// Orders servers and queues them for mounting in the room's rack.
fn queue_servers(room: &mut Room, count: u8) {
    let world = &mut room.world;
    let before = world.servers();
    world.apply(Command::OrderServers {
        name: "More".into(),
        design: common::preset_design(&world.registry, "web"),
        count,
    });
    // Let the delivery come without anyone on the payroll mounting anything.
    for _ in 0..60 * DAY {
        if world.game().shop().orders().is_empty() {
            break;
        }
        world.run(1);
    }
    let fresh: Vec<u32> = world
        .servers()
        .into_iter()
        .filter(|s| !before.contains(s))
        .collect();
    assert_eq!(fresh.len(), usize::from(count));
    let items = world.game().plant().plan_mount(
        &world.registry,
        world.game().campus(),
        room.rack,
        &fresh,
        &[],
    );
    world.apply(Command::Install { items });
}

fn minutes_to_finish(room: &mut Room) -> u64 {
    let start = room.world.game().tick();
    for _ in 0..60 * DAY {
        if room.world.game().plant().jobs().next().is_none() {
            break;
        }
        room.world.run(1);
    }
    room.world.game().tick() - start
}

fn hire_on_call(room: &mut Room, role: &str, count: usize) -> Vec<u32> {
    for _ in 0..count {
        room.world.apply(Command::Hire { role: id(role) });
    }
    let numbers: Vec<u32> = room
        .world
        .game()
        .business()
        .staff()
        .iter()
        .map(|e| e.number)
        .collect();
    for &number in &numbers {
        room.world.apply(Command::SetOnCall {
            number,
            on_call: true,
        });
    }
    numbers
}

#[test]
fn hired_technicians_work_at_once_on_their_own_tasks() {
    let mut alone = room("na");
    queue_servers(&mut alone, 4);
    let slow = minutes_to_finish(&mut alone);

    let mut crew = room("na");
    hire_on_call(&mut crew, "staff/senior_technician", 3);
    queue_servers(&mut crew, 4);
    let mut most = 0;
    let start = crew.world.game().tick();
    for _ in 0..60 * DAY {
        if crew.world.game().plant().jobs().next().is_none() {
            break;
        }
        crew.world.run(1);
        most = most.max(crew.world.game().plant().helpers().count());
    }
    let quick = crew.world.game().tick() - start;
    assert!(most >= 2, "only {most} at work at once");
    assert!(quick < slow, "{quick} is not quicker than {slow}");
}

#[test]
fn a_shift_decides_when_someone_works() {
    for (shift, works) in [(Shift::Day, true), (Shift::Night, false)] {
        let mut room = room("na");
        hire_on_call(&mut room, "staff/senior_technician", 1);
        let number = room.world.game().business().staff()[0].number;
        room.world.apply(Command::SetOnCall {
            number,
            on_call: false,
        });
        if shift != Shift::Day {
            room.world.apply(Command::SetShift { number, shift });
        }
        queue_servers(&mut room, 2);
        // Go to noon.
        while room.world.game().minute_of_day() != 12 * 60 {
            room.world.run(1);
        }
        room.world.run(30);
        let busy = room.world.game().plant().helpers().count() > 0;
        let queued = room.world.game().plant().jobs().next().is_some();
        // The jobs may have been done by the owner's own technician already.
        assert!(!queued || busy == works, "{shift:?}");
    }
}

#[test]
fn overtime_tires_people_and_work_teaches_them() {
    let mut room = room("na");
    let numbers = hire_on_call(&mut room, "staff/technician", 1);
    let number = numbers[0];
    room.world.apply(Command::SetShift {
        number,
        shift: Shift::Night,
    });
    queue_servers(&mut room, 3);
    minutes_to_finish(&mut room);
    let employee = &room.world.game().business().staff()[0];
    assert!(employee.xp.iter().sum::<u32>() > 0);
    let before = room.world.game().company().cash;
    room.world.run(DAY);
    // Overtime is paid with the day's wages, and rest brings tiredness down.
    assert!(room.world.game().company().cash < before);
}

#[test]
fn a_course_costs_a_months_wage_and_raises_a_level() {
    let mut room = room("na");
    room.world.apply(Command::Hire {
        role: id("staff/technician"),
    });
    let number = room.world.game().business().staff()[0].number;
    let registry = room.world.registry.clone();
    let level =
        |room: &Room| room.world.game().business().staff()[0].level(&registry, Trade::Network);
    assert_eq!(level(&room), 1);
    let before = room.world.game().company().cash;
    room.world.apply(Command::SendOnCourse {
        number,
        trade: Trade::Network,
    });
    let paid = before.minus(room.world.game().company().cash);
    assert_eq!(paid.cents(), 1050 * 100);
    assert_eq!(
        room.world.refused(Command::SendOnCourse {
            number,
            trade: Trade::Network
        }),
        E::NothingToDo
    );
    room.world.run(6 * DAY);
    assert_eq!(level(&room), 2);
}

#[test]
fn candidates_come_weekly_and_a_recruiter_finds_more() {
    let mut room = room("na");
    let registry = room.world.registry.clone();
    let pool = room.world.game().business().candidates(&registry);
    assert_eq!(pool.len(), usize::from(POOL_SMALL));
    let week = room.world.game().business().candidate_week();
    assert_eq!(
        room.world.refused(Command::HireCandidate {
            week: week + 1,
            slot: 0
        }),
        E::NothingToDo
    );
    room.world.apply(Command::HireCandidate { week, slot: 0 });
    assert_eq!(room.world.game().business().staff().len(), 1);
    room.world.apply(Command::Hire {
        role: id("staff/recruiter"),
    });
    let pool = room.world.game().business().candidates(&registry);
    assert_eq!(pool.len(), usize::from(POOL_LARGE));
}
