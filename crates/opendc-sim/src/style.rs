//! What the player has made their own: names, colors, tags, room labels and
//! notes. None of it changes how the simulation runs.

use std::collections::BTreeMap;

use opendc_data::{Id, Registry, geom::Tile};
use serde::{Deserialize, Serialize};

use crate::campus::{Campus, TraySlot};
use crate::command::valid_name;
use crate::plant::{Plant, room_of};
use crate::{CommandError as E, MAX_NAME_CHARS};

/// How many colors the palettes have. A color is an index the interface
/// draws as it likes, so mods and settings can change the look.
pub const PALETTE_SIZE: u8 = 16;
/// The most notes a game keeps, and the longest one.
pub const MAX_NOTES: usize = 100;
pub const MAX_NOTE_CHARS: usize = 4000;

/// A name and a color put on a room.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomLabel {
    pub name: String,
    /// The room's type, by a name from the data (such as `lounge`). Empty is
    /// none.
    pub kind: String,
    /// A color from the palette, or none.
    pub color: Option<u8>,
}

/// A name and a color put on a rack or other equipment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub color: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: u32,
    pub title: String,
    pub text: String,
}

/// The choices of look that apply to the whole site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palettes {
    /// A color for walls, floors and cable trays from the palette, or the
    /// usual.
    pub walls: Option<u8>,
    pub floors: Option<u8>,
    pub trays: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    /// The name of the data center.
    pub site_name: String,
    pub palettes: Palettes,
    /// Labels for the tiles of each room, kept as they are for climate.
    rooms: BTreeMap<Tile, RoomLabel>,
    /// Names for utility boxes, by line.
    boxes: BTreeMap<u32, String>,
    /// Tags for racks and other equipment.
    gear: BTreeMap<u32, Tag>,
    /// The color of each sort of cable, and of single cables over it.
    cable_colors: BTreeMap<Id, u8>,
    link_colors: BTreeMap<u32, u8>,
    tray_colors: BTreeMap<TraySlot, u8>,
    notes: Vec<Note>,
    next_note: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StyleChange {
    SiteName(String),
    Palettes(Palettes),
    /// Labels the room that holds the tile. An empty label clears it.
    Room {
        tile: Tile,
        label: RoomLabel,
    },
    BoxName {
        hookup: u32,
        name: String,
    },
    Gear {
        gear: u32,
        tag: Tag,
    },
    CableColor {
        cable: Id,
        color: Option<u8>,
    },
    LinkColor {
        link: u32,
        color: Option<u8>,
    },
    TrayColor {
        slot: TraySlot,
        color: Option<u8>,
    },
    /// Adds a note when `id` is none, or rewrites that one.
    Note {
        id: Option<u32>,
        title: String,
        text: String,
    },
    DeleteNote {
        id: u32,
    },
}

fn name_ok(name: &str) -> bool {
    name.is_empty() || valid_name(name)
}

fn color_ok(color: Option<u8>) -> bool {
    color.is_none_or(|c| c < PALETTE_SIZE)
}

/// The kinds of room that staff use to rest in.
pub const STAFF_ROOMS: [&str; 4] = ["lounge", "break_room", "restrooms", "office"];
/// The most the comfort of the site can help staff rest, in percent.
pub const MOST_REST_BONUS: u32 = 50;

impl Style {
    /// The points of comfort that a room's furnishings add up to.
    pub fn comfort_of(&self, registry: &Registry, campus: &Campus, room: &[Tile]) -> u32 {
        room.iter()
            .filter_map(|&at| campus.shelf(at).filter(|s| s.todo == 0))
            .filter_map(|shelf| registry.shelving.get(&shelf.kind))
            .map(|entry| u32::from(entry.spec.comfort))
            .sum()
    }

    /// How much better staff rest for what the site has in its lounges, break
    /// rooms, restrooms and offices, in percent.
    pub fn rest_bonus(&self, registry: &Registry, campus: &Campus) -> u32 {
        let mut counted: std::collections::BTreeSet<Tile> = std::collections::BTreeSet::new();
        let mut total = 0;
        for (tile, shelf) in campus.shelves() {
            let comforts = registry
                .shelving
                .get(&shelf.kind)
                .is_some_and(|e| e.spec.comfort > 0);
            if shelf.todo > 0 || !comforts || counted.contains(&tile) {
                continue;
            }
            let room = crate::plant::room_of(registry, campus, tile);
            counted.extend(room.iter().copied());
            let staff = self
                .room(&room)
                .is_some_and(|l| STAFF_ROOMS.contains(&l.kind.as_str()));
            if staff {
                total += self.comfort_of(registry, campus, &room);
            }
        }
        total.min(MOST_REST_BONUS)
    }

    pub fn room(&self, room: &[Tile]) -> Option<&RoomLabel> {
        room.iter().find_map(|t| self.rooms.get(t))
    }

    /// Every labelled tile, for drawing.
    pub fn room_tiles(&self) -> impl Iterator<Item = (Tile, &RoomLabel)> {
        self.rooms.iter().map(|(t, l)| (*t, l))
    }

    /// The color put on the room a tile is in, if any.
    pub fn tile_color(&self, tile: Tile) -> Option<u8> {
        self.rooms.get(&tile).and_then(|l| l.color)
    }

    pub fn box_name(&self, hookup: u32) -> Option<&str> {
        self.boxes.get(&hookup).map(String::as_str)
    }

