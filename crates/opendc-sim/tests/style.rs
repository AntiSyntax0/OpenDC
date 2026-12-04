//! Names, colors, tags and notes.

mod common;

use common::*;
use opendc_sim::style::{PALETTE_SIZE, Palettes, RoomLabel, StyleChange, Tag};
use opendc_sim::{Command, CommandError as E};

fn change(change: StyleChange) -> Command {
    Command::Style(change)
}

#[test]
fn rooms_racks_and_the_site_can_be_named() {
    let mut room = room("na");
    let rack = room.rack;
    let world = &mut room.world;
    let tile = world.game().campus().floors().next().expect("a floor").0;
    world.apply(change(StyleChange::SiteName("North Hall".into())));
    assert_eq!(world.game().style().site_name, "North Hall");
    assert_eq!(
        world.refused(change(StyleChange::SiteName("North Hall".into()))),
        E::NothingToDo
    );
    let label = RoomLabel {
        name: "Hall A".into(),
        kind: "server_hall".into(),
        color: Some(3),
    };
    world.apply(change(StyleChange::Room {
        tile,
        label: label.clone(),
    }));
    let tiles = opendc_sim::plant::room_of(&registry(), world.game().campus(), tile);
    assert_eq!(world.game().style().room(&tiles), Some(&label));
    world.apply(change(StyleChange::Room {
        tile,
        label: RoomLabel::default(),
    }));
    assert!(world.game().style().room(&tiles).is_none());
    let tag = Tag {
        name: "Client X".into(),
        color: Some(1),
    };
    world.apply(change(StyleChange::Gear {
        gear: rack,
        tag: tag.clone(),
    }));
    assert_eq!(world.game().style().tag(rack), Some(&tag));
    let bad = Palettes {
        walls: Some(PALETTE_SIZE),
        ..Palettes::default()
    };
    assert_eq!(
        world.refused(change(StyleChange::Palettes(bad))),
        E::BadColor
    );
}

#[test]
fn notes_are_added_changed_and_deleted() {
    let mut world = World::new("na");
    let note = |id, title: &str, text: &str| {
        change(StyleChange::Note {
            id,
            title: title.into(),
            text: text.into(),
        })
    };
    world.apply(note(None, "Todo", "buy racks"));
    world.apply(note(None, "Ideas", ""));
    let id = world.game().style().notes()[0].id;
    world.apply(note(Some(id), "Todo", "buy more racks"));
    assert_eq!(world.game().style().notes()[0].text, "buy more racks");
    world.apply(change(StyleChange::DeleteNote { id }));
    assert_eq!(world.game().style().notes().len(), 1);
    assert_eq!(
        world.refused(change(StyleChange::DeleteNote { id })),
        E::UnknownNote
    );
}
