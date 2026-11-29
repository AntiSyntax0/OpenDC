//! The save slots: saving, loading and throwing away.

use std::path::{Path, PathBuf};

use opendc_data::Report;
use opendc_sim::{MAX_NAME_CHARS, SaveError, SaveHeader, SavedMod};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::finder;
use super::servers::words::fill;
use super::servers::{action_button, row_colors, tall_row};
use super::{Action, Hud, Screen};
use crate::catalog::money;
use crate::saves::{Place, QUICKSAVE, Slot, file_name};
use crate::strings::Strings;

const SLOTS: WidgetId = WidgetId("saves.slots", 0);
const ROW: i32 = 24;
const LIST_WIDTH: i32 = 250;
/// Room for a row of buttons along the bottom.
const FOOT: i32 = 18;
const FOLDER_ROW: i32 = 13;

/// A look through the computer's folders.
#[derive(Debug)]
pub struct Browse {
    /// The folder being looked in. Empty for the list of drives.
    pub at: PathBuf,
    pub folders: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub struct SavesState {
    /// What is on disk, as the game last looked.
    pub slots: Vec<Slot>,
    /// The folder they are in, for the player to see.
    pub folder: String,
    /// The system has named the folder, so it cannot be changed here.
    pub fixed: bool,
    /// The player's own folder, while it cannot be found.
    pub missing: Option<String>,
    /// Set while a folder for saves is being chosen.
    pub browse: Option<Browse>,
    /// The name to save under.
    pub name: String,
    chosen: Option<String>,
    /// A button that has been clicked once and wants a second click.
    armed: Option<&'static str>,
    /// How the last thing asked for went, and whether it failed.
    pub said: Option<(String, bool)>,
    /// Of the mods and data now in play.
    pub content: u64,
    pub mods: Vec<SavedMod>,
}

impl SavesState {
    /// With the content now in play, and the mods it comes from.
    pub fn playing(content: u64, report: &Report) -> Self {
        let mods = report
            .loaded
            .iter()
            .map(|m| SavedMod {
                id: m.id.clone(),
                version: m.version.to_string(),
            })
            .collect();
        Self {
            content,
            mods,
            ..Self::default()
        }
    }
}

impl Hud {
    pub(super) fn saves_window(&mut self, pass: &mut Pass<'_>, actions: &mut Vec<Action>) {
        let strings = &self.strings;
        let title = strings.get("ui.window.saves");
        let area = pass.window(Screen::Saves.id(), &title, theme::TITLE_GREEN);
        let state = &mut self.saves;
        if state.browse.is_some() {
            folder_chooser(pass, strings, area, state, actions);
            return;
        }

        let list = Rect::new(area.x, area.y, LIST_WIDTH, area.h - FOOT);
        if cfg!(not(target_arch = "wasm32")) {
            let button = Rect::new(area.x, list.bottom() + 3, LIST_WIDTH, FOOT - 3);
            let label = strings.get("ui.saves.change_folder");
            let tip = strings.get(if state.fixed {
                "ui.saves.folder_fixed"
            } else {
                "ui.saves.change_folder.help"
            });
            let id = WidgetId("saves.change_folder", 0);
            if action_button(pass, id, button, &label, !state.fixed, &tip) {
                actions.push(Action::Browse(PathBuf::new()));
            }
        }
        let slots = &state.slots;
        let cards: Vec<finder::Card> = slots
            .iter()
            .map(|slot| finder::Card {
                name: slot.name().to_owned(),
                words: slot
                    .header
                    .as_ref()
                    .map_or_else(|_| String::new(), |h| h.company.clone()),
                ..finder::Card::default()
            })
            .collect();
        let bar = finder::Bar {
            filters: &[],
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "saves",
            "saves.find",
            list,
            &bar,
            &cards,
        );
        let (shown, column, list) = (found.shown, list, found.rest);
        if found.changed {
            pass.scroll_to_top(SLOTS);
        }
        let selected = state.chosen.as_ref().and_then(|file| {
            shown
                .iter()
                .position(|&i| slots.get(i).is_some_and(|s| &s.file == file))
        });
        let clicked = pass.list(
            SLOTS,
            list,
            ROW,
            shown.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let slot = &slots[shown[i]];
                let under = match &slot.header {
                    Ok(h) => fill(
                        strings,
                        "ui.saves.about",
                        &[&h.company, &h.date.to_string(), &money(h.cash)],
                    ),
                    Err(error) => error_text(strings, error),
                };
                let colors = row_colors(Some(i) == selected);
                let name = pass.font().fit(slot.name(), row.w - 8);
                let under = pass.font().fit(&under, row.w - 8);
                tall_row(pass, row, colors, [&name, ""], &under);
            },
        );
        if slots.is_empty() {
            let none = strings.get("ui.saves.none");
            pass.text(list.x + 4, list.y + 4, &none, theme::TEXT_SOFT);
        }
        if shown.is_empty() && !slots.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(slot) = clicked.and_then(|i| slots.get(shown[i])) {
            state.name = slot.name().to_owned();
            state.chosen = Some(slot.file.clone());
            state.armed = None;
            state.said = None;
        }

