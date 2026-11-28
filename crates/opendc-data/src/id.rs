//! Namespaced content identifiers such as `base:cpu/m1400`.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

const MAX_PART: usize = 64;

/// Whether `text` can be used as a mod ID, kind or entry name.
pub(crate) fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_PART
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(String);

thread_local! {
    /// The IDs being read, while someone is collecting them.
    static SEEN: RefCell<Option<BTreeSet<Id>>> = const { RefCell::new(None) };
}

/// Runs something that deserializes, and returns every ID it read along the
/// way. This is how it is told what content a saved game uses.
pub fn collect_ids<T>(read: impl FnOnce() -> T) -> (T, BTreeSet<Id>) {
    let before = SEEN.replace(Some(BTreeSet::new()));
    let result = read();
    let seen = SEEN.replace(before).unwrap_or_default();
    (result, seen)
}

impl Id {
    pub(crate) fn from_parts(namespace: &str, kind: &str, name: &str) -> Result<Self, String> {
        format!("{namespace}:{kind}/{name}").parse()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn split(&self) -> (&str, &str, &str) {
        let (namespace, rest) = self.0.split_once(':').expect("validated on creation");
        let (kind, name) = rest.split_once('/').expect("validated on creation");
        (namespace, kind, name)
    }

    /// The mod that created the entry.
    pub fn namespace(&self) -> &str {
        self.split().0
    }

    pub fn kind(&self) -> &str {
        self.split().1
    }

    pub fn name(&self) -> &str {
        self.split().2
    }
}

impl FromStr for Id {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let parts = text
            .split_once(':')
            .and_then(|(ns, rest)| Some((ns, rest.split_once('/')?)));
        match parts {
            Some((ns, (kind, name))) if is_name(ns) && is_name(kind) && is_name(name) => {
                Ok(Self(text.to_owned()))
            }
            _ => Err(format!(
                "'{text}' is not an ID of the form mod:kind/name (lowercase letters, digits, _ and -)"
            )),
        }
    }
}

impl TryFrom<String> for Id {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let id: Self = text.parse()?;
        SEEN.with_borrow_mut(|seen| {
            if let Some(seen) = seen {
                seen.insert(id.clone());
            }
        });
        Ok(id)
    }
}

impl From<Id> for String {
    fn from(id: Id) -> String {
        id.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_into_parts() {
        let id: Id = "base:cpu/m-1400".parse().unwrap();
        assert_eq!(
            (id.namespace(), id.kind(), id.name()),
            ("base", "cpu", "m-1400")
        );
    }

    #[test]
    fn rejects_malformed_ids() {
        for bad in [
            "",
            "base",
            "base:cpu",
            "cpu/x",
            "Base:cpu/x",
            "a:b/c/d",
            "a:b/..",
            ":b/c",
        ] {
            assert!(bad.parse::<Id>().is_err(), "{bad}");
        }
    }
}
