//! The window where a server's drives are set up as arrays: those of the
//! design in the builder, or of a server that has been delivered.

use opendc_data::defs::{Media, RaidLevel};
use opendc_sim::Command;
use opendc_sim::business::{drive_kind, fewest, holds, layout};
use opendc_sim::plant::Kind;
use opendc_sim::server::{ArrayRole, ArraySetup, Design, MAX_ARRAYS, Slot};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::business::{refusal, words as business_words};
use super::column::Column;
use super::servers::words::fill;
use super::servers::{TALL_ROW, action_button, row_colors, tall_row};
use super::{Action, Hud, Screen, World};
use crate::gear::label;
use crate::strings::Strings;

const LIST: WidgetId = WidgetId("arrays.list", 0);
const LIST_WIDTH: i32 = 220;
const BUTTON: i32 = 16;

const LEVELS: [RaidLevel; 5] = [
    RaidLevel::Raid0,
    RaidLevel::Raid1,
    RaidLevel::Raid5,
    RaidLevel::Raid6,
    RaidLevel::Raid10,
];

#[derive(Default)]
pub struct ArraysState {
    /// The delivered server being set up, or none for the builder's design.
    gear: Option<u32>,
    /// Changes to a delivered server that have not been applied.
    draft: Option<Vec<ArraySetup>>,
    chosen: usize,
}

impl ArraysState {
    /// Turns to a delivered server, or to the design in the builder.
    pub fn show(&mut self, gear: Option<u32>) {
        *self = Self {
            gear,
            ..Self::default()
        };
    }
}

/// A line of the list: a chosen array, or the loose drives of one kind.
enum Row {
    Array(usize),
    Loose(Vec<Slot>),
}

/// The drives of each kind that no array has, in the order of their slots.
fn loose(world: &World<'_>, design: &Design, arrays: &[ArraySetup]) -> Vec<Vec<Slot>> {
    [(Media::Ssd, true), (Media::Ssd, false), (Media::Hdd, false)]
        .into_iter()
        .filter_map(|kind| {
            let slots: Vec<Slot> = design
                .parts()
                .iter()
                .filter(|f| drive_kind(world.registry, &f.part) == Some(kind))
                .map(|f| f.slot)
                .filter(|s| !arrays.iter().any(|a| a.slots.contains(s)))
                .collect();
            (!slots.is_empty()).then_some(slots)
        })
        .collect()
}

/// How many drives of an array do its work: not a hot spare.
fn working(array: &ArraySetup) -> usize {
    let spared = array.hot_spare
        && array.slots.len() >= 3
        && array.raid.is_some_and(|r| r != RaidLevel::Raid0);
    array.slots.len() - usize::from(spared)
}

/// The levels an array has enough drives for, with none first.
fn possible(array: &ArraySetup) -> Vec<Option<RaidLevel>> {
    let enough = LEVELS.into_iter().filter(|&level| {
        let mut tried = array.clone();
        tried.raid = Some(level);
        working(&tried) >= fewest(level)
    });
    std::iter::once(None).chain(enough.map(Some)).collect()
}

/// A new array starts with a level that suits its size.
fn made_of(slots: Vec<Slot>) -> ArraySetup {
    let raid = match slots.len() {
        0 | 1 => None,
        2 => Some(RaidLevel::Raid1),
        3 => Some(RaidLevel::Raid5),
        _ => Some(RaidLevel::Raid6),
    };
    ArraySetup {
        raid,
        hot_spare: false,
        role: ArrayRole::Primary,
        slots,
    }
}

/// A level the drives no longer suffice for gives way to a mirror, or none.
fn settle(array: &mut ArraySetup) {
    if !possible(array).contains(&array.raid) {
        let mirror = Some(RaidLevel::Raid1);
        array.raid = mirror.filter(|_| array.slots.len() >= 2);
    }
}

/// The size of the smallest of some drives, and what kind they are.
fn drives_of(world: &World<'_>, design: &Design, slots: &[Slot]) -> (u64, Option<(Media, bool)>) {
    let parts = slots.iter().filter_map(|&s| design.part(s));
    let smallest = parts
        .clone()
        .filter_map(|p| world.registry.drive.get(p))
        .map(|d| u64::from(d.spec.item.capacity_gb))
        .min()
        .unwrap_or(0);
    let kind = parts
        .map(|p| drive_kind(world.registry, p))
        .next()
        .flatten();
    (smallest, kind)
}

fn media_name(strings: &Strings, kind: Option<(Media, bool)>) -> String {
    strings.get(match kind {
        Some((Media::Hdd, _)) => "ui.business.media.hdd",
        Some((Media::Ssd, true)) => "ui.business.media.nvme",
        _ => "ui.business.media.ssd",
    })
}

fn level_name(strings: &Strings, level: Option<RaidLevel>) -> String {
    level.map_or_else(
        || strings.get("ui.business.raid_none"),
        |l| strings.with("ui.arrays.raid_name", &business_words::raid_levels(&[l])),
    )
}

