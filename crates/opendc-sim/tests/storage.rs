//! RAID, and drives that die.

mod common;

use common::*;
use opendc_data::Id;
use opendc_data::defs::{Media, RaidLevel, SlotKind};
use opendc_sim::business::{
    DriveAlert, DriveCare, Event, PlanAddon, check_arrays, drive_kind, layout, terms_from_template,
};
use opendc_sim::plant::{DriveWear, Kind};
use opendc_sim::server::{ArrayRole, ArraySetup, Design, Slot};
use opendc_sim::{Command, CommandError as E, Complexity, GameState, Money};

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
/// as often as is asked, in percent of what is true to life.
fn pooled(failure_percent: u16, complexity: Complexity, raid: Option<RaidLevel>) -> Room {
    let mut options = options("na");
    options.failure_percent = failure_percent;
    options.complexity = complexity;
    let mut room = room_with(options);
    let servers = room.servers.clone();
    let world = &mut room.world;
    world.apply_any(Command::CreatePool {
        name: "Virtual".into(),
        system: id("os/trestle"),
    });
    let pool = world.game().business().pools()[0].number;
    if raid.is_some() {
        world.apply_any(Command::SetPoolStorage {
            pool,
            raid,
            hot_spare: false,
        });
    }
    for gear in servers {
        world.apply_any(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    let mut terms = terms_from_template(&world.registry, &id("plan_template/vps_small")).unwrap();
    terms.pool = Some(pool);
    world.apply_any(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    room
}

/// The same with drives that die very often.
fn fragile(raid: Option<RaidLevel>) -> Room {
    pooled(u16::MAX, Complexity::Engineer, raid)
}

fn events(world: &World) -> Vec<Event> {
    world.game().business().news().map(|n| n.event).collect()
}

#[test]
fn a_spare_is_fitted_by_the_technician_and_the_array_rebuilt() {
    // Drives die often, but not so often that a second one dies while the
    // first is rebuilt, which now strains the rest of the array.
    let mut room = pooled(20_000, Complexity::Engineer, Some(RaidLevel::Raid1));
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

/// Sells a small plan with the add-ons to clients of a pool of two servers,
/// the second of which keeps backups. Gives the room, the client's number, and
/// the two servers.
fn selling_with(addon: &str) -> (Room, u32, u32, u32) {
    let mut options = options("na");
    options.failure_percent = 0;
    let mut room = room_with(options);
    let servers = room.servers.clone();
    let world = &mut room.world;
    world.apply(Command::CreatePool {
        name: "Virtual".into(),
        system: id("os/trestle"),
    });
    let pool = world.game().business().pools()[0].number;
    for &gear in &servers[..2] {
        world.apply(Command::AssignServer {
            gear,
            pool: Some(pool),
        });
    }
    let solid: Vec<_> = match &world.game().plant().item(servers[1]).unwrap().kind {
        Kind::Server { design, .. } => design
            .parts()
            .iter()
            .filter(|f| drive_kind(&world.registry, &f.part).is_some_and(|k| k.0 == Media::Ssd))
            .map(|f| f.slot)
            .collect(),
        _ => unreachable!(),
    };
    world.apply(Command::SetServerArrays {
        gear: servers[1],
        arrays: vec![ArraySetup {
            raid: None,
            hot_spare: false,
            role: ArrayRole::Backup,
            slots: vec![solid[1]],
        }],
    });
    let mut terms = terms_from_template(&world.registry, &id("plan_template/vps_small")).unwrap();
    terms.pool = Some(pool);
    terms.limit = 30;
    terms.addons = vec![PlanAddon {
        addon: id(addon),
        price: Money::from_cents(0),
    }];
    world.apply(Command::SavePlan {
        number: None,
        terms: Box::new(terms),
        keep_old_prices: false,
    });
    for _ in 0..120 {
        world.run(DAY);
        let found =
            world.game().business().clients().find(|c| {
                c.state == opendc_sim::business::ClientState::Active && c.backup.is_some()
            });
        if let Some(client) = found {
            let (number, host, copy) = (
                client.number,
                client.host.unwrap(),
                client.backup.unwrap().0,
            );
            return (room, number, host, copy);
        }
    }
    panic!("nobody took the add-on");
}

#[test]
fn a_live_copy_takes_over_after_a_short_gap_and_loads_the_network() {
    let down_after = |addon: &str| {
        let (room, number, host, copy) = selling_with(addon);
        assert!(
            host != copy || addon == "addon/backups",
            "the copy is on another server"
        );
        let registry = &room.world.registry;
        let mut game = room.world.game().clone();
        // Their own server goes dark for half a day.
        for socket in 0..2 {
            game.plant_mut()
                .break_part(host, Some(opendc_sim::plant::Component::Psu(socket)));
        }
        for _ in 0..DAY / 2 {
            game.step(registry);
        }
        let client = game.business().client(number).unwrap();
        (client.down_minutes, client.month_down)
    };
    let (with_copy, _) = down_after("addon/replication");
    let (plain, _) = down_after("addon/backups");
    assert!(with_copy <= 30, "{with_copy} minutes down with a copy");
    assert!(plain > 500, "{plain} minutes down without one");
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
    // The news only keeps the newest, so the dead drives are the proof.
    assert!(world.game().business().failed_drives().next().is_some());
}

fn order(world: &mut World, part: &Id, count: u16) {
    world.apply(Command::OrderParts {
        part: part.clone(),
        length_m: 0,
        count,
    });
    for _ in 0..14 {
        if world.game().plant().spare_drives(part).len() >= usize::from(count) {
            return;
        }
        world.run(DAY);
    }
    panic!("{part} never came");
}

#[test]
fn used_drives_arrive_worn_and_new_ones_do_not() {
    let mut world = World::new("eu");
    let (used, new) = (id("drive/hdd_ent_4t_used"), id("drive/hdd_sata_4t"));
    order(&mut world, &used, 4);
    order(&mut world, &new, 2);
    let plant = world.game().plant();
    let worn = plant.spare_drives(&used);
    assert!(worn.iter().all(|w| (20_000..55_000).contains(&w.hours)));
    assert!(worn.windows(2).any(|w| w[0].hours != w[1].hours));
    assert!(plant.spare_drives(&new).iter().all(|w| w.hours == 0));
    // The best of them is the one with the fewest hours.
    let best = plant.best_spare(&used).unwrap();
    assert!(worn.iter().all(|w| worn[best].hours <= w.hours));
    // One can be thrown away.
    let first = worn[1];
    world.apply(Command::DiscardDrive {
        part: used.clone(),
        index: 0,
    });
    let left = world.game().plant().spare_drives(&used);
    assert_eq!((left.len(), left[0]), (3, first));
    let gone = Command::DiscardDrive {
        part: used,
        index: 3,
    };
    assert_eq!(world.refused(gone), E::NoSuchDrive);
}

#[test]
fn the_new_and_used_drive_of_a_kind_stand_in_for_each_other() {
    use opendc_sim::plant::stand_ins;
    let mut world = World::new("eu");
    let (used, new) = (id("drive/hdd_ent_4t_used"), id("drive/hdd_sata_ent_4t"));
    assert_eq!(
        stand_ins(&world.registry, &used),
        vec![used.clone(), new.clone()]
    );
    assert_eq!(
        stand_ins(&world.registry, &new),
        vec![new.clone(), used.clone()]
    );
    // A drive with no used twin stands in only for itself.
    let plain = id("drive/hdd_sata_4t");
    assert_eq!(stand_ins(&world.registry, &plain), vec![plain.clone()]);
    order(&mut world, &used, 2);
    order(&mut world, &new, 1);
    let plant = world.game().plant();
    // The new one is the best of them all, whichever the drive wanted.
    assert_eq!(
        plant.best_stand_in(&world.registry, &used),
        Some((new.clone(), 0))
    );
    assert_eq!(plant.best_stand_in(&world.registry, &new), Some((new, 0)));
    assert_eq!(plant.best_stand_in(&world.registry, &plain), None);
}

#[test]
fn a_spare_of_the_other_condition_replaces_a_drive() {
    use opendc_sim::plant::stand_ins;
    let (mut room, gear, slot, part) = steady(Some(RaidLevel::Raid1));
    let world = &mut room.world;
    // A used drive of the same kind as the one in the slot.
    let twin = id("drive/the_same_but_used");
    let mut entry = world.registry.drive[&part].clone();
    entry.spec.listing.used = true;
    world.registry.drive.insert(twin.clone(), entry);
    assert_eq!(
        stand_ins(&world.registry, &part),
        vec![part.clone(), twin.clone()]
    );
    let replace = Command::ReplaceDrive { gear, slot };
    assert_eq!(world.refused(replace.clone()), E::NoSpareDrive);
    order(world, &twin, 1);
    world.apply(replace);
    assert!(world.game().plant().spare_drives(&twin).is_empty());
    assert!(!replaced(world, gear, slot));
    // The old drive is kept as a spare of its own part.
    assert_eq!(world.game().plant().spare_drives(&part).len(), 1);
    assert!(events(world).contains(&Event::DriveReplaced));
}

/// A room selling from a pool whose drives never die, and the first server
/// with the first of its drives, some days old.
fn steady(raid: Option<RaidLevel>) -> (Room, u32, Slot, Id) {
    let mut room = pooled(0, Complexity::Engineer, raid);
    room.world.run(5 * DAY);
    let gear = room.servers[0];
    let (slot, part) = room
        .world
        .game()
        .plant()
        .drives_in(&room.world.registry, gear)[0]
        .clone();
    (room, gear, slot, part)
}

/// Passes time until a replacement is over, and says whether the server was
/// ever out of service for it.
fn replaced(world: &mut World, gear: u32, slot: Slot) -> bool {
    let mut stopped = false;
    for _ in 0..40 * 24 * 6 {
        let business = world.game().business();
        if business.replacement(gear, slot).is_none() {
            return stopped;
        }
        stopped |= business.broken(gear);
        world.run(10);
    }
    panic!(
        "never replaced: {:?}",
        world.game().business().replacement(gear, slot)
    );
}

#[test]
fn a_mirrored_drive_is_changed_with_the_server_up() {
    let (mut room, gear, slot, part) = steady(Some(RaidLevel::Raid1));
    let world = &mut room.world;
    let old = world.game().plant().drive_wear(gear, slot);
    assert!(old.hours >= 3 * 24, "{old:?}");
    assert!(old.written_ppm > 0, "{old:?}");
    let replace = Command::ReplaceDrive { gear, slot };
    assert_eq!(world.refused(replace.clone()), E::NoSpareDrive);
    order(world, &part, 1);
    let registry = &world.registry;
    let business = world.game().business();
    assert!(business.can_change_live(registry, world.game().plant(), gear, slot));
    world.apply(replace.clone());
    assert_eq!(world.refused(replace), E::AlreadyReplacing);
    assert!(world.game().plant().spare_drives(&part).is_empty());
    assert!(!replaced(world, gear, slot));
    // The new one is in, and the old one is a spare with all it had done.
    let now = world.game().plant().drive_wear(gear, slot);
    let spare = world.game().plant().spare_drives(&part)[0];
    assert!(now.hours < spare.hours, "{now:?} {spare:?}");
    assert!(spare.hours >= old.hours);
    assert!(events(world).contains(&Event::DriveReplaced));
}

#[test]
fn a_drive_with_no_copy_takes_the_server_down_while_it_is_cloned() {
    let (mut room, gear, slot, part) = steady(None);
    let world = &mut room.world;
    order(world, &part, 1);
    let business = world.game().business();
    assert!(!business.can_change_live(&world.registry, world.game().plant(), gear, slot));
    world.apply(Command::ReplaceDrive { gear, slot });
    assert!(replaced(world, gear, slot));
    assert!(!world.game().business().broken(gear));
    assert_eq!(world.game().business().failed_drives().count(), 0);
}

#[test]
fn only_technicians_have_drives_changed_for_them_and_experts_get_no_warnings() {
    let care = DriveCare {
        hours: 5_000,
        percent: 10,
        auto: true,
    };
    let (mut room, ..) = steady(None);
    assert_eq!(
        room.world.refused(Command::SetDriveCare { care }),
        E::NoAutoDrives
    );
    let low = DriveCare {
        hours: 10,
        auto: false,
        ..care
    };
    assert_eq!(
        room.world.refused(Command::SetDriveCare { care: low }),
        E::BadDriveLimit
    );

    let mut old = DriveWear::default();
    (old.hours, old.written_ppm) = (90_000, 950_000);
    let alert = |room: &Room, media| room.world.game().business().drive_alert(media, &old);
    assert_eq!(alert(&room, Media::Hdd), Some(DriveAlert::Worn));
    let expert = pooled(0, Complexity::Expert, None);
    assert_eq!(alert(&expert, Media::Ssd), None);
}

/// A running game as it would be at another level, with every drive in a
/// server written this far. Rooms are cabled by hand, which only the other
/// levels allow for.
fn at_level(room: &Room, level: Complexity, written_ppm: u32) -> GameState {
    use rmpv::Value;
    let bytes = rmp_serde::to_vec_named(room.world.game()).unwrap();
    let mut tree = rmpv::decode::read_value(&mut &bytes[..]).unwrap();
    let field = |value: &mut Value, name: &str, change: &dyn Fn(&mut Value)| {
        let Value::Map(fields) = value else {
            panic!("not a map");
        };
        let (_, found) = fields
            .iter_mut()
            .find(|(k, _)| k.as_str() == Some(name))
            .unwrap();
        change(found);
    };
    let name = format!("{level:?}");
    field(&mut tree, "business", &|business| {
        field(business, "levels", &|levels| {
            field(levels, "hardware", &|c| *c = Value::from(name.as_str()));
        });
    });
    field(&mut tree, "plant", &|plant| {
        field(plant, "wear", &|wear| {
            let registry = &room.world.registry;
            let plant = room.world.game().plant();
            let drives = room.servers.iter().flat_map(|&gear| {
                let fitted = plant.drives_in(registry, gear).into_iter();
                fitted.map(move |(slot, _)| ((gear, slot), plant.drive_wear(gear, slot)))
            });
            let all: std::collections::BTreeMap<_, _> = drives
                .map(|(at, mut wear)| {
                    wear.written_ppm = written_ppm;
                    (at, wear)
                })
                .collect();
            let bytes = rmp_serde::to_vec_named(&all).unwrap();
            *wear = rmpv::decode::read_value(&mut &bytes[..]).unwrap();
        });
    });
    let mut bytes = Vec::new();
    rmpv::encode::write_value(&mut bytes, &tree).unwrap();
    let game: GameState = rmp_serde::from_slice(&bytes).unwrap();
    assert_eq!(game.level_of(opendc_sim::Skill::Hardware), level);
    game
}

#[test]
fn a_technician_changes_worn_drives_when_told_to() {
    let (mut room, gear, slot, part) = steady(Some(RaidLevel::Raid1));
    order(&mut room.world, &part, 1);
    // The drives in the server are past this limit, and the spare is not.
    let registry = &room.world.registry;
    let mut game = at_level(&room, Complexity::Technician, 600_000);
    let care = DriveCare {
        percent: 50,
        auto: true,
        ..DriveCare::default()
    };
    game.apply(registry, &Command::SetDriveCare { care })
        .unwrap();
    for _ in 0..2 * DAY {
        game.step(registry);
        if game.business().replacements().next().is_some() {
            return;
        }
    }
    panic!(
        "nothing was changed: {:?}",
        game.plant().drive_wear(gear, slot)
    );
}

#[test]
fn wear_gives_a_technician_warning_before_it_kills() {
    let room = pooled(3_000, Complexity::Engineer, Some(RaidLevel::Raid1));
    let registry = &room.world.registry;
    let mut game = at_level(&room, Complexity::Technician, 900_000);
    for _ in 0..720 {
        let news = game.business().news();
        if news.map(|n| n.event).any(|e| e == Event::DriveFailing) {
            let sick = game.business().members().flat_map(|(gear, _)| {
                let drives = game.plant().drives_in(registry, gear);
                let game = &game;
                drives
                    .into_iter()
                    .map(move |(slot, _)| game.plant().drive_wear(gear, slot))
            });
            assert!(sick.into_iter().any(|w| w.failing() && w.bad_sectors > 0));
            return;
        }
        for _ in 0..DAY {
            game.step(registry);
        }
    }
    panic!("no drive gave a sign");
}

#[test]
fn a_rebuild_shows_its_progress_strains_the_array_and_slows_clients() {
    let mut room = pooled(20_000, Complexity::Engineer, Some(RaidLevel::Raid1));
    let world = &mut room.world;
    // Drives die often. Keep spares coming, and watch a rebuild.
    let mut seen: Vec<u8> = Vec::new();
    let mut hosted = false;
    for _ in 0..90 * 24 * 6 {
        let parts: Vec<_> = world
            .game()
            .business()
            .failed_drives()
            .filter(|(.., f)| !f.queued && !f.swapped)
            .map(|(.., f)| f.part.clone())
            .collect();
        for part in parts {
            if world.game().shop().orders().is_empty() {
                world.apply_any(Command::OrderParts {
                    part,
                    length_m: 0,
                    count: 1,
                });
            }
        }
        world.run(10);
        let game = world.game();
        let business = game.business();
        let rebuilding: Vec<(u32, Slot)> = business
            .failed_drives()
            .filter(|(.., f)| f.swapped && f.rebuild.is_some_and(|m| m > 0))
            .map(|(g, s, _)| (g, s))
            .collect();
        for (gear, slot) in rebuilding {
            let registry = &world.registry;
            let percent = business
                .rebuild_percent(registry, game.plant(), gear, slot)
                .expect("progress while rebuilding");
            assert!(percent < 100);
            seen.push(percent);
            // The dead drive's own slot is not what is strained.
            assert!(!business.rebuilding_beside(registry, game.plant(), gear, slot));
            let others = game.plant().drives_in(registry, gear);
            assert!(
                others.iter().any(|&(s, _)| s != slot
                    && business.rebuilding_beside(registry, game.plant(), gear, s))
            );
            for client in business.clients().filter(|c| c.host == Some(gear)) {
                if client.state == opendc_sim::business::ClientState::Active {
                    hosted = true;
                }
            }
        }
        if seen.len() > 20 && hosted {
            break;
        }
    }
    assert!(seen.len() > 3, "no rebuild was seen");
    assert!(
        seen.windows(2).any(|w| w[1] > w[0]),
        "no progress: {seen:?}"
    );
    assert!(hosted, "no client was on a rebuilding server");
}

#[test]
fn clients_on_a_rebuilding_server_are_slow_in_that_hour() {
    let mut room = pooled(20_000, Complexity::Engineer, Some(RaidLevel::Raid1));
    let world = &mut room.world;
    let active =
        |world: &World, gear: u32| {
            world.game().business().clients().any(|c| {
                c.host == Some(gear) && c.state == opendc_sim::business::ClientState::Active
            })
        };
    for _ in 0..90 * 24 * 6 {
        let parts: Vec<_> = world
            .game()
            .business()
            .failed_drives()
            .filter(|(.., f)| !f.queued && !f.swapped)
            .map(|(.., f)| f.part.clone())
            .collect();
        for part in parts {
            if world.game().shop().orders().is_empty() {
                world.apply_any(Command::OrderParts {
                    part,
                    length_m: 0,
                    count: 1,
                });
            }
        }
        world.run(10);
        let found: Option<(u32, Slot)> = world
            .game()
            .business()
            .failed_drives()
            .filter(|(.., f)| f.swapped && f.rebuild.is_some_and(|m| m > 0))
            .map(|(g, s, _)| (g, s))
            .find(|&(g, _)| active(world, g));
        let Some((gear, _slot)) = found else {
            continue;
        };
        // The traffic of an hour is measured on the hour, and a rebuild
        // in that hour slows the clients, even if it is over by then.
        for _ in 0..60 {
            world.run(1);
            if world.game().tick().is_multiple_of(60) {
                break;
            }
        }
        let slow = world
            .game()
            .business()
            .clients()
            .any(|c| c.host == Some(gear) && c.slow_now);
        assert!(slow, "clients were not slowed by the rebuild");
        return;
    }
    panic!("no rebuild was seen");
}

#[test]
fn some_drives_that_die_suddenly_warn_first_except_for_experts() {
    // Nothing here is worn, so every warning is for a sudden death.
    let first_signs = |level: Complexity| {
        let room = pooled(u16::MAX, Complexity::Engineer, Some(RaidLevel::Raid1));
        let registry = &room.world.registry;
        let mut game = at_level(&room, level, 0);
        let (mut warned, mut died) = (false, false);
        for _ in 0..120 {
            for _ in 0..DAY {
                game.step(registry);
            }
            for (gear, _) in game.business().members() {
                for (slot, _) in game.plant().drives_in(registry, gear) {
                    let wear = game.plant().drive_wear(gear, slot);
                    warned |= wear.failing() && wear.bad_sectors < 8;
                }
            }
            died |= game
                .business()
                .news()
                .any(|n| n.event == Event::DriveFailed);
            if warned && level != Complexity::Expert {
                break;
            }
        }
        let mut news: Vec<Event> = game.business().news().map(|n| n.event).collect();
        news.extend(died.then_some(Event::DriveFailed));
        (warned, news)
    };
    let (warned, news) = first_signs(Complexity::Technician);
    assert!(warned && news.contains(&Event::DriveFailing));
    let (warned, news) = first_signs(Complexity::Expert);
    assert!(!warned && !news.contains(&Event::DriveFailing));
    assert!(news.contains(&Event::DriveFailed));
}
