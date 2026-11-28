//! The mods window: which mods are on and in what order, what their scripts
//! have said, and what happened when they were loaded.

use std::collections::VecDeque;

use opendc_data::{BASE_MOD, LoadOutcome};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::servers::{row_colors, tall_row};
use super::{Action, Hud, Line, Screen, text_area, wrapped};
use crate::mods::{Choice, Installed};
use crate::scripting::Said;
use crate::strings::Strings;

const LIST: WidgetId = WidgetId("mods.list", 0);
const REPORT: WidgetId = WidgetId("mods.report", 0);
const MESSAGES: WidgetId = WidgetId("mods.messages", 0);
const ROW: i32 = 24;
const LIST_WIDTH: i32 = 220;
const BUTTON: i32 = 16;
/// Messages kept for reading again.
const MOST_MESSAGES: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Installed,
    Messages,
    Report,
}

#[derive(Default)]
pub struct ModsState {
    pub tab: Tab,
    installed: Vec<Installed>,
    choice: Choice,
    /// The mods that were wanted when the game started, in order.
    at_start: Vec<String>,
    /// Where the player's own mods go.
    folder: String,
    chosen: Option<String>,
    /// What scripts have said, newest last, and whether it is of a failure.
    messages: VecDeque<(String, bool)>,
}

impl ModsState {
    /// The mods that are on, in the order they are asked to load.
    fn wanted(&self) -> Vec<String> {
        let ids = self.installed.iter().map(|m| m.id.as_str());
        let mut wanted = self.choice.arrange(ids);
        wanted.retain(|id| self.choice.is_on(id));
        wanted
    }

    /// Whether the game would load other mods, or in another order, if it
    /// were started now.
    pub fn needs_restart(&self) -> bool {
        self.wanted() != self.at_start
    }
}

impl Hud {
    /// What there is to choose from, as the game starts.
    pub fn offer_mods(&mut self, installed: Vec<Installed>, choice: Choice, folder: String) {
        let state = &mut self.mods;
        (state.installed, state.choice, state.folder) = (installed, choice, folder);
        state.at_start = state.wanted();
    }

    /// Notes what a script said, and returns what to show on the status bar,
    /// with whether it is of a failure.
    pub fn script_said(&mut self, said: Said) -> (String, bool) {
        let (from, text, failed) = match said {
            Said::Message { from, text } => (from, text, false),
            Said::Failed { from, why } => {
                (from, self.strings.with("ui.mods.script_failed", &why), true)
            }
        };
        let name = self.mods.installed.iter().find(|m| m.id == from);
        let name = name.map_or(from, |m| m.name.clone());
        let text = format!("{name}: {text}");
        if self.mods.messages.len() >= MOST_MESSAGES {
            self.mods.messages.pop_front();
        }
        self.mods.messages.push_back((text.clone(), failed));
        (text, failed)
    }

    pub(super) fn mods_window(&mut self, pass: &mut Pass<'_>, actions: &mut Vec<Action>) {
        let title = self.strings.get("ui.window.mods");
        let area = pass.window(Screen::Mods.id(), &title, theme::TITLE_GREEN);
        // The demo has only the base game, so there is nothing to choose.
        let tabs: &[(Tab, &str)] = if self.demo {
            &[(Tab::Report, "ui.mods.tab.report")]
        } else {
            &[
                (Tab::Installed, "ui.mods.tab.installed"),
                (Tab::Messages, "ui.mods.tab.messages"),
                (Tab::Report, "ui.mods.tab.report"),
            ]
        };
        if self.demo {
            self.mods.tab = Tab::Report;
        }
        for (i, (tab, key)) in tabs.iter().enumerate() {
            let rect = Rect::new(area.x + i as i32 * 91, area.y, 89, BUTTON);
            let label = self.strings.get(key);
            let id = WidgetId("mods.tab", i as u32);
            if pass.button(id, rect, &label, self.mods.tab == *tab, "") {
                self.mods.tab = *tab;
            }
        }
        let below = Rect::new(area.x, area.y + BUTTON + 3, area.w, area.h - BUTTON - 3);
        match self.mods.tab {
            Tab::Installed => self.installed_tab(pass, below, actions),
            Tab::Messages => self.messages_tab(pass, below),
            Tab::Report => {
                let mut rows = Vec::new();
                for line in &self.mod_report {
                    let (text, color) = match line {
                        Line::Heading(text) => (text.as_str(), theme::HEADING),
                        Line::Text(text) => (text.as_str(), theme::TEXT),
                        Line::Problem(text) => (text.as_str(), theme::WARNING),
                        Line::Gap => ("", theme::TEXT),
                    };
                    wrapped(pass, below, text, color, &mut rows);
                }
                text_area(pass, REPORT, below, &rows);
            }
        }
    }

    fn messages_tab(&self, pass: &mut Pass<'_>, area: Rect) {
        let mut rows = Vec::new();
        for (text, failed) in self.mods.messages.iter().rev() {
            let color = if *failed { theme::WARNING } else { theme::TEXT };
            wrapped(pass, area, text, color, &mut rows);
        }
        if rows.is_empty() {
            let none = self.strings.get("ui.mods.no_messages");
            wrapped(pass, area, &none, theme::TEXT_SOFT, &mut rows);
        }
        text_area(pass, MESSAGES, area, &rows);
    }

