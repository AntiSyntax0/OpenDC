//! RAID, and drives that die.

mod common;

use common::*;
use opendc_data::defs::{Media, RaidLevel, SlotKind};
use opendc_sim::business::{
    Event, PlanAddon, check_arrays, drive_kind, layout, terms_from_template,
};
use opendc_sim::plant::Kind;
use opendc_sim::server::{ArrayRole, ArraySetup, Design};
use opendc_sim::{Command, CommandError as E, Money};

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

fn array(
    design: &Design,
    kind: SlotKind,
    take: std::ops::Range<usize>,
    raid: Option<RaidLevel>,
    role: ArrayRole,
) -> ArraySetup {
    let slots = design
        .parts()
        .iter()
        .map(|f| f.slot)
        .filter(|s| s.kind == kind)
        .collect::<Vec<_>>();
    ArraySetup {
        raid,
        hot_spare: false,
        role,
        slots: slots[take].to_vec(),
    }
}

#[test]
fn chosen_arrays_come_out_as_asked_and_the_rest_follow_the_pool() {
    let world = World::new("na");
    // Twelve large disks and one small solid state drive.
    let preset = &world.registry.server_design[&id("server_design/storage")].spec;
    let mut design = Design::from_preset(&world.registry, preset).unwrap();
    design.arrays = vec![
        array(
            &design,
            SlotKind::LffBay,
            0..6,
            Some(RaidLevel::Raid6),
            ArrayRole::Primary,
        ),
        array(
            &design,
            SlotKind::LffBay,
            6..8,
            Some(RaidLevel::Raid1),
            ArrayRole::Backup,
        ),
    ];
    assert!(check_arrays(&world.registry, &design, &design.arrays));
    let system = id("os/trestle");
    let groups = layout(&world.registry, &design, Some(&system), None, false);
    let disks: Vec<_> = groups
        .iter()
        .filter(|g| g.media == Media::Hdd)
        .map(|g| (g.chosen, g.drives.len(), g.level, g.usable_gb, g.role))
        .collect();
    assert_eq!(
        disks,
        [
            (
                Some(0),
                6,
                Some(RaidLevel::Raid6),
                48_000,
                ArrayRole::Primary
            ),
            (
                Some(1),
                2,
                Some(RaidLevel::Raid1),
                12_000,
                ArrayRole::Backup
            ),
            // The four left over, as the pool asks: here, no RAID.
            (None, 4, None, 48_000, ArrayRole::Primary),
        ]
    );
    // One drive cannot be in two arrays, and kinds do not mix.
    let mut twice = design.arrays.clone();
    twice[1].slots = twice[0].slots.clone();
    assert!(!check_arrays(&world.registry, &design, &twice));
    let mut mixed = design.arrays.clone();
    let solid = design
        .parts()
        .iter()
        .find(|f| drive_kind(&world.registry, &f.part).is_some_and(|k| k.0 == Media::Ssd))
        .unwrap()
        .slot;
    mixed[0].slots.push(solid);
    assert!(!check_arrays(&world.registry, &design, &mixed));
    // Taking a drive out takes it out of its array.
    let gone = design.arrays[1].slots[0];
    design.remove(gone);
    assert_eq!(design.arrays[1].slots.len(), 1);
}

#[test]
fn a_server_can_keep_backups_on_an_array_of_its_own_only_changed_while_empty() {
    let mut options = options("na");
    options.failure_percent = 0;
    let mut room = room_with(options);
    // Only one server is in the pool, so that a backup has nowhere else.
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
    let mut terms = terms_from_template(&world.registry, &id("plan_template/vps_small")).unwrap();
    terms.pool = Some(pool);
    world.apply(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    let design = match &world.game().plant().item(server).unwrap().kind {
        Kind::Server { design, .. } => design.clone(),
        _ => unreachable!(),
    };
    let solid: Vec<_> = design
        .parts()
        .iter()
        .filter(|f| drive_kind(&world.registry, &f.part).is_some_and(|k| k.0 == Media::Ssd))
        .map(|f| f.slot)
        .collect();
    assert!(
        solid.len() >= 2,
        "the web server has two solid state drives"
    );
    let before = world.game().business().member(server).unwrap().ssd_gb;
    let arrays = vec![ArraySetup {
        raid: None,
        hot_spare: false,
        role: ArrayRole::Backup,
        slots: vec![solid[1]],
    }];
    let change = Command::SetServerArrays {
        gear: server,
        arrays: arrays.clone(),
    };
    world.apply(change.clone());
    assert_eq!(world.refused(change), E::NothingToDo);
    let member = *world.game().business().member(server).unwrap();
    assert!(member.ssd_gb < before);
    assert!(member.backup_ssd_gb > 0);
    // Sell with backups: they stay on this server, in their own array.
    let pool = member.pool;
    let mut terms = terms_from_template(&world.registry, &id("plan_template/vps_small")).unwrap();
    terms.pool = Some(pool);
    terms.addons = vec![PlanAddon {
        addon: id("addon/backups"),
        price: Money::from_cents(0),
    }];
    let number = world.game().business().plans()[0].number;
    world.apply(Command::SavePlan {
        number: Some(number),
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    for _ in 0..120 {
        world.run(DAY);
        if world
            .game()
            .business()
            .clients()
            .any(|c| c.backup.is_some())
        {
            break;
        }
    }
    let business = world.game().business();
    let kept: Vec<_> = business.clients().filter_map(|c| c.backup).collect();
    assert!(!kept.is_empty(), "nobody took backups");
    assert!(kept.iter().all(|&(at, _, ssd)| at == server && ssd));
    assert!(business.backups_on(server, true) <= u64::from(member.backup_ssd_gb));
    assert_eq!(
        world.refused(Command::SetServerArrays {
            gear: server,
            arrays: Vec::new()
        }),
        E::ServerInUse
    );
}

#[test]
fn losing_drives_with_backup_arrays_goes_on_without_trouble() {
    let mut room = fragile(None);
    let servers = room.servers.clone();
    let world = &mut room.world;
    for &gear in &servers {
        let design = match &world.game().plant().item(gear).unwrap().kind {
            Kind::Server { design, .. } => design.clone(),
            _ => unreachable!(),
        };
        let solid: Vec<_> = design
            .parts()
            .iter()
            .filter(|f| drive_kind(&world.registry, &f.part).is_some_and(|k| k.0 == Media::Ssd))
            .map(|f| f.slot)
            .collect();
        world.apply(Command::SetServerArrays {
            gear,
            arrays: vec![ArraySetup {
                raid: None,
                hot_spare: false,
                role: ArrayRole::Backup,
                slots: vec![solid[0]],
            }],
        });
    }
    for _ in 0..600 {
        world.run(DAY / 4);
        let business = world.game().business();
        // A server is only out of service for what it was running.
        for &gear in &servers {
            let only_backups = business.faults_on(gear).all(|(_, f)| f.backup);
            assert!(!only_backups || !business.broken(gear));
        }
    }
    assert!(events(world).contains(&Event::DriveFailed));
}
