//! Saving a game and reading it back.

mod common;

use common::*;
use opendc_sim::{SaveError, SaveHeader, decode, encode, read_header};

#[test]
fn a_saved_game_comes_back_the_same_and_carries_on_the_same() {
    let mut room = room("na");
    let world = &mut room.world;
    world.run(DAY);
    let header = SaveHeader::of(&world.registry, world.game(), "Mine", 7);
    let bytes = encode(&header, world.game());
    assert_eq!(read_header(&bytes).unwrap(), header);
    let (read, mut game) = decode(&world.registry, &bytes).unwrap();
    assert_eq!(read, header);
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
    let header = SaveHeader::of(&world.registry, world.game(), "Mine", 7);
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
    let other = SaveHeader {
        content: header.content ^ 1,
        ..header
    };
    assert_eq!(
        refuse(&encode(&other, world.game())),
        SaveError::OtherContent
    );
}
