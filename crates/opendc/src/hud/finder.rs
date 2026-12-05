//! The search box, filter buttons and sort button above a long list.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use opendc_ui::{Pass, Rect, WidgetId, theme};

use crate::strings::Strings;

const ROW: i32 = 14;
/// The room each line of the bar takes, with the gap under it.
const STEP: i32 = ROW + 2;
const SORT_WIDTH: i32 = 82;
/// A filter button is no narrower than this.
const NARROWEST: i32 = 70;
const MOST_TYPED: usize = 40;

/// What is typed and picked above one list.
#[derive(Clone, Debug, Default)]
pub struct Find {
    pub search: String,
    /// The value picked for each filter, by the filter's name.
    picks: BTreeMap<String, String>,
    sort: usize,
}

/// The state of every list's bar, by the list's name.
pub type Finds = BTreeMap<String, Find>;

/// What one line of a list is found, filtered and sorted by.
#[derive(Clone, Debug, Default)]
pub struct Card {
    pub name: String,
    /// More that the search looks through.
    pub words: String,
    /// The values the line has under each filter, each with the place it
    /// takes among the others. A line may have several, or none.
    pub tags: Vec<Vec<(i64, String)>>,
    /// A number for each order that goes by one.
    pub keys: Vec<i64>,
}

/// One way to order a list.
#[derive(Clone, Debug)]
pub enum By {
    /// As the list came.
    Given,
    Name,
    /// The least of a card's key first.
    Low(usize),
    High(usize),
}

/// An order's name, from the key of it, and the order.
pub fn sort(strings: &Strings, key: &str, by: By) -> (String, By) {
    (strings.get(&format!("ui.find.sort.{key}")), by)
}

/// The names of filters, from the keys of them.
pub fn names(strings: &Strings, keys: &[&str]) -> Vec<String> {
    keys.iter()
        .map(|key| strings.get(&format!("ui.find.by.{key}")))
        .collect()
}

/// What stays chosen after the bar is used: the same line if it is still
/// shown, or else the first that is.
pub fn keep<T: PartialEq + Copy>(chosen: T, shown: impl IntoIterator<Item = T>) -> T {
    let mut shown = shown.into_iter().peekable();
    let first = shown.peek().copied().unwrap_or(chosen);
    if shown.any(|s| s == chosen) {
        chosen
    } else {
        first
    }
}

pub struct Bar<'a> {
    /// The names of the filters, as the player reads them.
    pub filters: &'a [String],
    /// The orders, each with its name. The first is the usual one.
    pub sorts: &'a [(String, By)],
}

