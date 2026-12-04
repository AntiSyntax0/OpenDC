//! The notepad: notes kept with the game, and notes kept for every game.

use opendc_sim::style::{MAX_NOTE_CHARS, StyleChange};
use opendc_sim::{Command, MAX_NAME_CHARS};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::servers::{action_button, row_colors, tall_row};
use super::{Action, Hud, Info, Screen, World};

const LIST: WidgetId = WidgetId("notes.list", 0);
const ROW: i32 = 16;
const SIDE: i32 = 148;
const BUTTON: i32 = 16;
/// How many notes the player's settings keep for every game.
pub const MOST_GLOBAL: usize = 50;

/// What is open in the notepad, and what has been typed and not yet kept.
#[derive(Debug, Default)]
pub struct NotesState {
    /// Showing the notes kept for every game.
    global: bool,
    /// The note chosen: its number in the game, or its place among the global
    /// ones.
    chosen: Option<u32>,
    /// What is in the boxes, and which note it was read from.
    loaded: Option<(bool, u32)>,
    title: String,
    text: String,
    /// The boxes hold what has not been kept.
    dirty: bool,
    /// A note was just asked for: choose the newest one when it arrives.
    waiting: Option<usize>,
    armed: bool,
}

impl NotesState {
    /// Keeps what was typed, if anything.
    fn keep(&mut self, actions: &mut Vec<Action>, global: &[(String, String)]) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some((is_global, number)) = self.loaded else {
            return;
        };
        let (title, text) = (self.title.clone(), self.text.clone());
        if is_global {
            let mut all = global.to_vec();
            if let Some(note) = all.get_mut(number as usize) {
                *note = (title, text);
                actions.push(Action::SetNotes(all));
            }
        } else {
            actions.push(Action::Issue(Command::Style(StyleChange::Note {
                id: Some(number),
                title,
                text,
            })));
        }
    }
}

impl Hud {
    /// Keeps what was typed into a note if its window has been closed.
    pub(super) fn keep_notes(
        &mut self,
        open: bool,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        if !open {
            self.notes.keep(actions, &info.global_notes);
        }
    }

    pub(super) fn notes_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.notes");
        let area = pass.window(Screen::Notes.id(), &title, theme::TITLE_BROWN);
        let state = &mut self.notes;
        // The notes there are, as number, title and text.
        let game: Vec<(u32, String, String)> = world
            .game
            .style()
            .notes()
            .iter()
            .map(|n| (n.id, n.title.clone(), n.text.clone()))
            .collect();
        let global: Vec<(u32, String, String)> = info
            .global_notes
            .iter()
            .enumerate()
            .map(|(i, (t, x))| (i as u32, t.clone(), x.clone()))
            .collect();
        let shown = if state.global { &global } else { &game };

