//! Saving a game and reading it back.

mod common;

use common::*;
use opendc_sim::business::Event;
use opendc_sim::{Loaded, SAVE_VERSION, SaveError, SaveHeader, Skill, decode, encode, read_header};

#[test]
fn a_saved_game_comes_back_the_same_and_carries_on_the_same() {
    let mut room = room("na");
    let world = &mut room.world;
    world.run(DAY);
    let header = SaveHeader::of(&world.registry, Vec::new(), world.game(), "Mine", 7);
    let bytes = encode(&header, world.game());
    assert_eq!(read_header(&bytes).unwrap(), header);
    let Loaded {
        header: read,
        mut game,
        other_content,
        version,
    } = decode(&world.registry, &bytes).unwrap();
    assert_eq!(version, SAVE_VERSION);
    assert_eq!(read, header);
    assert!(!other_content);
    assert_eq!(game.hash(), world.game().hash());
    for _ in 0..3 * DAY {
        game.step(&world.registry);
    }
    world.run(3 * DAY);
    assert_eq!(game.hash(), world.game().hash());
}

#[test]
fn bad_files_are_refused_without_a_fuss() {
    let world = World::new("eu");
    let header = SaveHeader::of(&world.registry, Vec::new(), world.game(), "Mine", 7);
    let bytes = encode(&header, world.game());
    let refuse = |bytes: &[u8]| decode(&world.registry, bytes).unwrap_err();
    assert_eq!(refuse(b"hello"), SaveError::NotASave);
    let mut newer = bytes.clone();
    newer[8] += 1;
    assert_eq!(refuse(&newer), SaveError::OtherVersion);
    let mut flipped = bytes.clone();
    *flipped.last_mut().unwrap() ^= 1;
    assert_eq!(refuse(&flipped), SaveError::Damaged);
    for cut in [9, 12, 20, bytes.len() / 2, bytes.len() - 1] {
        assert_eq!(refuse(&bytes[..cut]), SaveError::Damaged, "cut at {cut}");
    }
    let mut ancient = bytes.clone();
    ancient[8] = 1;
    assert_eq!(refuse(&ancient), SaveError::OtherVersion);
}

#[test]
fn a_save_loads_with_other_content_while_all_it_uses_is_there() {
    let mut room = room("na");
    room.world.run(DAY);
    let world = &room.world;
    let header = SaveHeader::of(&world.registry, Vec::new(), world.game(), "Mine", 7);
    let bytes = encode(&header, world.game());

    // Something new, or changed, does no harm.
    let mut more = registry();
    let (new, copy) = {
        let (_, segment) = more.segment.iter().next().unwrap();
        (id("segment/newcomers"), segment.clone())
    };
    more.segment.insert(new, copy);
    let loaded = decode(&more, &bytes).unwrap();
    assert!(loaded.other_content);
    assert_eq!(loaded.game.hash(), world.game().hash());

    // Something in use that is gone does.
    let mut fewer = registry();
    fewer.rack.remove(&id("rack/open_42"));
    assert_eq!(
        decode(&fewer, &bytes).unwrap_err(),
        SaveError::MissingContent(vec![id("rack/open_42")])
    );
}