/// The values a filter can be set to, in order.
fn values(cards: &[Card], filter: usize) -> Vec<&str> {
    let mut found: Vec<(i64, &str)> = cards
        .iter()
        .filter_map(|card| card.tags.get(filter))
        .flatten()
        .map(|(place, value)| (*place, value.as_str()))
        .collect();
    found.sort_unstable();
    let mut seen: Vec<&str> = Vec::new();
    for (_, value) in found {
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen
}

/// Whether every word typed is somewhere in the line.
fn matches(card: &Card, search: &str) -> bool {
    if search.trim().is_empty() {
        return true;
    }
    let mut text = format!("{} {}", card.name, card.words);
    for (_, value) in card.tags.iter().flatten() {
        text.push(' ');
        text.push_str(value);
    }
    let text = text.to_lowercase();
    search
        .to_lowercase()
        .split_whitespace()
        .all(|word| text.contains(word))
}

impl Find {
    /// Which lines are shown, and in what order, by their places in `cards`.
    pub fn shown(&self, bar: &Bar<'_>, cards: &[Card]) -> Vec<usize> {
        let mut shown: Vec<usize> = (0..cards.len())
            .filter(|&i| {
                let card = &cards[i];
                matches(card, &self.search)
                    && bar.filters.iter().enumerate().all(|(f, name)| {
                        self.picks.get(name).is_none_or(|picked| {
                            card.tags
                                .get(f)
                                .is_some_and(|tags| tags.iter().any(|(_, v)| v == picked))
                        })
                    })
            })
            .collect();
        let key = |i: usize, k: usize| cards[i].keys.get(k).copied().unwrap_or(0);
        match bar.sorts.get(self.sort).map(|(_, by)| by) {
            Some(By::Name) => shown.sort_by_cached_key(|&i| cards[i].name.to_lowercase()),
            Some(&By::Low(k)) => shown.sort_by_key(|&i| key(i, k)),
            Some(&By::High(k)) => shown.sort_by_key(|&i| Reverse(key(i, k))),
            Some(By::Given) | None => {}
        }
        shown
    }

    /// Drops picks that no line has any more.
    fn settle(&mut self, bar: &Bar<'_>, cards: &[Card]) {
        self.picks.retain(|name, picked| {
            let filter = bar.filters.iter().position(|f| f == name);
            filter.is_some_and(|f| values(cards, f).contains(&picked.as_str()))
        });
        if self.sort >= bar.sorts.len() {
            self.sort = 0;
        }
    }

    /// Moves a filter on: from everything to each value in turn, and back.
    pub fn step(&mut self, name: &str, values: &[&str]) {
        let next = match self.picks.get(name) {
            None => values.first(),
            Some(now) => values
                .iter()
                .position(|v| v == now)
                .and_then(|at| values.get(at + 1)),
        };
        match next {
            Some(value) => {
                self.picks.insert(name.to_owned(), (*value).to_owned());
            }
            None => {
                self.picks.remove(name);
            }
        }
    }

    fn narrowed(&self) -> bool {
        !self.search.is_empty() || !self.picks.is_empty()
    }
}

/// What a bar says about its list after a pass.
pub struct Found {
    /// The lines to show, by their places among the cards.
    pub shown: Vec<usize>,
    /// The room left for the list, under the bar.
    pub rest: Rect,
    /// Whether the player has just asked for something else.
    pub changed: bool,
}

/// Draws the bar at the top of `area`. `name` sets one list apart from the
/// others, and keeps what was typed and picked.
#[expect(clippy::too_many_arguments, reason = "every list passes all of them")]
pub fn find(
    pass: &mut Pass<'_>,
    strings: &Strings,
    finds: &mut Finds,
    name: &str,
    id: &'static str,
    area: Rect,
    bar: &Bar<'_>,
    cards: &[Card],
) -> Found {
    let state = finds.entry(name.to_owned()).or_default();
    state.settle(bar, cards);
    let before = (state.search.clone(), state.picks.clone(), state.sort);

    let sorting = bar.sorts.len() > 1;
    let clearing = state.narrowed();
    let mut right = area.right();
    if sorting {
        right -= SORT_WIDTH;
        let rect = Rect::new(right, area.y, SORT_WIDTH, ROW);
        let label = bar.sorts[state.sort].0.clone();
        let tip = strings.get("ui.find.sort_tip");
        if pass.button(WidgetId(id, 1), rect, &label, false, &tip) {
            state.sort = (state.sort + 1) % bar.sorts.len();
        }
        right -= 2;
    }
    if clearing {
        right -= ROW;
        let rect = Rect::new(right, area.y, ROW, ROW);
        let tip = strings.get("ui.find.clear_tip");
        if pass.button(WidgetId(id, 2), rect, "x", false, &tip) {
            state.search.clear();
            state.picks.clear();
        }
        right -= 2;
    }
    let field = Rect::new(area.x, area.y, right - area.x, ROW);
    let focused = pass.text_field(WidgetId(id, 0), field, &mut state.search, MOST_TYPED, "");
    if !focused && state.search.is_empty() {
        let hint = strings.get("ui.find.search");
        let hint = pass.font().fit(&hint, field.w - 8);
        pass.text(field.x + 4, field.y + 4, &hint, theme::TEXT_SOFT);
    }
    let mut y = area.y + STEP;

    // A filter with only one value has nothing to choose between.
    let useful: Vec<(usize, Vec<&str>)> = (0..bar.filters.len())
        .map(|f| (f, values(cards, f)))
        .filter(|(_, v)| v.len() > 1)
        .collect();
    if !useful.is_empty() {
        let most = ((area.w + 2) / (NARROWEST + 2)).max(1) as usize;
        let lines = useful.len().div_ceil(most);
        let across = useful.len().div_ceil(lines);
        for line in useful.chunks(across) {
            let width = (area.w + 2) / line.len() as i32;
            for (at, (f, values)) in line.iter().enumerate() {
                let filter = &bar.filters[*f];
                let rect = Rect::new(area.x + width * at as i32, y, width - 2, ROW);
                let picked = state.picks.get(filter);
                let label = picked.unwrap_or(filter).clone();
                let tip = strings.with("ui.find.filter_tip", filter);
                // Numbered by the filter, so that each keeps its own press.
                let widget = WidgetId(id, 3 + *f as u32);
                if pass.button(widget, rect, &label, picked.is_some(), &tip) {
                    state.step(filter, values);
                }
            }
            y += STEP;
        }
    }

    let changed = before != (state.search.clone(), state.picks.clone(), state.sort);
    let shown = state.shown(bar, cards);
    let rest = Rect::new(area.x, y, area.w, area.bottom() - y);
    Found {
        shown,
        rest,
        changed,
    }
}

/// Says that nothing matches, in a list that is empty because of its bar.
pub fn nothing(pass: &mut Pass<'_>, strings: &Strings, list: Rect) {
    let text = strings.get("ui.find.nothing");
    let text = pass.font().fit(&text, list.w - 8);
    pass.text(list.x + 4, list.y + 4, &text, theme::TEXT_SOFT);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, speed: &str, price: i64) -> Card {
        Card {
            name: name.to_owned(),
            words: String::new(),
            tags: vec![vec![(price, speed.to_owned())]],
            keys: vec![price],
        }
    }

    fn cards() -> Vec<Card> {
        vec![
            card("Tern 48G", "1 Gb/s", 690),
            card("Plover 24X", "10 Gb/s", 1450),
            card("Plover 8G", "1 Gb/s", 110),
        ]
    }

    #[test]
    fn searching_filtering_and_sorting() {
        let filters = vec!["Speed".to_owned()];
        let sorts = vec![
            ("As listed".to_owned(), By::Given),
            ("Cheapest".to_owned(), By::Low(0)),
            ("Most expensive".to_owned(), By::High(0)),
            ("Name".to_owned(), By::Name),
        ];
        let bar = Bar {
            filters: &filters,
            sorts: &sorts,
        };
        let cards = cards();
        let mut find = Find::default();
        assert_eq!(find.shown(&bar, &cards), [0, 1, 2]);
        find.sort = 1;
        assert_eq!(find.shown(&bar, &cards), [2, 0, 1]);
        find.sort = 2;
        assert_eq!(find.shown(&bar, &cards), [1, 0, 2]);
        find.sort = 3;
        assert_eq!(find.shown(&bar, &cards), [1, 2, 0]);
        // Every word has to be there, whatever its case.
        find.search = "PLOVER 8g".to_owned();
        assert_eq!(find.shown(&bar, &cards), [2]);
        // The values of a filter are searched too.
        find.search = "10 gb".to_owned();
        assert_eq!(find.shown(&bar, &cards), [1]);
        find.search.clear();
        let speeds = values(&cards, 0);
        assert_eq!(speeds, ["1 Gb/s", "10 Gb/s"]);
        find.step("Speed", &speeds);
        assert_eq!(find.shown(&bar, &cards), [2, 0]);
        find.step("Speed", &speeds);
        assert_eq!(find.shown(&bar, &cards), [1]);
        find.step("Speed", &speeds);
        assert!(!find.narrowed());
    }

    #[test]
    fn a_pick_that_is_gone_is_dropped() {
        let filters = vec!["Speed".to_owned()];
        let bar = Bar {
            filters: &filters,
            sorts: &[],
        };
        let mut find = Find::default();
        find.step("Speed", &["400 Gb/s"]);
        find.settle(&bar, &cards());
        assert!(!find.narrowed());
    }
}
