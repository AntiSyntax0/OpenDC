//! The room window: what a walled room is called, what it is for, and what
//! is in it.

use std::collections::BTreeSet;

use opendc_data::geom::Tile;
use opendc_sim::plant::{Kind, room_of};
use opendc_sim::style::{PALETTE_SIZE, RoomLabel, StyleChange};
use opendc_sim::{Command, MAX_NAME_CHARS};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::locale::temperature;
use crate::palette;

const BUTTON: i32 = 16;
const SWATCH: i32 = 14;

/// What a room can be for, by the name kept in the save.
pub const KINDS: [&str; 9] = [
    "server_hall",
    "lounge",
    "break_room",
    "restrooms",
    "office",
    "storage",
    "lab",
    "network_closet",
    "other",
];

/// Kinds of room where people rest, and so where decoration is of use.
pub fn is_for_staff(kind: &str) -> bool {
    matches!(kind, "lounge" | "break_room" | "restrooms" | "office")
}

#[derive(Debug, Default)]
pub struct RoomsState {
    /// A tile of the room being shown.
    tile: Option<Tile>,
    /// The tile that the name in the box was read for.
    loaded: Option<Tile>,
    name: String,
}

impl RoomsState {
    pub fn show(&mut self, tile: Tile) {
        self.tile = Some(tile);
    }
}

