//! The messages window: what the status bar said lately, kept so that it can
//! be read again.

use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::servers::{row_colors, tall_row};
use super::{Action, Hud, Info, Screen, World};

const LIST: WidgetId = WidgetId("log.list", 0);
/// The most messages kept.
const MOST: usize = 200;

#[derive(Debug, Default)]
pub struct LogState {
    /// Oldest first: the day it was said, the words, and whether it was bad.
    lines: Vec<(String, String, bool)>,
    /// The last words recorded, so a message shown for seconds counts once.
    last: Option<String>,
    /// Showing only the bad ones.
    only_bad: bool,
}

impl LogState {
    pub fn record(&mut self, day: String, text: String, bad: bool) {
        if self.last.as_ref() == Some(&text) {
            return;
        }
        self.last = Some(text.clone());
        self.lines.push((day, text, bad));
        if self.lines.len() > MOST {
            self.lines.remove(0);
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.last = None;
    }
}

impl Hud {
    /// The words for a short message, to say on the status bar.
    pub fn say(&self, key: &str) -> (String, bool) {
        (self.strings.get(key), false)
    }

    /// Writes down what the status bar is saying.
    pub(super) fn record_messages(&mut self, info: &Info, world: &World<'_>) {
        let day = world.real.date().to_string();
        if let Some(error) = info.refused {
            let text = self.strings.get(error.key());
            self.log.record(day, text, true);
        } else if let Some((text, failed)) = &info.notice {
            self.log.record(day, text.clone(), *failed);
        } else {
            // Nothing said now: the same words later are new again.
            self.log.last = None;
        }
    }

    pub(super) fn log_window(&mut self, pass: &mut Pass<'_>, actions: &mut Vec<Action>) {
        let _ = actions;
        let strings = &self.strings;
        let title = strings.get("ui.window.log");
        let area = pass.window(Screen::Log.id(), &title, theme::TITLE_BLUE);
        let state = &mut self.log;
        let bar = Rect::new(area.x, area.y, 120, 16);
        let label = strings.get(if state.only_bad {
            "ui.log.all"
        } else {
            "ui.log.only_bad"
        });
        if pass.button(WidgetId("log.filter", 0), bar, &label, state.only_bad, "") {
            state.only_bad = !state.only_bad;
        }
        let clear = Rect::new(area.x + 124, area.y, 80, 16);
        let label = strings.get("ui.log.clear");
        if pass.button(WidgetId("log.clear", 0), clear, &label, false, "") {
            state.clear();
        }
        let shown: Vec<&(String, String, bool)> = state
            .lines
            .iter()
            .rev()
            .filter(|(_, _, bad)| !state.only_bad || *bad)
            .collect();
        let list = Rect::new(area.x, area.y + 20, area.w, area.h - 20);
        if shown.is_empty() {
            pass.text(
                list.x + 4,
                list.y + 4,
                &strings.get("ui.log.empty"),
                theme::TEXT_SOFT,
            );
            return;
        }
        pass.list(LIST, list, 14, shown.len(), None, |pass, i, row, _| {
            let (day, text, bad) = shown[i];
            let words = pass.font().fit(text, row.w - 80);
            let colors = if *bad {
                [theme::WARNING; 2]
            } else {
                row_colors(false)
            };
            tall_row(pass, row, colors, [&words, day], "");
        });
    }
}
