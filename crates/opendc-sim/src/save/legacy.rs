//! Saves from before saves named their fields.
//!
//! Versions 2 and 3 wrote the state as postcard, which holds values and nothing
//! that says what they are. `layout-2.json` and `layout-3.json` describe what
//! those versions wrote, as recorded from their own code with the
//! `serde-reflection` crate. With them an old state is rewritten, value by
//! value, into the form saves have now. From there it is read like any other
//! save, with whatever it lacks taking its usual value, so these files never
//! need to change.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The deepest that values may sit inside one another.
const MOST_DEPTH: u32 = 64;

#[derive(Deserialize)]
struct Layout {
    root: Format,
    types: BTreeMap<String, Container>,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum Format {
    Unit,
    Bool,
    U8,
    U16,
    U32,
    U64,
    I32,
    I64,
    Str,
    TypeName(String),
    Option(Box<Format>),
    Seq(Box<Format>),
    Map {
        #[serde(rename = "KEY")]
        key: Box<Format>,
        #[serde(rename = "VALUE")]
        value: Box<Format>,
    },
    Tuple(Vec<Format>),
    TupleArray {
        #[serde(rename = "CONTENT")]
        content: Box<Format>,
        #[serde(rename = "SIZE")]
        size: u32,
    },
}

/// A field's name and what it holds.
type Field = BTreeMap<String, Format>;

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum Container {
    NewTypeStruct(Box<Format>),
    TupleStruct(Vec<Format>),
    Struct(Vec<Field>),
    /// By number, each variant under its name.
    Enum(BTreeMap<u32, BTreeMap<String, Variant>>),
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum Variant {
    Unit,
    NewType(Box<Format>),
    Tuple(Vec<Format>),
    Struct(Vec<Field>),
}

/// What is left of the old bytes, and what has been written of the new.
struct Turn<'a> {
    layout: &'a Layout,
    from: &'a [u8],
    to: Vec<u8>,
}

/// Fails on bytes that do not fit the layout.
type Done = Option<()>;

impl Turn<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&first, rest) = self.from.split_first()?;
        self.from = rest;
        Some(first)
    }

    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    /// How many things follow. None of them is empty, so there cannot be more
    /// of them than there are bytes.
    fn length(&mut self) -> Option<u32> {
        let length = self.varint()?;
        (length <= self.from.len() as u64).then_some(u32::try_from(length).ok()?)
    }

    fn text(&mut self) -> Done {
        let length = self.length()? as usize;
        let (text, rest) = self.from.split_at_checked(length)?;
        self.from = rest;
        let text = std::str::from_utf8(text).ok()?;
        rmp::encode::write_str(&mut self.to, text).ok()
    }

    fn array(&mut self, length: u32) -> Done {
        rmp::encode::write_array_len(&mut self.to, length).ok()?;
        Some(())
    }

    fn map(&mut self, length: u32) -> Done {
        rmp::encode::write_map_len(&mut self.to, length).ok()?;
        Some(())
    }

    fn name(&mut self, name: &str) -> Done {
        rmp::encode::write_str(&mut self.to, name).ok()
    }

    fn unsigned(&mut self, value: u64) -> Done {
        rmp::encode::write_uint(&mut self.to, value).ok()?;
        Some(())
    }

    fn tuple(&mut self, items: &[Format], depth: u32) -> Done {
        self.array(u32::try_from(items.len()).ok()?)?;
        items.iter().try_for_each(|f| self.value(f, depth))
    }

    fn fields(&mut self, fields: &[Field], depth: u32) -> Done {
        self.map(u32::try_from(fields.len()).ok()?)?;
        for (name, format) in fields.iter().flatten() {
            self.name(name)?;
            self.value(format, depth)?;
        }
        Some(())
    }

    fn value(&mut self, format: &Format, depth: u32) -> Done {
        let depth = depth.checked_sub(1)?;
        match format {
            Format::Unit => rmp::encode::write_nil(&mut self.to).ok(),
            Format::Bool => {
                let value = match self.byte()? {
                    0 => false,
                    1 => true,
                    _ => return None,
                };
                rmp::encode::write_bool(&mut self.to, value).ok()
            }
            Format::U8 => {
                let value = self.byte()?;
                self.unsigned(value.into())
            }
            Format::U16 | Format::U32 | Format::U64 => {
                let value = self.varint()?;
                self.unsigned(value)
            }
            Format::I32 | Format::I64 => {
                let zigzag = self.varint()?;
                let value = (zigzag >> 1) as i64 ^ -((zigzag & 1) as i64);
                rmp::encode::write_sint(&mut self.to, value).ok()?;
                Some(())
            }
            Format::Str => self.text(),
            Format::TypeName(name) => {
                let layout = self.layout;
                self.container(layout.types.get(name)?, depth)
            }
            Format::Option(inner) => match self.byte()? {
                0 => rmp::encode::write_nil(&mut self.to).ok(),
                1 => self.value(inner, depth),
                _ => None,
            },
            Format::Seq(inner) => {
                let length = self.length()?;
                self.array(length)?;
                (0..length).try_for_each(|_| self.value(inner, depth))
            }
            Format::Map { key, value } => {
                let length = self.length()?;
                self.map(length)?;
                (0..length).try_for_each(|_| {
                    self.value(key, depth)?;
                    self.value(value, depth)
                })
            }
            Format::Tuple(items) => self.tuple(items, depth),
            Format::TupleArray { content, size } => {
                self.array(*size)?;
                (0..*size).try_for_each(|_| self.value(content, depth))
            }
        }
    }

    fn container(&mut self, container: &Container, depth: u32) -> Done {
        match container {
            Container::NewTypeStruct(inner) => self.value(inner, depth),
            Container::TupleStruct(items) => self.tuple(items, depth),
            Container::Struct(fields) => self.fields(fields, depth),
            Container::Enum(variants) => {
                let number = u32::try_from(self.varint()?).ok()?;
                let (name, variant) = variants.get(&number)?.iter().next()?;
                if matches!(variant, Variant::Unit) {
                    return self.name(name);
                }
                self.map(1)?;
                self.name(name)?;
                match variant {
                    Variant::Unit => None,
                    Variant::NewType(inner) => self.value(inner, depth),
                    Variant::Tuple(items) => self.tuple(items, depth),
                    Variant::Struct(fields) => self.fields(fields, depth),
                }
            }
        }
    }
}

/// An old state in the form saves have now, if it fits its version's layout.
pub(super) fn upgrade(version: u16, state: &[u8]) -> Option<Vec<u8>> {
    let layout = match version {
        2 => include_str!("layout-2.json"),
        3 => include_str!("layout-3.json"),
        _ => return None,
    };
    let layout: Layout = serde_json::from_str(layout).expect("the layouts are part of the game");
    let mut turn = Turn {
        layout: &layout,
        from: state,
        to: Vec::new(),
    };
    turn.value(&layout.root, MOST_DEPTH)?;
    turn.from.is_empty().then_some(turn.to)
}