        // Which kind of notes.
        for (i, (is_global, key)) in [(false, "ui.notes.game"), (true, "ui.notes.global")]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(area.x + i as i32 * (SIDE / 2), area.y, SIDE / 2 - 2, BUTTON);
            let tip = strings.get(&format!("{key}.help"));
            let label = strings.get(key);
            let id = WidgetId("notes.kind", i as u32);
            if pass.button(id, rect, &label, state.global == is_global, &tip)
                && state.global != is_global
            {
                state.keep(actions, &info.global_notes);
                state.global = is_global;
                state.chosen = None;
                state.armed = false;
            }
        }
        // A note just asked for becomes the one open.
        if let Some(before) = state.waiting
            && shown.len() > before
        {
            state.waiting = None;
            state.chosen = shown.last().map(|n| n.0);
        }
        if state.chosen.is_none_or(|n| !shown.iter().any(|s| s.0 == n)) && state.waiting.is_none()
        {
            state.chosen = shown.first().map(|n| n.0);
        }
        if state.loaded != state.chosen.map(|n| (state.global, n))
            && let Some(note) = shown.iter().find(|n| Some(n.0) == state.chosen)
        {
            state.loaded = Some((state.global, note.0));
            state.title.clone_from(&note.1);
            state.text.clone_from(&note.2);
            state.dirty = false;
        }

        let list = Rect::new(
            area.x,
            area.y + BUTTON + 3,
            SIDE - 2,
            area.h - 2 * BUTTON - 8,
        );
        let selected = shown.iter().position(|n| Some(n.0) == state.chosen);
        let clicked = pass.list(
            LIST,
            list,
            ROW,
            shown.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let name = if shown[i].1.trim().is_empty() {
                    strings.get("ui.notes.untitled")
                } else {
                    shown[i].1.clone()
                };
                let name = pass.font().fit(&name, row.w - 8);
                tall_row(pass, row, row_colors(Some(i) == selected), [&name, ""], "");
            },
        );
        if let Some(i) = clicked {
            let number = shown[i].0;
            if state.chosen != Some(number) {
                state.keep(actions, &info.global_notes);
                state.chosen = Some(number);
                state.armed = false;
            }
        }
        if shown.is_empty() {
            let none = strings.get("ui.notes.none");
            pass.text(list.x + 4, list.y + 4, &none, theme::TEXT_SOFT);
        }

        // New and delete, under the list.
        let y = area.bottom() - BUTTON;
        let room = shown.len() < if state.global { MOST_GLOBAL } else { 100 };
        let new = Rect::new(area.x, y, SIDE / 2 - 2, BUTTON);
        let label = strings.get("ui.notes.new");
        if action_button(pass, WidgetId("notes.new", 0), new, &label, room, "") {
            state.keep(actions, &info.global_notes);
            state.waiting = Some(shown.len());
            let untitled = strings.get("ui.notes.untitled");
            if state.global {
                let mut all = info.global_notes.clone();
                all.push((untitled, String::new()));
                actions.push(Action::SetNotes(all));
            } else {
                actions.push(Action::Issue(Command::Style(StyleChange::Note {
                    id: None,
                    title: untitled,
                    text: String::new(),
                })));
            }
        }
        let delete = Rect::new(area.x + SIDE / 2, y, SIDE / 2 - 2, BUTTON);
        let label = strings.get(if state.armed {
            "ui.notes.sure"
        } else {
            "ui.notes.delete"
        });
        let has = state.chosen.is_some();
        if action_button(pass, WidgetId("notes.delete", 0), delete, &label, has, "") {
            if !state.armed {
                state.armed = true;
            } else if let Some(number) = state.chosen {
                state.armed = false;
                state.dirty = false;
                state.loaded = None;
                if state.global {
                    let mut all = info.global_notes.clone();
                    if (number as usize) < all.len() {
                        all.remove(number as usize);
                    }
                    actions.push(Action::SetNotes(all));
                } else {
                    actions.push(Action::Issue(Command::Style(StyleChange::DeleteNote {
                        id: number,
                    })));
                }
                state.chosen = None;
            }
        }

        // The note itself.
        let x = area.x + SIDE + 4;
        let width = area.right() - x;
        if state.loaded.is_none() {
            let none = strings.get("ui.notes.pick");
            pass.text(x, area.y + 4, &none, theme::TEXT_SOFT);
            return;
        }
        let before = (state.title.clone(), state.text.clone());
        let title_box = Rect::new(x, area.y, width, BUTTON);
        let help = strings.get("ui.notes.title.help");
        let a = pass.text_field(
            WidgetId("notes.title", 0),
            title_box,
            &mut state.title,
            MAX_NAME_CHARS,
            &help,
        );
        let body = Rect::new(x, area.y + BUTTON + 3, width, area.h - BUTTON - 3);
        let help = strings.get("ui.notes.text.help");
        let b = pass.text_area(
            WidgetId("notes.text", 0),
            body,
            &mut state.text,
            MAX_NOTE_CHARS,
            &help,
        );
        if (state.title.clone(), state.text.clone()) != before {
            state.dirty = true;
        }
        // Kept when the boxes are let go of.
        if !a && !b {
            state.keep(actions, &info.global_notes);
        }
    }
}
