//! RAID, and drives that die.

mod common;

use common::*;
use opendc_data::defs::{Media, RaidLevel, SlotKind};
use opendc_sim::business::{Event, layout, terms_from_template};
use opendc_sim::server::Design;
use opendc_sim::{Command, CommandError as E};

/// The web server with more drives: a number of one part in the large bays.
fn with_disks(world: &World, count: u8, part: &str) -> Design {
    let mut design = web(&world.registry);
    let fitted = design
        .fill(&world.registry, SlotKind::LffBay, &id(part), count)
        .unwrap();
    assert_eq!(fitted, count);
    design
}

#[test]
fn levels_decide_what_is_left_to_sell() {
    let world = World::new("na");
    let design = with_disks(&world, 4, "drive/hdd_sata_4t");
    let system = id("os/trestle");
    let hdd = |raid, spare| {
        layout(&world.registry, &design, Some(&system), raid, spare)
            .into_iter()
            .find(|g| g.media == Media::Hdd)
            .unwrap()
    };
    let plain = hdd(None, false);
    assert_eq!(
        (plain.level, plain.usable_gb, plain.survives()),
        (None, 16_000, 0)
    );
    for (level, gb, survives) in [
        (RaidLevel::Raid0, 16_000, 0),
        (RaidLevel::Raid1, 4_000, 3),
        (RaidLevel::Raid5, 12_000, 1),
        (RaidLevel::Raid6, 8_000, 2),
        (RaidLevel::Raid10, 8_000, 1),
    ] {
        let group = hdd(Some(level), false);
        assert_eq!(group.level, Some(level));
        assert_eq!(
            (group.usable_gb, group.survives()),
            (gb, survives),
            "{level:?}"
        );
        assert!(!group.hardware, "there is no card, so the system does it");
    }
    let spared = hdd(Some(RaidLevel::Raid5), true);
    assert!(spared.spare.is_some());
    assert_eq!(spared.usable_gb, 8_000);
    // The two solid state drives are too few for RAID 5, so are mirrored.
    let groups = layout(
        &world.registry,
        &design,
        Some(&system),
        Some(RaidLevel::Raid5),
        false,
    );
    let ssd = groups.iter().find(|g| g.media == Media::Ssd).unwrap();
    assert_eq!((ssd.level, ssd.usable_gb), (Some(RaidLevel::Raid1), 480));
}

#[test]
fn a_pool_with_raid_has_less_to_sell_and_cannot_change_under_clients() {
    let mut room = room("na");
    let server = room.servers[0];
    let world = &mut room.world;
    world.apply(Command::CreatePool {
        name: "Virtual".into(),
        system: id("os/trestle"),
    });
    let pool = world.game().business().pools()[0].number;
    world.apply(Command::AssignServer {
        gear: server,
        pool: Some(pool),
    });
    let ssd = |world: &World| world.game().business().member(server).unwrap().ssd_gb;
    assert_eq!(ssd(world), 960);
    let room_before = world.game().business().room_on(&world.registry, server);
    let mirror = Command::SetPoolStorage {
        pool,
        raid: Some(RaidLevel::Raid1),
        hot_spare: false,
    };
    world.apply(mirror.clone());
    assert_eq!(ssd(world), 480);
    assert!(
        world
            .game()
            .business()
            .room_on(&world.registry, server)
            .memory_mb
            < room_before.memory_mb
    );
    assert_eq!(world.refused(mirror), E::NothingToDo);
}

/// A room that sells from one pool of virtual servers, with drives that die
/// very often.
fn fragile(raid: Option<RaidLevel>) -> Room {
    let mut options = options("na");
    options.failure_percent = u16::MAX;
    let mut room = room_with(options);
    let servers = room.servers.clone();
    let world = &mut room.world;
    world.apply(Command::CreatePool {
        name: "Virtual".into(),
        system: id("os/trestle"),
    });
    let pool = world.game().business().pools()[0].number;
    if raid.is_some() {
        world.apply(Command::SetPoolStorage {
            pool,
            raid,
            hot_spare: false,
        });
    }
    for gear in servers {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    let mut terms = terms_from_template(&world.registry, &id("plan_template/vps_small")).unwrap();
    terms.pool = Some(pool);
    world.apply(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    room
}

fn events(world: &World) -> Vec<Event> {
    world.game().business().news().map(|n| n.event).collect()
}

#[test]
fn a_spare_is_fitted_by_the_technician_and_the_array_rebuilt() {
    let mut room = fragile(Some(RaidLevel::Raid1));
    let world = &mut room.world;
    for _ in 0..400 {
        if world.game().business().failed_drives().next().is_some() {
            break;
        }
        world.run(DAY / 4);
    }
    let (gear, slot, fault) = world
        .game()
        .business()
        .failed_drives()
        .next()
        .expect("a drive dies");
    let part = fault.part.clone();
    assert!(!fault.queued);
    assert!(events(world).contains(&Event::DriveFailed));
    world.apply(Command::OrderParts {
        part,
        length_m: 0,
        count: 1,
    });
    for _ in 0..40 * 24 {
        let business = world.game().business();
        if !business
            .failed_drives()
            .any(|(g, s, _)| (g, s) == (gear, slot))
        {
            return;
        }
        world.run(60);
    }
    panic!(
        "never rebuilt: {:?}",
        world.game().business().failed_drives().collect::<Vec<_>>()
    );
}

#[test]
fn without_raid_a_dead_drive_takes_the_data_with_it() {
    let mut room = fragile(None);
    let world = &mut room.world;
    for _ in 0..600 {
        let lost = events(world).contains(&Event::DataLost);
        if lost {
            return;
        }
        // Until someone is aboard, spares keep the servers going.
        let dead: Vec<_> = world
            .game()
            .business()
            .failed_drives()
            .filter(|(.., f)| !f.queued && !f.swapped)
            .map(|(.., f)| f.part.clone())
            .collect();
        if world.game().shop().orders().is_empty() {
            for part in dead {
                world.apply(Command::OrderParts {
                    part,
                    length_m: 0,
                    count: 1,
                });
            }
        }
        world.run(DAY / 4);
    }
    panic!("no data was ever lost: {:?}", events(world));
}