    fn installed_tab(&mut self, pass: &mut Pass<'_>, area: Rect, actions: &mut Vec<Action>) {
        let strings: &Strings = &self.strings;
        let state = &self.mods;
        let ids = state.installed.iter().map(|m| m.id.as_str());
        let order = state.choice.arrange(ids);
        let entries: Vec<&Installed> = order
            .iter()
            .filter_map(|id| state.installed.iter().find(|m| m.id == *id))
            .collect();
        let selected = state
            .chosen
            .as_ref()
            .and_then(|id| entries.iter().position(|m| m.id == *id));
        let list = Rect::new(area.x, area.y, LIST_WIDTH, area.h);
        // The first is shown until another is picked.
        let selected = Some(selected.unwrap_or(0));
        let clicked = pass.list(
            LIST,
            list,
            ROW,
            entries.len(),
            selected,
            |pass, i, row, picked| {
                let entry = entries[i];
                let on = state.choice.is_on(&entry.id);
                let mark = strings.get(if on { "ui.on" } else { "ui.off" });
                let under = format!("{}  {}", entry.id, entry.version);
                let mut colors = row_colors(picked);
                if !on && !picked {
                    colors[0] = theme::TEXT_SOFT;
                }
                tall_row(pass, row, colors, [&entry.name, &mark], &under);
            },
        );
        let chosen = clicked.or(selected).unwrap_or(0);
        let Some(entry) = entries.get(chosen).map(|m| (*m).clone()) else {
            return;
        };

        let right = Rect::new(
            list.right() + 6,
            area.y,
            area.right() - list.right() - 6,
            area.h,
        );
        let base = entry.id == BASE_MOD;
        let on = state.choice.is_on(&entry.id);
        let mut choice = state.choice.clone();
        let mut changed = false;
        let y = right.y;
        let half = right.w / 2;
        if !base {
            let label = strings.get(if on {
                "ui.mods.turn_off"
            } else {
                "ui.mods.turn_on"
            });
            let rect = Rect::new(right.x, y, half - 2, BUTTON);
            if pass.button(WidgetId("mods.on", 0), rect, &label, false, "") {
                choice.set(&entry.id, !on);
                changed = true;
            }
            // The base game stays first.
            let help = strings.get("ui.mods.order_help");
            for (i, (key, to)) in [
                ("ui.mods.earlier", chosen.checked_sub(1)),
                ("ui.mods.later", chosen.checked_add(1)),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = Rect::new(
                    right.x + half + i as i32 * (half / 2),
                    y,
                    half / 2 - 2,
                    BUTTON,
                );
                let label = strings.get(key);
                let id = WidgetId("mods.move", i as u32);
                let to = to.filter(|&to| to >= 1 && to < order.len());
                if pass.button(id, rect, &label, false, &help)
                    && let Some(to) = to
                {
                    let mut moved = order.clone();
                    moved.swap(chosen, to);
                    choice.order = moved;
                    changed = true;
                }
            }
        }

        let restart = state.needs_restart();
        let bottom = if restart { BUTTON + 3 } else { 0 };
        let mut column = Column::new(Rect::new(
            right.x,
            y + BUTTON + 4,
            right.w,
            right.h - BUTTON - 4 - bottom,
        ));
        column.text(pass, &entry.name, theme::HEADING);
        if base {
            column.text(pass, &strings.get("ui.mods.base"), theme::TEXT_SOFT);
        }
        if !entry.authors.is_empty() {
            let by = strings.with("ui.mods.by", &entry.authors);
            column.text(pass, &by, theme::TEXT_SOFT);
        }
        column.text(pass, &entry.description, theme::TEXT);
        column.gap();
        let folder = strings.with("ui.mods.folder", &state.folder);
        column.text(pass, &folder, theme::TEXT_SOFT);
        if restart {
            column.gap();
            column.text(pass, &strings.get("ui.mods.restart_needed"), theme::HEADING);
            let rect = Rect::new(right.x, right.bottom() - BUTTON, right.w, BUTTON);
            let label = strings.get("ui.mods.restart");
            let help = strings.get("ui.mods.restart_help");
            if pass.button(WidgetId("mods.restart", 0), rect, &label, false, &help) {
                actions.push(Action::RestartGame);
            }
        }

        if clicked.is_some() || changed {
            // So the same mod stays picked out when it moves.
            self.mods.chosen = Some(entry.id);
        }
        if changed {
            self.mods.choice = choice.clone();
            actions.push(Action::SetMods(choice));
        }
    }
}

/// What happened when the mods were loaded.
pub(super) fn report(outcome: &LoadOutcome, unreadable: &[String], strings: &Strings) -> Vec<Line> {
    let report = &outcome.report;
    let mut lines = Vec::new();
    if !unreadable.is_empty() || !report.disabled.is_empty() {
        lines.push(Line::Heading(strings.get("ui.mods.not_loaded")));
        lines.extend(unreadable.iter().map(|e| Line::Problem(e.clone())));
        for disabled in &report.disabled {
            lines.push(Line::Problem(format!(
                "{}: {}",
                disabled.id, disabled.reason
            )));
        }
        lines.push(Line::Gap);
    }
    lines.push(Line::Heading(strings.get("ui.mods.loaded")));
    for m in &report.loaded {
        lines.push(Line::Text(format!("{}  {}  ({})", m.name, m.version, m.id)));
    }
    lines.push(Line::Gap);
    lines.push(Line::Heading(strings.get("ui.mods.conflicts")));
    if report.conflicts.is_empty() {
        lines.push(Line::Text(strings.get("ui.none")));
    }
    for c in &report.conflicts {
        let field = if c.field.is_empty() {
            strings.get("ui.mods.whole_entry")
        } else {
            c.field.clone()
        };
        lines.push(Line::Text(format!(
            "{}, {field}: {} > {}",
            c.target, c.winner, c.overridden
        )));
    }
    lines.push(Line::Gap);
    lines.push(Line::Text(strings.with(
        "ui.mods.fingerprint",
        &format!("{:016x}", outcome.registry.fingerprint()),
    )));
    lines
}