fn count_and_kind(strings: &Strings, count: usize, kind: Option<(Media, bool)>) -> String {
    format!("{count} x {}", media_name(strings, kind))
}

impl Hud {
    pub(super) fn arrays_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.arrays");
        let area = pass.window(Screen::Arrays.id(), &title, theme::TITLE_BROWN);
        let gear = self.arrays.gear;
        let found = match gear {
            Some(id) => world.game.plant().item(id).and_then(|g| match &g.kind {
                Kind::Server { design, .. } => Some((label(&self.strings, g), design.clone())),
                _ => None,
            }),
            None => self.servers.in_builder(),
        };
        let Some((name, design)) = found else {
            let text = self.strings.get("ui.arrays.nothing");
            super::wrapped_text(pass, area, &text);
            return;
        };
        let strings = &self.strings;
        // Changes that have since been made are changes no longer.
        if self.arrays.draft.as_ref() == Some(&design.arrays) {
            self.arrays.draft = None;
        }
        let mut arrays = self
            .arrays
            .draft
            .clone()
            .unwrap_or_else(|| design.arrays.clone());
        let before = arrays.clone();

        let mut top = Column::new(Rect::new(area.x, area.y, area.w, 36));
        top.text(pass, &name, theme::HEADING);
        top.text(pass, &strings.get("ui.arrays.help"), theme::TEXT_SOFT);

        let spare_drives = loose(world, &design, &arrays);
        let rows: Vec<Row> = (0..arrays.len())
            .map(Row::Array)
            .chain(spare_drives.iter().cloned().map(Row::Loose))
            .collect();
        let chosen = self.arrays.chosen.min(rows.len().saturating_sub(1));
        let list = Rect::new(area.x, area.y + 38, LIST_WIDTH, area.h - 38 - BUTTON - 3);
        let clicked = pass.list(
            LIST,
            list,
            TALL_ROW,
            rows.len(),
            Some(chosen),
            |pass, i, row, _| {
                let colors = row_colors(i == chosen);
                match &rows[i] {
                    Row::Array(n) => {
                        let array = &arrays[*n];
                        let (smallest, kind) = drives_of(world, &design, &array.slots);
                        let gb = match array.raid {
                            Some(level) => holds(level, working(array) as u64, smallest),
                            None => array
                                .slots
                                .iter()
                                .filter_map(|&s| design.part(s))
                                .filter_map(|p| world.registry.drive.get(p))
                                .map(|d| u64::from(d.spec.item.capacity_gb))
                                .sum(),
                        };
                        let top = format!(
                            "{}, {}",
                            count_and_kind(strings, array.slots.len(), kind),
                            level_name(strings, array.raid)
                        );
                        let role = strings.get(match array.role {
                            ArrayRole::Primary => "ui.arrays.primary",
                            ArrayRole::Backup => "ui.arrays.backup",
                        });
                        let size = business_words::gigabytes(gb);
                        tall_row(pass, row, colors, [&top, &size], &role);
                    }
                    Row::Loose(slots) => {
                        let (_, kind) = drives_of(world, &design, slots);
                        let top = count_and_kind(strings, slots.len(), kind);
                        let under = strings.get("ui.arrays.loose");
                        tall_row(pass, row, colors, [&top, ""], &under);
                    }
                }
            },
        );
        let mut chosen_next = clicked.unwrap_or(chosen);

