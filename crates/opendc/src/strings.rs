//! Interface text from the mods' language files.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_sim::business::LEVEL_POINTS;

/// A place on the ladder of reputation, in words: a level, and any points
/// into it. `total` counts the points of every level.
pub fn standing(strings: &Strings, total: u32) -> String {
    let level = (total / LEVEL_POINTS + 1).to_string();
    match total % LEVEL_POINTS {
        0 => strings.with("ui.level", &level),
        points => strings
            .with("ui.level_points", &level)
            .replacen("{}", &points.to_string(), 1),
    }
}

#[derive(Default)]
pub struct Strings {
    text: BTreeMap<String, String>,
    /// Names from the data in this language, by their English names, for
    /// names the simulation wrote down as the data has them (in news).
    named: BTreeMap<String, String>,
    /// Keys that were asked for and not found, to catch gaps in tests.
    missing: RefCell<BTreeSet<String>>,
}

impl Strings {
    pub fn new(registry: &Registry, language: &str) -> Self {
        let mut text = BTreeMap::new();
        // English first, so it fills any gaps.
        for code in ["en", language] {
            if let Some(table) = registry.lang.get(code) {
                text.extend(table.clone());
            }
        }
        let named = registry
            .texts()
            .into_iter()
            .filter_map(|(id, name, _)| {
                let shown = text.get(&Registry::text_key(id, "name"))?;
                (shown != name && !shown.trim().is_empty())
                    .then(|| (name.to_owned(), shown.clone()))
            })
            .collect();
        Self {
            text,
            named,
            missing: RefCell::default(),
        }
    }

    /// A name that the simulation took from the data, as this language has
    /// it. Other text is given back as it is.
    pub fn data_name<'a>(&'a self, name: &'a str) -> &'a str {
        self.named.get(name).map_or(name, String::as_str)
    }

    fn find(&self, key: &str) -> Option<String> {
        let found = self.text.get(key).map(|text| self.links(text));
        if found.is_none() {
            self.missing.borrow_mut().insert(key.to_owned());
        }
        found
    }

    /// Text with each `[[term]]` made a link to that glossary entry, shown as
    /// the entry's title. `[[term|words]]` shows other words. A term with no
    /// entry is shown as plain words.
    fn links(&self, text: &str) -> String {
        if !text.contains("[[") {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("[[") {
            let Some(length) = rest[start + 2..].find("]]") else {
                break;
            };
            out.push_str(&rest[..start]);
            let inner = &rest[start + 2..start + 2 + length];
            let (id, words) = inner.split_once('|').unwrap_or((inner, ""));
            let id = id.trim();
            match self.text.get(&format!("glossary.{id}.title")) {
                Some(title) => {
                    let words = if words.is_empty() { title } else { words };
                    out.push_str(&opendc_ui::link(id, words));
                }
                None if words.is_empty() => out.push_str(&id.replace(['-', '_'], " ")),
                None => out.push_str(words),
            }
            rest = &rest[start + 4 + length..];
        }
        out.push_str(rest);
        out
    }

    /// The terms of the glossary: every `glossary.<term>.title` key, by term.
    pub fn glossary_terms(&self) -> Vec<String> {
        self.text
            .range("glossary.".to_owned()..)
            .take_while(|(key, _)| key.starts_with("glossary."))
            .filter_map(|(key, _)| key.strip_prefix("glossary.")?.strip_suffix(".title"))
            .map(str::to_owned)
            .collect()
    }

    /// The text for `key`, or the key itself so a gap is easy to see.
    pub fn get(&self, key: &str) -> String {
        self.find(key).unwrap_or_else(|| key.to_owned())
    }

    /// [`Strings::get`] with `{}` replaced by `value`.
    pub fn with(&self, key: &str, value: &str) -> String {
        self.get(key).replacen("{}", value, 1)
    }

    /// The label of a data field. A mod's own field names stay readable.
    pub fn field(&self, name: &str) -> String {
        self.find(&format!("ui.field.{name}"))
            .unwrap_or_else(|| name.replace('_', " "))
    }

    /// The text for one of a field's fixed choices.
    pub fn value(&self, value: &str) -> String {
        self.find(&format!("ui.value.{value}"))
            .unwrap_or_else(|| value.to_owned())
    }

    #[cfg(test)]
    pub fn take_missing(&self) -> Vec<String> {
        std::mem::take(&mut *self.missing.borrow_mut())
            .into_iter()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(pairs: &[(&str, &str)]) -> Strings {
        Strings {
            text: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            named: BTreeMap::new(),
            missing: RefCell::default(),
        }
    }

    #[test]
    fn glossary_markup_becomes_links_or_plain_words() {
        let strings = strings(&[
            ("glossary.ups.title", "UPS"),
            ("glossary.ups.body", "Batteries."),
            ("glossary.hot-spare.title", "Hot spare"),
            (
                "tip",
                "A [[ups]], [[ups|UPS units]], a [[hot-spare]] and [[no-such-term]] or [[nope|words]].",
            ),
            ("broken", "Left [[open"),
        ]);
        let tip = strings.get("tip");
        assert_eq!(
            opendc_ui::plain(&tip),
            "A UPS, UPS units, a Hot spare and no such term or words."
        );
        let links: Vec<_> = opendc_ui::pieces(&tip)
            .into_iter()
            .filter_map(|p| match p {
                opendc_ui::Piece::Link(id) => Some(id.to_owned()),
                _ => None,
            })
            .collect();
        assert_eq!(links, ["ups", "ups", "hot-spare"]);
        assert_eq!(strings.get("broken"), "Left [[open");
        assert_eq!(strings.glossary_terms(), ["hot-spare", "ups"]);
        assert!(strings.take_missing().is_empty());
    }
}
