//! The parts catalog's contents, turned into readable text.

use std::collections::BTreeMap;

use opendc_data::{Date, Id, PartInfo, Registry};
use opendc_sim::Money;
use toml::Value;

use crate::strings::Strings;

pub struct Category {
    pub label: String,
    /// Cheapest first.
    pub parts: Vec<Item>,
}

pub struct Item {
    pub name: String,
    pub price: String,
    pub description: String,
    /// Label and value pairs.
    pub details: Vec<(String, String)>,
}

/// Fields shown first, in this order. Others follow alphabetically.
const FIRST: &[&str] = &[
    "socket",
    "form_factor",
    "memory_type",
    "memory_types",
    "interface",
    "form",
    "media",
    "grade",
    "yearly_failure_bp",
    "mode",
    "capacity_gb",
    "memory_gb",
    "cores",
    "threads",
    "base_mhz",
    "boost_mhz",
    "speed_mt",
    "rack_units",
    "watts",
    "ports",
    "efficiency_20",
    "efficiency_50",
    "efficiency_100",
];

/// An amount with thousands separators, such as `$40,000` or `-$1,234.50`.
/// Choosing the currency comes with the settings.
pub fn money(amount: Money) -> String {
    let cents = amount.cents().unsigned_abs();
    let sign = if amount.cents() < 0 { "-" } else { "" };
    let mut out = format!("{sign}${}", grouped(cents / 100));
    if !cents.is_multiple_of(100) {
        out.push_str(&format!(".{:02}", cents % 100));
    }
    out
}

/// A price as a player types one: `1200`, `$1,200.50` or `9,99`. Nothing for
/// what is not a price, such as a fraction of a cent.
pub fn parse_money(text: &str) -> Option<Money> {
    let text = text.trim().trim_start_matches('$');
    // A lone comma with one or two digits after it stands for the point.
    let comma_is_point = !text.contains('.')
        && text.matches(',').count() == 1
        && text
            .split_once(',')
            .is_some_and(|(_, after)| after.len() <= 2);
    let (whole, part) = if comma_is_point {
        text.split_once(',')?
    } else {
        text.split_once('.').unwrap_or((text, ""))
    };
    let mut groups = whole.split(',');
    let first = groups.next()?;
    let mut digits = first.to_owned();
    for group in groups {
        // Commas only come between thousands.
        if group.len() != 3 || first.is_empty() || first.len() > 3 {
            return None;
        }
        digits.push_str(group);
    }
    let all_digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(&digits) || !all_digits(part) || part.len() > 2 {
        return None;
    }
    if digits.is_empty() && part.is_empty() {
        return None;
    }
    let units: i64 = if digits.is_empty() {
        0
    } else {
        digits.parse().ok()?
    };
    let cents: i64 = format!("{part:0<2}").parse().ok()?;
    Some(Money::from_cents(
        units.checked_mul(100)?.checked_add(cents)?,
    ))
}

fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `value / divisor` with up to two decimals, without trailing zeros.
fn scaled(value: i64, divisor: i64) -> String {
    let hundredths = (i128::from(value) * 100 + i128::from(divisor) / 2) / i128::from(divisor);
    let text = format!("{}.{:02}", hundredths / 100, hundredths % 100);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Megabits per second, in the larger unit where that reads better.
pub fn bandwidth(mbps: u64) -> String {
    quantity("mbps", i64::try_from(mbps).unwrap_or(i64::MAX))
}

/// A number in the unit its field name ends with.
pub fn quantity(field: &str, value: i64) -> String {
    let suffix = field.rsplit('_').next().unwrap_or_default();
    match suffix {
        "w" => format!("{value} W"),
        "mw" => format!("{} W", scaled(value, 1000)),
        "gb" if value >= 1000 => format!("{} TB", scaled(value, 1000)),
        "gb" => format!("{value} GB"),
        "tbw" => format!("{} TB", grouped(value.unsigned_abs())),
        // Hundredths of a percent.
        "bp" => format!("{}%", scaled(value, 100)),
        "mbps" if value >= 1000 => format!("{} Gb/s", scaled(value, 1000)),
        "mbps" => format!("{value} Mb/s"),
        "mbs" => format!("{} MB/s", grouped(value.unsigned_abs())),
        "mt" => format!("{value} MT/s"),
        "mhz" => format!("{} GHz", scaled(value, 1000)),
        "mm" => format!("{value} mm"),
        "m" => format!("{value} m"),
        "volts" => format!("{value} V"),
        "amps" => format!("{value} A"),
        _ if field == "lengths_m" || field == "metres" => format!("{value} m"),
        _ if field.starts_with("efficiency_") => format!("{}%", scaled(value, 10)),
        "iops" => grouped(value.unsigned_abs()),
        _ if field == "watts" => format!("{value} W"),
        _ => value.to_string(),
    }
}

/// One expansion slot or group of network ports.
fn group(table: &toml::Table, strings: &Strings) -> Option<String> {
    let number = |key: &str| table.get(key).and_then(Value::as_integer);
    if let Some(lanes) = number("lanes") {
        let mut text = format!("x{lanes} {} {}", strings.get("ui.gen"), number("gen")?);
        if let Some(cpus) = number("needs_cpus").filter(|&n| n > 1) {
            let note = strings.with("ui.needs_cpus", &cpus.to_string());
            text.push_str(&format!(" ({note})"));
        }
        return Some(text);
    }
    if let Some(metres) = number("metres") {
        let speed = quantity("speed_mbps", number("speed_mbps")?);
        let values = [speed.as_str(), &metres.to_string()];
        return Some(crate::hud::words::fill(strings, "ui.reach", &values));
    }
    let port = table.get("port")?.as_str()?;
    Some(format!(
        "{} \u{d7} {} {}",
        number("count")?,
        quantity("speed_mbps", number("speed_mbps")?),
        strings.value(port)
    ))
}

fn readable(field: &str, value: &Value, registry: &Registry, strings: &Strings) -> String {
    match value {
        // Paid by the metre, unlike other lengths.
        Value::Integer(n) if field == "price_per_m" => money(Money::from_units(*n)),
        Value::Integer(n) => quantity(field, *n),
        Value::Boolean(b) => strings.get(if *b { "ui.yes" } else { "ui.no" }),
        Value::String(text) => {
            let named = text
                .parse::<Id>()
                .ok()
                .and_then(|id| registry.name_of(&id).map(str::to_owned));
            named.unwrap_or_else(|| strings.value(text))
        }
        Value::Array(list) => {
            // Identical neighbors are counted instead of repeated.
            let mut grouped: Vec<(String, usize)> = Vec::new();
            for item in list {
                let text = readable(field, item, registry, strings);
                match grouped.last_mut() {
                    Some((last, count)) if *last == text => *count += 1,
                    _ => grouped.push((text, 1)),
                }
            }
            grouped
                .into_iter()
                .map(|(text, count)| {
                    if count > 1 {
                        format!("{count} \u{d7} {text}")
                    } else {
                        text
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        }
        Value::Table(table) => group(table, strings).unwrap_or_else(|| value.to_string()),
        other => other.to_string(),
    }
}

/// Every part's text, by its ID.
pub fn by_id(registry: &Registry, strings: &Strings) -> BTreeMap<Id, Item> {
    Registry::PART_KINDS
        .iter()
        .flat_map(|kind| registry.parts(kind))
        .map(|part| (part.id.clone(), item(part, registry, strings)))
        .collect()
}

fn item(part: PartInfo<'_>, registry: &Registry, strings: &Strings) -> Item {
    let price = money(Money::from_units(part.listing.price));
    let mut fields: Vec<(&String, &Value)> = part.fields.iter().collect();
    // Something there is none of is left out.
    // A board's layout and a rack's sprite are drawings, not figures to
    // read.
    fields.retain(|(name, _)| !matches!(name.as_str(), "layout" | "sprite"));
    fields.retain(|(_, value)| match value {
        Value::Integer(n) => *n != 0,
        Value::Array(list) => !list.is_empty(),
        _ => true,
    });
    fields.sort_by_key(|(name, _)| {
        let rank = FIRST.iter().position(|f| f == name);
        (rank.unwrap_or(FIRST.len()), name.as_str().to_owned())
    });
    let mut details: Vec<(String, String)> = fields
        .into_iter()
        .map(|(name, value)| {
            (
                strings.field(name),
                readable(name, value, registry, strings),
            )
        })
        .collect();
    let dates: [(&str, Option<Date>); 2] = [
        ("ui.available_from", part.listing.available_from),
        ("ui.available_until", part.listing.available_until),
    ];
    for (key, date) in dates {
        if let Some(date) = date {
            details.push((strings.get(key), date.to_string()));
        }
    }
    details.push((
        strings.get("ui.lead_time"),
        strings.with("ui.hours", &part.listing.lead_hours.to_string()),
    ));
    if part.listing.reputation > 0 {
        details.push((
            strings.get("ui.reputation"),
            part.listing.reputation.to_string(),
        ));
    }
    Item {
        name: part.name.to_owned(),
        price,
        description: part.description.to_owned(),
        details,
    }
}

pub fn build(registry: &Registry, strings: &Strings) -> Vec<Category> {
    Registry::PART_KINDS
        .iter()
        .map(|kind| {
            let mut parts = registry.parts(kind);
            parts.sort_by_key(|p| (p.listing.price, p.name.to_owned()));
            Category {
                label: strings.get(&format!("ui.kind.{kind}")),
                parts: parts
                    .into_iter()
                    .map(|p| item(p, registry, strings))
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_prices_are_read() {
        for (text, cents) in [
            ("0", 0),
            ("12", 1200),
            ("$12.5", 1250),
            ("12.", 1200),
            (".75", 75),
            ("9,99", 999),
            ("1,200", 120_000),
            ("$1,234,567.08", 123_456_708),
        ] {
            assert_eq!(parse_money(text), Some(Money::from_cents(cents)), "{text}");
        }
        for text in [
            "",
            "$",
            ".",
            "-5",
            "1.234",
            "1,23,456",
            "12,3456",
            "1.2.3",
            "ten",
            ",500",
            "99999999999999999999",
        ] {
            assert_eq!(parse_money(text), None, "{text}");
        }
    }
    use crate::mods;

    #[test]
    fn formats_money_and_units() {
        assert_eq!(money(Money::from_units(0)), "$0");
        assert_eq!(money(Money::from_units(40_000)), "$40,000");
        assert_eq!(money(Money::from_cents(-123_450)), "-$1,234.50");
        assert_eq!(quantity("capacity_gb", 7680), "7.68 TB");
        assert_eq!(quantity("capacity_gb", 64), "64 GB");
        assert_eq!(quantity("speed_mbps", 25_000), "25 Gb/s");
        assert_eq!(quantity("base_mhz", 3500), "3.5 GHz");
        assert_eq!(quantity("idle_mw", 4500), "4.5 W");
        assert_eq!(quantity("efficiency_50", 945), "94.5%");
    }

    /// Every base part must read as words, with every label and value named in
    /// the language file.
    #[test]
    fn the_whole_base_catalog_has_text() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let strings = Strings::new(&registry, "en");
        let categories = build(&registry, &strings);
        let count: usize = categories.iter().map(|c| c.parts.len()).sum();
        assert_eq!(count, registry.part_count());
        for category in &categories {
            assert!(!category.parts.is_empty());
            for item in &category.parts {
                for (label, value) in &item.details {
                    assert!(!value.contains(':'), "unresolved ID: {value}");
                    assert!(!value.contains('{'), "{value}");
                    assert!(!label.contains('_'), "{label}");
                }
            }
        }
        assert_eq!(strings.take_missing(), Vec::<String>::new());
    }
}