        let x = column.right() + 6;
        let mut column = Column::new(Rect::new(x, area.y, area.right() - x, area.h));
        column.text(pass, &strings.get("ui.saves.name"), theme::HEADING);
        let help = strings.get("ui.saves.name.help");
        let before = state.name.clone();
        column.field(pass, WidgetId("saves.name", 0), &mut state.name, &help);
        if state.name != before {
            state.armed = None;
            state.said = None;
        }
        debug_assert!(state.name.chars().count() <= MAX_NAME_CHARS);

        let file = file_name(&state.name);
        let named = !state.name.trim().is_empty();
        let taken = state
            .slots
            .iter()
            .any(|s| s.file.eq_ignore_ascii_case(&file));
        let label = strings.get(if state.armed == Some("save") {
            "ui.saves.overwrite"
        } else {
            "ui.saves.save"
        });
        if column.button(pass, WidgetId("saves.save", 0), &label, named, "") {
            if taken && state.armed != Some("save") {
                state.armed = Some("save");
            } else {
                state.armed = None;
                actions.push(Action::Save(state.name.trim().to_owned()));
            }
        }
        column.gap();

        let chosen = state
            .chosen
            .as_ref()
            .and_then(|file| state.slots.iter().find(|s| &s.file == file));
        let can_load = chosen.is_some_and(|s| s.header.is_ok());
        let label = strings.get("ui.saves.load");
        let tip = strings.get("ui.saves.load.help");
        if column.button(pass, WidgetId("saves.load", 0), &label, can_load, &tip)
            && let Some(slot) = chosen
        {
            state.armed = None;
            actions.push(Action::Load(slot.file.clone()));
        }
        let label = strings.get(if state.armed == Some("delete") {
            "ui.saves.really_delete"
        } else {
            "ui.saves.delete"
        });
        let there = chosen.map(|s| s.file.clone());
        if column.button(
            pass,
            WidgetId("saves.delete", 0),
            &label,
            there.is_some(),
            "",
        ) && let Some(file) = there
        {
            if state.armed == Some("delete") {
                state.armed = None;
                state.chosen = None;
                actions.push(Action::DeleteSave(file));
            } else {
                state.armed = Some("delete");
            }
        }
        column.gap();
        let changes = chosen
            .and_then(|s| s.header.as_ref().ok())
            .map(|header| differences(strings, header, state.content, &state.mods))
            .unwrap_or_default();
        if !changes.is_empty() {
            for change in changes {
                for line in pass.font().wrap(&change, column.area.w - 10) {
                    column.text(pass, &line, theme::WARNING);
                }
            }
            column.gap();
        }
        if let Some((text, failed)) = &state.said {
            let color = if *failed {
                theme::WARNING
            } else {
                theme::MONEY
            };
            column.text(pass, text, color);
            column.gap();
        }
        if let Some(missing) = &state.missing {
            let text = strings.with("ui.saves.folder_missing", missing);
            for line in broken(pass, &text, column.area.w - 10) {
                column.text(pass, &line, theme::WARNING);
            }
        } else {
            let keys = strings.with("ui.saves.keys", QUICKSAVE);
            column.text(pass, &keys, theme::TEXT_SOFT);
        }
        column.gap();
        column.text(pass, &strings.get("ui.saves.folder"), theme::TEXT_SOFT);
        for line in broken(pass, &state.folder, column.area.w - 10) {
            column.text(pass, &line, theme::TEXT_SOFT);
        }
    }
}

