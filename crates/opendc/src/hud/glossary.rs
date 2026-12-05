//! The glossary: words of the trade, explained, with a box to search them.
//! Its entries are `glossary.<term>.title` and `glossary.<term>.body` in the
//! language files, so a mod can add more. Text elsewhere links to an entry by
//! writing `[[term]]`.

use opendc_ui::{Font, Pass, Rect, WidgetId, plain, theme};

use super::{Action, Hud, Screen};

const FIELD: WidgetId = WidgetId("glossary.find", 0);
const TERMS: WidgetId = WidgetId("glossary.terms", 0);
const ENTRY: WidgetId = WidgetId("glossary.entry", 0);
const LIST_WIDTH: i32 = 150;
const ROW: i32 = 12;

#[derive(Debug, Default)]
pub struct GlossaryState {
    /// The term on show.
    shown: Option<String>,
    /// What is typed in the search box.
    find: String,
    /// The term last scrolled to, so that a link is followed once.
    scrolled: Option<String>,
}

impl GlossaryState {
    /// Shows one entry, as a link asks.
    pub fn show(&mut self, term: &str) {
        self.shown = Some(term.to_owned());
        self.find.clear();
        self.scrolled = None;
    }

    /// The term on show.
    #[cfg(test)]
    pub fn shown(&self) -> Option<&str> {
        self.shown.as_deref()
    }
}

/// Whether an entry has every typed word in its title or text.
fn found(typed: &str, title: &str, body: &str) -> bool {
    let all = format!("{} {}", title.to_lowercase(), plain(body).to_lowercase());
    typed
        .to_lowercase()
        .split_whitespace()
        .all(|word| all.contains(word))
}

impl Hud {
    /// Opens the glossary at a term, when a link to it is clicked.
    pub(super) fn open_glossary(&mut self, term: &str, actions: &mut Vec<Action>) {
        self.glossary.show(term);
        actions.push(Action::Open(Screen::Glossary));
    }

    /// Every entry as term, title and text, by title.
    fn glossary_entries(&self) -> Vec<(String, String, String)> {
        let mut entries: Vec<_> = self
            .strings
            .glossary_terms()
            .into_iter()
            .map(|term| {
                let title = plain(&self.strings.get(&format!("glossary.{term}.title")));
                let body = self.strings.get(&format!("glossary.{term}.body"));
                (term, title, body)
            })
            .collect();
        entries.sort_by_key(|(_, title, _)| title.to_lowercase());
        entries
    }

    pub(super) fn glossary_window(&mut self, pass: &mut Pass<'_>) {
        let title = self.strings.get("ui.window.glossary");
        let area = pass.window(Screen::Glossary.id(), &title, theme::TITLE_GREEN);
        let entries = self.glossary_entries();
        let help = self.strings.get("ui.glossary.find");
        let field = Rect::new(area.x, area.y, LIST_WIDTH, 16);
        pass.text_field(FIELD, field, &mut self.glossary.find, 30, &help);
        if self.glossary.find.is_empty() {
            pass.text(field.x + 4, field.y + 4, &help, theme::TEXT_SOFT);
        }
        let shown: Vec<usize> = (0..entries.len())
            .filter(|&i| found(&self.glossary.find, &entries[i].1, &entries[i].2))
            .collect();
        let state = &mut self.glossary;
        if state.shown.is_none() {
            state.shown = entries.first().map(|(term, ..)| term.clone());
        }
        let at = shown
            .iter()
            .position(|&i| Some(&entries[i].0) == state.shown.as_ref());
        let list = Rect::new(area.x, area.y + 20, LIST_WIDTH, area.h - 20);
        // A link followed brings its term into sight.
        if state.scrolled != state.shown {
            state.scrolled.clone_from(&state.shown);
            if let Some(row) = at {
                pass.scroll_to(TERMS, row.saturating_sub(3));
            }
            pass.scroll_to_top(ENTRY);
        }
        let clicked = pass.list(
            TERMS,
            list,
            ROW,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let color = if Some(i) == at {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                let name = pass.font().fit(&entries[shown[i]].1, row.w - 6);
                pass.text(row.x + 3, row.y + 2, &name, color);
            },
        );
        if let Some(i) = clicked {
            state.shown = Some(entries[shown[i]].0.clone());
            state.scrolled.clone_from(&state.shown);
            pass.scroll_to_top(ENTRY);
        }
        if shown.is_empty() {
            let none = self.strings.get("ui.glossary.none");
            pass.text(list.x + 4, list.y + 4, &none, theme::TEXT_SOFT);
        }

        let pane = Rect::new(
            list.right() + 4,
            area.y,
            area.right() - list.right() - 4,
            area.h,
        );
        let Some((_, title, body)) = entries
            .iter()
            .find(|(term, ..)| Some(term) == state.shown.as_ref())
        else {
            return;
        };
        let mut rows = Vec::new();
        for line in pass.font().wrap(title, pane.w - 18) {
            rows.push((line, theme::HEADING));
        }
        rows.push((String::new(), theme::TEXT));
        for paragraph in body.split('\n') {
            for line in pass.font().wrap(paragraph, pane.w - 18) {
                rows.push((line, theme::TEXT));
            }
            rows.push((String::new(), theme::TEXT));
        }
        if let Some(term) = linked_area(pass, ENTRY, pane, &rows) {
            state.show(&term);
            state.scrolled = None;
        }
    }
}

/// Text of one color per row, in a scrolling area, whose links can be
/// clicked. Returns the term of the link clicked.
pub(super) fn linked_area(
    pass: &mut Pass<'_>,
    id: WidgetId,
    rect: Rect,
    rows: &[(String, opendc_render::Rgba)],
) -> Option<String> {
    let mut clicked = None;
    pass.list(id, rect, Font::LINE, rows.len(), None, |pass, i, row, _| {
        let (text, color) = &rows[i];
        let widget = WidgetId("link", i as u32);
        if let Some(term) = pass.linked_text(widget, row.x + 3, row.y + 2, text, *color) {
            clicked = Some(term);
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::found;

    #[test]
    fn every_word_typed_must_be_found() {
        assert!(found("", "PUE", "Power usage"));
        assert!(found("usage power", "PUE", "Power usage effectiveness"));
        assert!(found("pue", "PUE", ""));
        assert!(!found("pue cold", "PUE", "Power usage"));
    }
}