/// Where each save of a published layout is kept, beside the state as the build
/// that wrote it saw it.
fn saved_by(version: u16, kind: &str) -> Vec<u8> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves");
    let path = folder.join(format!("{version}.{kind}"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Everything that was there then is the same now. What has been added since may
/// be anything.
fn assert_kept(old: &rmpv::Value, new: &rmpv::Value, at: &str) {
    use rmpv::Value;
    match (old, new) {
        (Value::Map(old), Value::Map(new)) => {
            for (key, value) in old {
                let (_, now) = new
                    .iter()
                    .find(|(k, _)| k == key)
                    .unwrap_or_else(|| panic!("{at}: {key} is gone"));
                assert_kept(value, now, &format!("{at}.{key}"));
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            assert_eq!(old.len(), new.len(), "{at}");
            for (i, (old, new)) in old.iter().zip(new).enumerate() {
                assert_kept(old, new, &format!("{at}.{i}"));
            }
        }
        _ => assert_eq!(old, new, "{at}"),
    }
}

fn tree(bytes: &[u8]) -> rmpv::Value {
    rmpv::decode::read_value(&mut &bytes[..]).unwrap()
}

/// OpenDC 0.1.1 wrote version 2, and test build 35 version 3. Every version
/// published must go on loading; a new one adds its save here.
#[test]
fn saves_from_every_published_layout_still_load() {
    let registry = registry();
    for version in 2..=SAVE_VERSION {
        let bytes = saved_by(version, "sav");
        assert_eq!(bytes[8..10], version.to_le_bytes());
        let mut loaded = decode(&registry, &bytes).unwrap_or_else(|e| panic!("{version}: {e}"));
        assert_eq!(read_header(&bytes).unwrap(), loaded.header);
        let now = rmp_serde::to_vec_named(&loaded.game).unwrap();
        let mut then = tree(&saved_by(version, "expect"));
        // Counted afresh for saves from before there was a count.
        if version < 3 {
            drop_field(&mut then, "names_used");
        }
        let now = tree(&now);
        // Saves from before there was heat are given a unit to cool with,
        // which takes a number, and the news says so.
        // Saves from before gear wanted looking after are given all of it
        // just serviced, and told so.
        // Saves from before routers keep all they own working without one,
        // and are told so.
        if version < 26 {
            let told = loaded.game.business().news().last().unwrap();
            assert_eq!(told.event, Event::RoutersArrive);
            assert!(loaded.game.plant().gear().all(|(_, g)| g.exempt));
            assert!(loaded.game.shop().orders().iter().all(|o| o.exempt));
            assert_eq!(
                loaded.game.level_of(Skill::Network),
                loaded.game.level_of(Skill::Cabling)
            );
            drop_field(&mut then, "news");
        }
        // Saves from before spanning tree keep their spare cables and loops
        // as they were.
        if version < 28 {
            assert!(loaded.game.plant().gear().all(|(_, g)| g.before_trees));
            assert!(loaded.game.shop().orders().iter().all(|o| o.before_trees));
        }
        // Saves from before VLANs put the clients who are kept apart in
        // VLANs of their own, where the network level has them.
        if version < 29
            && loaded.game.level_of(Skill::Network) != opendc_sim::Complexity::Technician
        {
            let plant = loaded.game.plant();
            assert!(
                loaded
                    .game
                    .business()
                    .clients()
                    .filter(|c| c.kept_apart() && c.vlan.is_none())
                    .all(|c| plant.client_gear(c.number).next().is_none())
            );
        }
        // Saves from before ducts are told how air gets about now.
        if version < 23 {
            let mut news = loaded.game.business().news().rev();
            assert_eq!(news.nth(1).unwrap().event, Event::AirflowChanges);
            drop_field(&mut then, "news");
        }
        if version < 22 {
            let mut news = loaded.game.business().news().rev();
            assert_eq!(news.nth(2).unwrap().event, Event::UpkeepArrives);
            drop_field(&mut then, "news");
            drop_field(&mut then, "serviced");
        }
        if version < 19 {
            let mut news = loaded.game.business().news().rev();
            assert_eq!(news.nth(3).unwrap().event, Event::HardwareArrives);
            drop_field(&mut then, "news");
            // Where cables run by themselves, servers wait for one more.
            drop_field(&mut then, "to_cable");
        }
        if version < 18 {
            let mut news = loaded.game.business().news().rev();
            assert_eq!(news.nth(4).unwrap().event, Event::CoolingArrives);
            drop_field(&mut then, "numbered");
        }
        assert_kept(&then, &now, &version.to_string());
        // And the game goes on.
        for _ in 0..40 * DAY {
            loaded.game.step(&registry);
        }
    }
}

fn drop_field(value: &mut rmpv::Value, name: &str) {
    if let rmpv::Value::Map(fields) = value {
        fields.retain(|(k, _)| k.as_str() != Some(name));
        for (_, v) in fields {
            drop_field(v, name);
        }
    }
}

/// Writes `tests/saves/<SAVE_VERSION>.sav` and `.expect` from a game with a
/// name and colors set. Run it once when raising the version:
/// `cargo test -p opendc-sim --test save -- --ignored write_fixture`.
#[test]
#[ignore = "writes the fixtures for the current layout"]
fn write_fixture() {
    use opendc_sim::Command;
    use opendc_sim::style::{Palettes, StyleChange};
    let mut room = room("na");
    let world = &mut room.world;
    world.run(DAY);
    world.apply(Command::Style(StyleChange::SiteName("North Hall".into())));
    world.apply(Command::Style(StyleChange::Palettes(Palettes {
        walls: Some(2),
        floors: Some(5),
        trays: None,
    })));
    world.apply(Command::BuySite {
        place: id("place/eu_de"),
        name: "Frankfurt".into(),
    });
    let header = SaveHeader::of(&world.registry, Vec::new(), world.game(), "Mine", 7);
    let bytes = encode(&header, world.game());
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves");
    std::fs::write(folder.join(format!("{SAVE_VERSION}.sav")), &bytes).unwrap();
    let state = rmp_serde::to_vec_named(world.game()).unwrap();
    std::fs::write(folder.join(format!("{SAVE_VERSION}.expect")), state).unwrap();
}
