//! Making the data center your own: its names, the colors of walls, floors,
//! trays and cables, and how room names show.

use opendc_data::Id;
use opendc_sim::style::{PALETTE_SIZE, Palettes, StyleChange};
use opendc_sim::{Command, MAX_NAME_CHARS};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::servers::{row_colors, tall_row};
use super::{Action, Hud, Info, Screen, World};
use crate::palette;
use crate::settings::RoomNames;

const BUTTON: i32 = 16;
const SWATCH: i32 = 12;
const CABLES: WidgetId = WidgetId("customize.cables", 0);

#[derive(Debug, Default)]
pub struct CustomizeState {
    company: String,
    site: String,
    /// Whether the boxes have been filled from the game.
    read: bool,
    cable: Option<Id>,
}

/// A row of swatches, with a button for the usual color first. Returns the
/// choice if it changed.
fn swatches(
    pass: &mut Pass<'_>,
    (x, y): (i32, i32),
    name: &'static str,
    usual: &str,
    now: Option<u8>,
) -> Option<Option<u8>> {
    let mut chosen = None;
    let rect = Rect::new(x, y, 48, BUTTON - 2);
    if pass.button(WidgetId(name, 99), rect, usual, now.is_none(), "") && now.is_some() {
        chosen = Some(None);
    }
    for c in 0..PALETTE_SIZE {
        let rect = Rect::new(x + 52 + i32::from(c) * (SWATCH + 2), y + 1, SWATCH, SWATCH);
        let (hovered, clicked) = pass.region(WidgetId(name, u32::from(c)), rect, "");
        if now == Some(c) || hovered {
            pass.fill(rect.inset(-1), theme::TEXT);
        }
        pass.fill(rect, palette::color(c));
        if clicked && now != Some(c) {
            chosen = Some(Some(c));
        }
    }
    chosen
}

impl Hud {
    pub(super) fn customize_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.customize");
        let area = pass.window(Screen::Customize.id(), &title, theme::TITLE_GREEN);
        let state = &mut self.customize;
        let game = world.game;
        let style = game.style();
        if !state.read {
            state.read = true;
            state.company = game.company().name.clone();
            state.site = style.site_name.clone();
        }

        // Names.
        let left = area.x + 2;
        let label_w = 110;
        let box_w = 220;
        let mut y = area.y;
        pass.text(
            left,
            y + 4,
            &strings.get("ui.customize.company"),
            theme::TEXT,
        );
        let field = Rect::new(left + label_w, y, box_w, BUTTON);
        let help = strings.get("ui.customize.company.help");
        let typing = pass.text_field(
            WidgetId("customize.company", 0),
            field,
            &mut state.company,
            MAX_NAME_CHARS,
            &help,
        );
        let now = &game.company().name;
        if !typing && state.company != *now {
            if state.company.trim().is_empty() {
                state.company.clone_from(now);
            } else {
                let name = state.company.trim().to_owned();
                actions.push(Action::Issue(Command::RenameCompany { name }));
            }
        }
        y += BUTTON + 4;
        pass.text(left, y + 4, &strings.get("ui.customize.site"), theme::TEXT);
        let field = Rect::new(left + label_w, y, box_w, BUTTON);
        let help = strings.get("ui.customize.site.help");
        let typing = pass.text_field(
            WidgetId("customize.site", 0),
            field,
            &mut state.site,
            MAX_NAME_CHARS,
            &help,
        );
        if !typing && state.site != style.site_name {
            let name = state.site.trim().to_owned();
            actions.push(Action::Issue(Command::Style(StyleChange::SiteName(name))));
        }
        y += BUTTON + 8;

        // Colors for the whole site.
        let usual = strings.get("ui.customize.usual");
        let palettes = style.palettes;
        pass.text(left, y, &strings.get("ui.customize.colors"), theme::HEADING);
        y += 12;
        #[allow(clippy::type_complexity)]
        let rows: [(
            &'static str,
            &str,
            Option<u8>,
            fn(&mut Palettes, Option<u8>),
        ); 3] = [
            (
                "customize.walls",
                "ui.customize.walls",
                palettes.walls,
                |p, c| p.walls = c,
            ),
            (
                "customize.floors",
                "ui.customize.floors",
                palettes.floors,
                |p, c| p.floors = c,
            ),
            (
                "customize.trays",
                "ui.customize.trays",
                palettes.trays,
                |p, c| p.trays = c,
            ),
        ];
        for (name, key, now, set) in rows {
            pass.text(left, y + 3, &strings.get(key), theme::TEXT);
            if let Some(chosen) = swatches(pass, (left + 70, y), name, &usual, now) {
                let mut next = palettes;
                set(&mut next, chosen);
                actions.push(Action::Issue(Command::Style(StyleChange::Palettes(next))));
            }
            y += BUTTON + 1;
        }
        y += 6;