    pub fn tag(&self, gear: u32) -> Option<&Tag> {
        self.gear.get(&gear)
    }

    pub fn tags(&self) -> impl Iterator<Item = (u32, &Tag)> {
        self.gear.iter().map(|(g, t)| (*g, t))
    }

    pub fn cable_color(&self, cable: &Id) -> Option<u8> {
        self.cable_colors.get(cable).copied()
    }

    /// The color a link is drawn in: its own, else its sort's.
    pub fn link_color(&self, link: u32, cable: &Id) -> Option<u8> {
        self.link_colors
            .get(&link)
            .copied()
            .or_else(|| self.cable_color(cable))
    }

    pub fn tray_color(&self, slot: TraySlot) -> Option<u8> {
        self.tray_colors.get(&slot).copied().or(self.palettes.trays)
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub(crate) fn apply(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        plant: &Plant,
        change: &StyleChange,
    ) -> Result<(), E> {
        match change {
            StyleChange::SiteName(name) => {
                require(name_ok(name), E::InvalidName)?;
                require(self.site_name != *name, E::NothingToDo)?;
                self.site_name.clone_from(name);
            }
            StyleChange::Palettes(palettes) => {
                for c in [palettes.walls, palettes.floors, palettes.trays] {
                    require(color_ok(c), E::BadColor)?;
                }
                require(self.palettes != *palettes, E::NothingToDo)?;
                self.palettes = *palettes;
            }
            StyleChange::Room { tile, label } => {
                require(name_ok(&label.name), E::InvalidName)?;
                require(label.kind.chars().count() <= MAX_NAME_CHARS, E::InvalidName)?;
                require(color_ok(label.color), E::BadColor)?;
                let room = room_of(registry, campus, *tile);
                require(!room.is_empty(), E::NeedsFloor)?;
                let empty = *label == RoomLabel::default();
                require(
                    self.room(&room).map_or(!empty, |old| old != label),
                    E::NothingToDo,
                )?;
                for t in &room {
                    self.rooms.remove(t);
                    if !empty {
                        self.rooms.insert(*t, label.clone());
                    }
                }
            }
            StyleChange::BoxName { hookup, name } => {
                require(campus.hookup(*hookup).is_some(), E::UnknownHookup)?;
                require(name_ok(name), E::InvalidName)?;
                if name.is_empty() {
                    require(self.boxes.remove(hookup).is_some(), E::NothingToDo)?;
                } else {
                    let old = self.boxes.insert(*hookup, name.clone());
                    require(old.as_ref() != Some(name), E::NothingToDo)?;
                }
            }
            StyleChange::Gear { gear, tag } => {
                require(plant.gear().any(|(id, _)| id == *gear), E::NoSuchGear)?;
                require(name_ok(&tag.name), E::InvalidName)?;
                require(color_ok(tag.color), E::BadColor)?;
                if *tag == Tag::default() {
                    require(self.gear.remove(gear).is_some(), E::NothingToDo)?;
                } else {
                    let old = self.gear.insert(*gear, tag.clone());
                    require(old.as_ref() != Some(tag), E::NothingToDo)?;
                }
            }
            StyleChange::CableColor { cable, color } => {
                require(registry.cable.contains_key(cable), E::UnknownItem)?;
                require(color_ok(*color), E::BadColor)?;
                let changed = set(&mut self.cable_colors, cable.clone(), *color);
                require(changed, E::NothingToDo)?;
            }
            StyleChange::LinkColor { link, color } => {
                require(plant.link(*link).is_some(), E::UnknownLink)?;
                require(color_ok(*color), E::BadColor)?;
                require(set(&mut self.link_colors, *link, *color), E::NothingToDo)?;
            }
            StyleChange::TrayColor { slot, color } => {
                require(campus.tray(*slot).is_some(), E::UnknownItem)?;
                require(color_ok(*color), E::BadColor)?;
                require(set(&mut self.tray_colors, *slot, *color), E::NothingToDo)?;
            }
            StyleChange::Note { id, title, text } => {
                let plain =
                    title.chars().count() <= MAX_NAME_CHARS && !title.chars().any(char::is_control);
                require(plain, E::InvalidName)?;
                require(text.chars().count() <= MAX_NOTE_CHARS, E::InvalidName)?;
                match id {
                    None => {
                        require(self.notes.len() < MAX_NOTES, E::TooManyNotes)?;
                        self.next_note += 1;
                        let id = self.next_note;
                        let (title, text) = (title.clone(), text.clone());
                        self.notes.push(Note { id, title, text });
                    }
                    Some(id) => {
                        let note = self.notes.iter_mut().find(|n| n.id == *id);
                        let note = note.ok_or(E::UnknownNote)?;
                        require(note.title != *title || note.text != *text, E::NothingToDo)?;
                        note.title.clone_from(title);
                        note.text.clone_from(text);
                    }
                }
            }
            StyleChange::DeleteNote { id } => {
                let at = self.notes.iter().position(|n| n.id == *id);
                self.notes.remove(at.ok_or(E::UnknownNote)?);
            }
        }
        Ok(())
    }
}

/// Sets or clears an entry. False if nothing changed.
fn set<K: Ord>(map: &mut BTreeMap<K, u8>, key: K, color: Option<u8>) -> bool {
    match color {
        Some(c) => map.insert(key, c) != Some(c),
        None => map.remove(&key).is_some(),
    }
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}