impl Hud {
    /// The name of each room, written where it is on the map.
    pub(super) fn room_tags(&self, pass: &mut Pass<'_>, info: &super::Info) {
        use crate::settings::RoomNames;
        let (width, height) = pass.screen();
        for tag in &info.room_tags {
            let (x, y) = tag.at;
            let w = pass.font().width(&tag.name) + 8;
            if x < 0 || y < super::TOOLBAR_HEIGHT || x > width || y > height - super::STATUS_HEIGHT
            {
                continue;
            }
            let rect = Rect::new(x - w / 2, y - 6, w, 13);
            match info.room_names {
                RoomNames::Off => {}
                RoomNames::Sign => {
                    let face = tag.color.map_or(theme::TOOLTIP, palette::color);
                    pass.fill(rect.inset(-1), theme::TEXT);
                    pass.fill(rect, face);
                    let [r, g, b, _] = face;
                    let bright = u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b);
                    let ink = if bright > 1400 {
                        theme::TEXT
                    } else {
                        [250, 250, 244, 255]
                    };
                    pass.text(rect.x + 4, rect.y + 3, &tag.name, ink);
                }
                RoomNames::Floor => {
                    let ink = tag.color.map_or([250, 250, 244, 255], palette::color);
                    pass.text(rect.x + 5, rect.y + 4, &tag.name, theme::TEXT);
                    pass.text(rect.x + 4, rect.y + 3, &tag.name, ink);
                }
            }
        }
    }

    /// For a screenshot: the room window shows the room at this tile.
    pub fn preset_room(&mut self, tile: Tile) {
        self.rooms.show(tile);
    }

    pub(super) fn rooms_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.room");
        let area = pass.window(Screen::Room.id(), &title, theme::TITLE_GREEN);
        let state = &mut self.rooms;
        let game = world.game;
        let Some(tile) = state.tile else {
            let text = strings.get("ui.room.pick");
            pass.text(area.x + 2, area.y + 4, &text, theme::TEXT_SOFT);
            return;
        };
        let room = room_of(world.registry, game.campus(), tile);
        if room.is_empty() {
            let text = strings.get("ui.room.gone");
            pass.text(area.x + 2, area.y + 4, &text, theme::TEXT_SOFT);
            return;
        }
        let label = game.style().room(&room).cloned().unwrap_or_default();
        let key = room[0];
        if state.loaded != Some(key) {
            state.loaded = Some(key);
            state.name.clone_from(&label.name);
        }
        let ask = |label: RoomLabel| {
            Action::Issue(Command::Style(StyleChange::Room { tile: key, label }))
        };

        // The name.
        let left = area.x + 2;
        let wide = 250;
        pass.text(
            left,
            area.y + 4,
            &strings.get("ui.room.name"),
            theme::HEADING,
        );
        let field = Rect::new(left, area.y + 16, wide, BUTTON);
        let help = strings.get("ui.room.name.help");
        let typing = pass.text_field(
            WidgetId("room.name", 0),
            field,
            &mut state.name,
            MAX_NAME_CHARS,
            &help,
        );
        if !typing && state.name != label.name {
            actions.push(ask(RoomLabel {
                name: state.name.trim().to_owned(),
                ..label.clone()
            }));
        }

        // What it is for.
        let mut y = area.y + 38;
        pass.text(left, y, &strings.get("ui.room.kind"), theme::HEADING);
        y += 12;
        let width = wide / 3;
        for (i, kind) in KINDS.into_iter().enumerate() {
            let (column, row) = (i as i32 % 3, i as i32 / 3);
            let rect = Rect::new(
                left + column * width,
                y + row * (BUTTON + 2),
                width - 2,
                BUTTON,
            );
            let text = strings.get(&format!("ui.room.kind.{kind}"));
            let tip = strings.get(&format!("ui.room.kind.{kind}.help"));
            let on = label.kind == kind;
            if pass.button(WidgetId("room.kind", i as u32), rect, &text, on, &tip) {
                let kind = if on { String::new() } else { kind.to_owned() };
                actions.push(ask(RoomLabel {
                    kind,
                    ..label.clone()
                }));
            }
        }
        y += 3 * (BUTTON + 2) + 4;

        // Its color, which tints its name on the site.
        pass.text(left, y, &strings.get("ui.room.color"), theme::HEADING);
        y += 12;
        let none = Rect::new(left, y, SWATCH * 2, SWATCH);
        let text = strings.get("ui.room.color.none");
        if pass.button(
            WidgetId("room.color", 99),
            none,
            &text,
            label.color.is_none(),
            "",
        ) && label.color.is_some()
        {
            actions.push(ask(RoomLabel {
                color: None,
                ..label.clone()
            }));
        }
        for c in 0..PALETTE_SIZE {
            let (column, row) = (i32::from(c % 8), i32::from(c / 8));
            let rect = Rect::new(
                left + SWATCH * 2 + 6 + column * (SWATCH + 2),
                y + row * (SWATCH + 2),
                SWATCH,
                SWATCH,
            );
            let on = label.color == Some(c);
            let (hovered, clicked) = pass.region(WidgetId("room.swatch", u32::from(c)), rect, "");
            if on || hovered {
                pass.fill(rect.inset(-1), theme::TEXT);
            }
            pass.fill(rect, palette::color(c));
            if clicked && !on {
                actions.push(ask(RoomLabel {
                    color: Some(c),
                    ..label.clone()
                }));
            }
        }

        // What is in it, along the right.
        let x = left + wide + 14;
        let mut column =
            super::column::Column::new(Rect::new(x, area.y + 2, area.right() - x, area.h));
        let plant = game.plant();
        let tiles: BTreeSet<Tile> = room.iter().copied().collect();
        let (mut racks, mut servers, mut coolers) = (0, 0, 0);
        for (id, gear) in plant.gear() {
            let Some(at) = plant.tile_of(id) else {
                continue;
            };
            if !tiles.contains(&at) {
                continue;
            }
            match gear.kind {
                Kind::Rack(_) => racks += 1,
                Kind::Server { .. } => servers += 1,
                Kind::Cooler(_) => coolers += 1,
                _ => {}
            }
        }
        let hottest = room.iter().map(|&t| plant.air_at(t)).max().unwrap_or(0);
        let coolest = room.iter().map(|&t| plant.air_at(t)).min().unwrap_or(0);
        column.text(pass, &strings.get("ui.room.stats"), theme::HEADING);
        for (key, value) in [
            ("ui.room.tiles", room.len().to_string()),
            ("ui.room.racks", racks.to_string()),
            ("ui.room.servers", servers.to_string()),
            ("ui.room.coolers", coolers.to_string()),
            ("ui.room.warmest", temperature(hottest)),
            ("ui.room.coolest", temperature(coolest)),
            (
                "ui.room.comfort",
                world
                    .game
                    .style()
                    .comfort_of(world.registry, world.game.campus(), &room)
                    .to_string(),
            ),
        ] {
            column.text(pass, &strings.with(key, &value), theme::TEXT);
        }
        let climate = match plant.room_climate(&room) {
            Some(_) => "ui.room.climate_set",
            None => "ui.room.climate_usual",
        };
        column.text(pass, &strings.get(climate), theme::TEXT_SOFT);
        if is_for_staff(&label.kind) {
            column.text(pass, &strings.get("ui.room.for_staff"), theme::TEXT_SOFT);
            let bonus = world
                .game
                .style()
                .rest_bonus(world.registry, world.game.campus());
            column.text(
                pass,
                &strings.with("ui.room.rest_bonus", &bonus.to_string()),
                theme::TEXT_SOFT,
            );
        }
    }
}

/// Where each named room's tag goes, in interface pixels.
pub fn room_tags_of(
    registry: &opendc_data::Registry,
    game: &opendc_sim::GameState,
    camera: &opendc_render::iso::Camera,
    viewport: (u32, u32),
    scale: f32,
) -> Vec<super::RoomTag> {
    let map = crate::scene::map_size(game.campus());
    let mut seen = BTreeSet::new();
    let mut tags = Vec::new();
    for (tile, label) in game.style().room_tiles() {
        if label.name.is_empty() || seen.contains(&tile) {
            continue;
        }
        let room = room_of(registry, game.campus(), tile);
        seen.extend(room.iter().copied());
        let n = room.len().max(1) as f32;
        let (sx, sy) = room.iter().fold((0.0, 0.0), |(x, y), t| {
            (x + t.0 as f32 / n, y + t.1 as f32 / n)
        });
        let middle = (sx.floor() as i32, sy.floor() as i32);
        let at = crate::scene::screen_point(camera, map, viewport, middle);
        tags.push(super::RoomTag {
            at: ((at.0 / scale) as i32, (at.1 / scale) as i32),
            name: label.name.clone(),
            color: label.color,
        });
    }
    tags
}