        let x = list.right() + 6;
        let mut column = Column::new(Rect::new(x, list.y, area.right() - x, list.h));
        match rows.get(chosen) {
            None => column.text(pass, &strings.get("ui.arrays.no_drives"), theme::TEXT),
            Some(Row::Loose(slots)) => {
                column.text(pass, &strings.get("ui.arrays.loose_help"), theme::TEXT);
                column.gap();
                let room = arrays.len() < MAX_ARRAYS;
                let text = strings.get("ui.arrays.make");
                if column.button(pass, WidgetId("arrays.make", 0), &text, room, "") {
                    arrays.push(made_of(slots.clone()));
                    chosen_next = arrays.len() - 1;
                }
            }
            Some(&Row::Array(n)) => {
                let (_, kind) = drives_of(world, &design, &arrays[n].slots);
                // Another loose drive of its kind, if there is one.
                let more = spare_drives
                    .iter()
                    .find(|s| drives_of(world, &design, s).1 == kind)
                    .and_then(|s| s.first().copied());
                let array = &mut arrays[n];
                let count = array.slots.len().to_string();
                let y = column.y;
                let text = strings.with("ui.arrays.drives", &count);
                pass.text(x + 2, y + 4, &text, theme::TEXT);
                let right = column.area.right();
                let less = Rect::new(right - 38, y, 18, BUTTON);
                let id = WidgetId("arrays.fewer", 0);
                if action_button(pass, id, less, "-", array.slots.len() > 1, "") {
                    array.slots.pop();
                    settle(array);
                }
                let add = Rect::new(right - 18, y, 18, BUTTON);
                let id = WidgetId("arrays.more", 0);
                if action_button(pass, id, add, "+", more.is_some(), "")
                    && let Some(slot) = more
                {
                    array.slots.push(slot);
                    array.slots.sort();
                }
                column.y += BUTTON + 2;

                let levels = possible(array);
                let at = levels.iter().position(|&l| l == array.raid).unwrap_or(0);
                let text = strings.with("ui.arrays.raid", &level_name(strings, array.raid));
                let id = WidgetId("arrays.raid", 0);
                let tip = strings.get("ui.arrays.raid_tip");
                if column.button(pass, id, &text, levels.len() > 1, &tip) {
                    array.raid = levels[(at + 1) % levels.len()];
                }
                let backup = array.role == ArrayRole::Backup;
                let text = strings.get(if backup {
                    "ui.arrays.holds_backups"
                } else {
                    "ui.arrays.holds_data"
                });
                let tip = strings.get("ui.arrays.role_tip");
                if column.button(pass, WidgetId("arrays.role", 0), &text, true, &tip) {
                    array.role = if backup {
                        ArrayRole::Primary
                    } else {
                        ArrayRole::Backup
                    };
                }
                if array.raid.is_some_and(|r| r != RaidLevel::Raid0) && array.slots.len() >= 3 {
                    let text = strings.get("ui.business.hot_spare");
                    let id = WidgetId("arrays.spare", 0);
                    if column.toggle(pass, id, &text, array.hot_spare) {
                        array.hot_spare = !array.hot_spare;
                        settle(array);
                    }
                }
                let text = strings.get("ui.arrays.remove");
                let mut removed = false;
                if column.button(pass, WidgetId("arrays.remove", 0), &text, true, "") {
                    removed = true;
                }
                column.gap();
                let help = if backup {
                    "ui.arrays.backup_help"
                } else {
                    "ui.arrays.primary_help"
                };
                column.text(pass, &strings.get(help), theme::TEXT_SOFT);
                if removed {
                    arrays.remove(n);
                }
            }
        }

        // For a server in a pool, whether each level can be had there.
        if let Some(id) = gear {
            let system = world
                .game
                .business()
                .member(id)
                .and_then(|m| world.game.business().pool(m.pool))
                .map(|p| &p.system);
            if let Some(system) = system {
                let mut tried = design.clone();
                tried.arrays = arrays.clone();
                let groups = layout(world.registry, &tried, Some(system), None, false);
                let short = groups.iter().any(|g| {
                    g.chosen
                        .and_then(|n| arrays.get(n))
                        .is_some_and(|a| a.raid != g.level)
                });
                if short {
                    column.text(pass, &strings.get("ui.arrays.not_here"), theme::WARNING);
                }
            }
        }

        let y = area.bottom() - BUTTON;
        match gear {
            None => {
                let text = strings.get("ui.arrays.in_design");
                let text = pass.font().fit(&text, area.w - 4);
                pass.text(area.x + 2, y + 4, &text, theme::TEXT_SOFT);
                if arrays != before {
                    self.servers.set_arrays(arrays);
                }
            }
            Some(id) => {
                let changed = arrays != design.arrays;
                let command = Command::SetServerArrays {
                    gear: id,
                    arrays: arrays.clone(),
                };
                let error = changed.then(|| refusal(world, &command)).flatten();
                let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
                let apply = Rect::new(area.right() - 62, y, 62, BUTTON);
                let text = strings.get("ui.arrays.apply");
                let usable = changed && error.is_none();
                if action_button(
                    pass,
                    WidgetId("arrays.apply", 0),
                    apply,
                    &text,
                    usable,
                    &tip,
                ) {
                    actions.push(Action::Issue(command));
                }
                let revert = Rect::new(apply.x - 64, y, 62, BUTTON);
                let text = strings.get("ui.arrays.revert");
                let reverted = action_button(
                    pass,
                    WidgetId("arrays.revert", 0),
                    revert,
                    &text,
                    changed,
                    "",
                );
                let note = match error {
                    Some(error) => (strings.get(error.key()), theme::WARNING),
                    None => (strings.get("ui.arrays.on_server"), theme::TEXT_SOFT),
                };
                let width = revert.x - area.x - 6;
                let line = pass.font().fit(&note.0, width);
                pass.text(area.x + 2, y + 4, &line, note.1);
                self.arrays.draft = (changed && !reverted).then_some(arrays);
            }
        }
        self.arrays.chosen = chosen_next;
    }

    /// Turns requests to see a server's arrays into the window that shows
    /// them.
    pub(super) fn show_arrays(&mut self, actions: &mut [Action]) {
        for action in actions {
            if let Action::ShowArrays(gear) = *action {
                self.arrays.show(gear);
                *action = Action::Open(Screen::Arrays);
            }
        }
    }
}

/// The line used for arrays in the lists of a server's parts.
pub fn backup_space(strings: &Strings, used: u64, room: u64) -> String {
    fill(
        strings,
        "ui.arrays.backup_space",
        &[
            &business_words::gigabytes(used),
            &business_words::gigabytes(room),
        ],
    )
}
