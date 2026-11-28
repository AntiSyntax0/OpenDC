//! The save slots: saving, loading and throwing away.

use opendc_data::Report;
use opendc_sim::{MAX_NAME_CHARS, SaveError, SaveHeader, SavedMod};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::servers::words::fill;
use super::servers::{row_colors, tall_row};
use super::{Action, Hud, Screen};
use crate::catalog::money;
use crate::saves::{QUICKSAVE, Slot, file_name};
use crate::strings::Strings;

const SLOTS: WidgetId = WidgetId("saves.slots", 0);
const ROW: i32 = 24;
const LIST_WIDTH: i32 = 250;

#[derive(Debug, Default)]
pub struct SavesState {
    /// What is on disk, as the game last looked.
    pub slots: Vec<Slot>,
    /// The folder they are in, for the player to see.
    pub folder: String,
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

        let list = Rect::new(area.x, area.y, LIST_WIDTH, area.h);
        let slots = &state.slots;
        let selected = state
            .chosen
            .as_ref()
            .and_then(|file| slots.iter().position(|s| &s.file == file));
        let clicked = pass.list(
            SLOTS,
            list,
            ROW,
            slots.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let slot = &slots[i];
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
        if let Some(slot) = clicked.and_then(|i| slots.get(i)) {
            state.name = slot.name().to_owned();
            state.chosen = Some(slot.file.clone());
            state.armed = None;
            state.said = None;
        }

        let x = list.right() + 6;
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
        let keys = strings.with("ui.saves.keys", QUICKSAVE);
        column.text(pass, &keys, theme::TEXT_SOFT);
        column.gap();
        column.text(pass, &strings.get("ui.saves.folder"), theme::TEXT_SOFT);
        // Paths have no spaces to break at, so break anywhere.
        let mut line = String::new();
        for c in state.folder.chars() {
            line.push(c);
            if pass.font().width(&line) > column.area.w - 10 {
                column.text(pass, &line, theme::TEXT_SOFT);
                line.clear();
            }
        }
        if !line.is_empty() {
            column.text(pass, &line, theme::TEXT_SOFT);
        }
    }
}

impl Hud {
    /// What is in the save folder.
    pub fn show_saves(&mut self, slots: Vec<Slot>, folder: &std::path::Path) {
        self.saves.slots = slots;
        self.saves.folder = folder.display().to_string();
    }

    /// Notes how saving to a slot went, and returns what to say about it.
    pub fn saved(&mut self, name: &str, failure: Option<String>) -> (String, bool) {
        let (text, failed) = match failure {
            None => (self.strings.with("ui.saves.saved", name), false),
            Some(why) => (self.strings.with("ui.saves.not_saved", &why), true),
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