        // Cables, one sort at a time.
        pass.text(left, y, &strings.get("ui.customize.cables"), theme::HEADING);
        y += 12;
        let cables: Vec<(&Id, &str)> = world
            .registry
            .cable
            .iter()
            .map(|(id, entry)| (id, entry.name.as_str()))
            .collect();
        if state
            .cable
            .as_ref()
            .is_none_or(|c| !cables.iter().any(|(id, _)| *id == c))
        {
            state.cable = cables.first().map(|(id, _)| (*id).clone());
        }
        let list_h = area.bottom() - BUTTON - 4 - y;
        let list = Rect::new(left, y, 230, list_h);
        let selected = cables
            .iter()
            .position(|(id, _)| Some(*id) == state.cable.as_ref());
        let clicked = pass.list(
            CABLES,
            list,
            14,
            cables.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let name = pass.font().fit(cables[i].1, row.w - 24);
                tall_row(pass, row, row_colors(Some(i) == selected), [&name, ""], "");
                if let Some(c) = style.cable_color(cables[i].0) {
                    pass.fill(
                        Rect::new(row.right() - 16, row.y + 2, 12, 9),
                        palette::color(c),
                    );
                }
            },
        );
        if let Some(i) = clicked {
            state.cable = Some(cables[i].0.clone());
        }
        if let Some(cable) = state.cable.clone() {
            let x = list.right() + 10;
            let now = style.cable_color(&cable);
            pass.text(
                x,
                y + 2,
                &strings.get("ui.customize.cable_color"),
                theme::TEXT,
            );
            // Two rows of eight, then the usual.
            let at = y + 16;
            let none = Rect::new(x, at, 60, BUTTON - 2);
            if pass.button(
                WidgetId("customize.cable", 99),
                none,
                &usual,
                now.is_none(),
                "",
            ) && now.is_some()
            {
                actions.push(Action::Issue(Command::Style(StyleChange::CableColor {
                    cable: cable.clone(),
                    color: None,
                })));
            }
            for c in 0..PALETTE_SIZE {
                let (col, row) = (i32::from(c % 8), i32::from(c / 8));
                let rect = Rect::new(
                    x + col * (SWATCH + 4),
                    at + 20 + row * (SWATCH + 4),
                    SWATCH + 2,
                    SWATCH + 2,
                );
                let (hovered, clicked) =
                    pass.region(WidgetId("customize.cable", u32::from(c)), rect, "");
                if now == Some(c) || hovered {
                    pass.fill(rect.inset(-1), theme::TEXT);
                }
                pass.fill(rect, palette::color(c));
                if clicked && now != Some(c) {
                    actions.push(Action::Issue(Command::Style(StyleChange::CableColor {
                        cable: cable.clone(),
                        color: Some(c),
                    })));
                }
            }
        }

        // How room names show.
        let y = area.bottom() - BUTTON;
        pass.text(
            left,
            y + 4,
            &strings.get("ui.customize.room_names"),
            theme::TEXT,
        );
        let mut x = left + 110;
        for (i, mode) in RoomNames::ALL.into_iter().enumerate() {
            let rect = Rect::new(x, y, 80, BUTTON);
            x += 82;
            let text = strings.get(&format!("ui.room_names.{}", mode.name()));
            let on = info.room_names == mode;
            if pass.button(
                WidgetId("customize.room_names", i as u32),
                rect,
                &text,
                on,
                "",
            ) && !on
            {
                actions.push(Action::SetRoomNames(mode));
            }
        }
    }

    /// While a cable is lit up, a strip of colors to paint that one run in.
    pub(super) fn paint_strip(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let Some(link) = self.shown_link else {
            return;
        };
        let Some(run) = world.game.plant().link(link) else {
            return;
        };
        let strings = &self.strings;
        let now = world.game.style().link_color(link, &run.cable);
        let (_, height) = pass.screen();
        let label = strings.get("ui.paint.label");
        let width = pass.font().width(&label) + 8 + 52 + i32::from(PALETTE_SIZE) * (SWATCH + 2) + 4;
        let rect = Rect::new(4, height - super::STATUS_HEIGHT - 18, width, 16);
        pass.fill(rect, theme::TOOLTIP);
        pass.text(rect.x + 4, rect.y + 4, &label, theme::TEXT);
        let mut x = rect.x + 8 + pass.font().width(&label);
        let usual = strings.get("ui.customize.usual");
        let button = Rect::new(x, rect.y + 1, 48, 14);
        if pass.button(WidgetId("paint.usual", 0), button, &usual, false, "") {
            actions.push(Action::Issue(Command::Style(StyleChange::LinkColor {
                link,
                color: None,
            })));
        }
        x += 52;
        for c in 0..PALETTE_SIZE {
            let swatch = Rect::new(x, rect.y + 2, SWATCH, SWATCH);
            x += SWATCH + 2;
            let id = WidgetId("paint.swatch", u32::from(c));
            let (hovered, clicked) = pass.region(id, swatch, "");
            if now == Some(c) || hovered {
                pass.fill(swatch.inset(-1), theme::TEXT);
            }
            pass.fill(swatch, palette::color(c));
            if clicked && now != Some(c) {
                actions.push(Action::Issue(Command::Style(StyleChange::LinkColor {
                    link,
                    color: Some(c),
                })));
            }
        }
    }
}