/// Text in lines no wider than `width`, broken between words where it can be.
/// A word on its own that is too wide, as a path is, breaks anywhere.
fn broken(pass: &Pass<'_>, text: &str, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for wrapped in pass.font().wrap(text, width) {
        let mut line = String::new();
        for c in wrapped.chars() {
            line.push(c);
            if pass.font().width(&line) > width {
                line.pop();
                lines.push(std::mem::take(&mut line));
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}

/// The window while a folder for saves is chosen.
fn folder_chooser(
    pass: &mut Pass<'_>,
    strings: &Strings,
    area: Rect,
    state: &mut SavesState,
    actions: &mut Vec<Action>,
) {
    let Some(browse) = &state.browse else {
        return;
    };
    let mut y = area.y;
    let title = strings.get("ui.saves.choose_folder");
    pass.text(area.x, y, &title, theme::HEADING);
    y += Font::LINE;
    for line in broken(pass, &strings.get("ui.saves.choose_folder.help"), area.w) {
        pass.text(area.x, y, &line, theme::TEXT_SOFT);
        y += Font::LINE;
    }
    y += 3;
    let here = if browse.at.as_os_str().is_empty() {
        strings.get("ui.saves.drives")
    } else {
        browse.at.display().to_string()
    };
    // The end of a long path says the most.
    let mut here: String = here;
    if pass.font().width(&here) > area.w {
        while !here.is_empty() && pass.font().width(&format!("...{here}")) > area.w {
            here.remove(0);
        }
        here = format!("...{here}");
    }
    pass.text(area.x, y, &here, theme::TEXT);
    y += Font::LINE + 2;

    let list = Rect::new(area.x, y, area.w, area.bottom() - FOOT - y);
    let folders = &browse.folders;
    // Each folder looked in has a list, and a place in it, of its own.
    let id = WidgetId("saves.folders", path_number(&browse.at));
    let clicked = pass.list(
        id,
        list,
        FOLDER_ROW,
        folders.len(),
        Some(usize::MAX),
        |pass, i, row, _| {
            let folder = &folders[i];
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            let name = pass.font().fit(&name.to_string_lossy(), row.w - 8);
            pass.text(row.x + 3, row.y + 2, &name, theme::TEXT);
        },
    );
    if folders.is_empty() {
        let none = strings.get("ui.saves.no_folders");
        pass.text(list.x + 4, list.y + 4, &none, theme::TEXT_SOFT);
    }
    if let Some(folder) = clicked.and_then(|i| folders.get(i)) {
        actions.push(Action::Browse(folder.clone()));
    }

    let at = browse.at.clone();
    let above = crate::saves::above(&at);
    let w = area.w / 4;
    let rect = |i: i32| Rect::new(area.x + w * i, list.bottom() + 3, w - 3, FOOT - 3);
    let up = strings.get("ui.saves.up");
    if pass.button(WidgetId("saves.up", 0), rect(0), &up, false, "")
        && let Some(above) = above
    {
        actions.push(Action::Browse(above));
    }
    let label = strings.get("ui.saves.use_folder");
    if pass.button(WidgetId("saves.use", 0), rect(1), &label, false, "")
        && !at.as_os_str().is_empty()
    {
        state.browse = None;
        actions.push(Action::SetSavesFolder(Some(at)));
        return;
    }
    let label = strings.get("ui.saves.usual_folder");
    if pass.button(WidgetId("saves.usual", 0), rect(2), &label, false, "") {
        state.browse = None;
        actions.push(Action::SetSavesFolder(None));
        return;
    }
    let label = strings.get("ui.saves.cancel");
    if pass.button(WidgetId("saves.cancel", 0), rect(3), &label, false, "") {
        state.browse = None;
    }
}

fn path_number(path: &Path) -> u32 {
    opendc_data::fnv1a64(path.to_string_lossy().as_bytes()) as u32
}

impl Hud {
    /// What is in the save folder.
    pub fn show_saves(&mut self, slots: Vec<Slot>, place: &Place) {
        self.saves.slots = slots;
        self.saves.folder = place.folder.display().to_string();
        self.saves.fixed = place.fixed;
        self.saves.missing = place.missing.as_ref().map(|p| p.display().to_string());
    }

    /// Shows a folder and those inside it, to choose among.
    pub fn browse(&mut self, at: PathBuf, folders: Vec<PathBuf>) {
        self.saves.browse = Some(Browse { at, folders });
    }

    pub fn browsing(&self) -> bool {
        self.saves.browse.is_some()
    }

    /// Leaves off choosing a folder.
    pub fn stop_browsing(&mut self) {
        self.saves.browse = None;
    }

    /// Notes how saving to a slot went, and returns what to say about it.
    pub fn saved(&mut self, name: &str, failure: Option<String>) -> (String, bool) {
        let (text, failed) = match failure {
            None => (self.strings.with("ui.saves.saved", name), false),
            Some(why) => (self.strings.with("ui.saves.not_saved", &why), true),
        };
        // Somewhere other than the player expects is worth saying.
        let (text, failed) = match &self.saves.missing {
            Some(_) if !failed => (self.strings.with("ui.saves.saved_elsewhere", name), true),
            _ => (text, failed),
        };
        self.announce(text, failed)
    }

    /// The mods now in play, to note in a save.
    pub fn mods_in_play(&self) -> Vec<SavedMod> {
        self.saves.mods.clone()
    }

    pub fn loaded(&mut self, name: &str, other_content: bool) -> (String, bool) {
        let key = if other_content {
            "ui.saves.loaded_changed"
        } else {
            "ui.saves.loaded"
        };
        let text = self.strings.with(key, name);
        self.announce(text, false)
    }

    pub fn load_failed(&mut self, error: Option<SaveError>, why: &str) -> (String, bool) {
        let why = error.map_or_else(|| why.to_owned(), |e| error_text(&self.strings, &e));
        let text = self.strings.with("ui.saves.not_loaded", &why);
        self.announce(text, true)
    }

    fn announce(&mut self, text: String, failed: bool) -> (String, bool) {
        self.saves.said = Some((text.clone(), failed));
        (text, failed)
    }
}

/// Why a save cannot be used.
pub fn error_text(strings: &Strings, error: &SaveError) -> String {
    let key = match error {
        SaveError::NotASave => "ui.saves.error.not_a_save",
        SaveError::OtherVersion => "ui.saves.error.other_version",
        SaveError::Damaged => "ui.saves.error.damaged",
        SaveError::MissingContent(ids) => {
            let mut named: Vec<&str> = ids.iter().take(3).map(|id| id.as_str()).collect();
            if ids.len() > named.len() {
                named.push("...");
            }
            return strings.with("ui.saves.error.missing_content", &named.join(", "));
        }
    };
    strings.get(key)
}

/// What to say of a save made with other mods or data: nothing if they are the
/// same. Old saves do not list their mods.
fn differences(
    strings: &Strings,
    save: &SaveHeader,
    content: u64,
    mods: &[SavedMod],
) -> Vec<String> {
    // A mod can differ in its scripts alone, which the content does not
    // show.
    let same_mods = save.mods.is_empty()
        || (save.mods.len() == mods.len() && save.mods.iter().all(|m| mods.contains(m)));
    if save.content == content && same_mods {
        return Vec::new();
    }
    let mut lines = vec![strings.get("ui.saves.changed")];
    if save.mods.is_empty() {
        return lines;
    }
    let find = |list: &[SavedMod], id: &str| list.iter().find(|m| m.id == id).cloned();
    for then in &save.mods {
        match find(mods, &then.id) {
            None => lines.push(strings.with("ui.saves.mod_gone", &then.id)),
            Some(now) if now.version != then.version => {
                lines.push(strings.with("ui.saves.mod_version", &then.id));
            }
            Some(_) => {}
        }
    }
    for now in mods {
        if find(&save.mods, &now.id).is_none() {
            lines.push(strings.with("ui.saves.mod_added", &now.id));
        }
    }
    lines
}
