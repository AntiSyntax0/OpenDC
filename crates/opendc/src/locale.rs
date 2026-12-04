//! How money and lengths are shown: in which currency, and in metric or
//! imperial units. It is only ever a matter of showing them. The simulation
//! counts money in one unit and lengths in meters and millimeters, so saves
//! are the same whatever a player picks.
//!
//! Currencies are content, with rates that are part of the game. They do not
//! follow the world's.

use std::cell::RefCell;

use opendc_data::{Id, Registry};
use opendc_sim::Money;

/// The currency the simulation counts in.
pub const BASE_CURRENCY: &str = "base:currency/usd";
/// Where lengths are still given in feet and inches.
const IMPERIAL_COUNTRIES: [&str; 3] = ["US", "LR", "MM"];

/// The languages the interface can be in, by the code of the language file
/// that holds its text, and the key of its name. A language with no file
/// shows English.
pub const LANGUAGES: [(&str, &str); 12] = [
    ("en", "english"),
    ("fr", "french"),
    ("it", "italian"),
    ("de", "german"),
    ("es", "spanish"),
    ("cn", "chinese"),
    ("jp", "japanese"),
    ("ko", "korean"),
    ("pt", "portuguese"),
    ("ru", "russian"),
    ("pl", "polish"),
    ("mx", "latin_spanish"),
];

/// Where Spanish is the Latin American kind.
const LATIN_AMERICA: [&str; 20] = [
    "MX", "AR", "BO", "CL", "CO", "CR", "CU", "DO", "EC", "GT", "HN", "NI", "PA", "PE", "PR", "PY",
    "SV", "UY", "VE", "419",
];

/// The language a locale name such as `de_DE.UTF-8` or `zh-Hans-CN` stands
/// for, as one of [`LANGUAGES`]. What is not one of them gives English.
pub fn language_of(locale: &str) -> &'static str {
    let name = locale.split(['.', '@']).next().unwrap_or("");
    let mut parts = name.split(['-', '_']);
    let language = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest: Vec<String> = parts.map(str::to_ascii_uppercase).collect();
    let region = rest.iter().find(|p| p.len() == 2 || p.as_str() == "419");
    match language.as_str() {
        // Only the simplified kind of Chinese is here.
        "zh" if rest
            .iter()
            .any(|p| p == "HANT" || p == "TW" || p == "HK" || p == "MO") =>
        {
            "en"
        }
        "zh" => "cn",
        "ja" => "jp",
        "es" if region.is_some_and(|r| LATIN_AMERICA.contains(&r.as_str())) => "mx",
        other => ["en", "fr", "it", "de", "es", "ko", "pt", "ru", "pl"]
            .into_iter()
            .find(|code| *code == other)
            .unwrap_or("en"),
    }
}

/// The language the computer is set to.
pub fn language_of_this_computer() -> &'static str {
    sys_locale::get_locale().map_or("en", |locale| language_of(&locale))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    Metric,
    Imperial,
}

impl Units {
    pub const ALL: [Self; 2] = [Self::Metric, Self::Imperial];

    pub fn name(self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Imperial => "imperial",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    symbol: String,
    /// Whether the symbol comes after the number.
    after: bool,
    /// What a thousand of the simulation's units are worth.
    per_thousand: u32,
    decimals: u8,
    pub units: Units,
}

impl Default for Format {
    fn default() -> Self {
        Self {
            symbol: "$".into(),
            after: false,
            per_thousand: 1000,
            decimals: 2,
            units: Units::Metric,
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Format> = RefCell::default();
}

/// Sets how everything is shown from now on.
pub fn show_as(format: Format) {
    CURRENT.with_borrow_mut(|current| *current = format);
}

fn current<T>(read: impl FnOnce(&Format) -> T) -> T {
    CURRENT.with_borrow(|format| read(format))
}

/// The currency and units for a player's choices. Where there is none, they
/// follow the country the computer is set to.
pub fn chosen(
    registry: &Registry,
    currency: Option<&str>,
    units: Option<Units>,
    country: &Countries,
) -> Format {
    let wanted = currency
        .and_then(|id| id.parse::<Id>().ok())
        .filter(|id| registry.currency.contains_key(id))
        .or_else(|| {
            let country = country.money.as_deref()?;
            let found = registry
                .currency
                .iter()
                .find(|(_, e)| e.spec.countries.iter().any(|c| c == country));
            found.map(|(id, _)| id.clone())
        })
        .or_else(|| BASE_CURRENCY.parse().ok());
    let mut format = Format::default();
    if let Some(entry) = wanted.and_then(|id| registry.currency.get(&id)) {
        let spec = &entry.spec;
        format.symbol.clone_from(&spec.symbol);
        format.after = spec.after;
        format.per_thousand = spec.per_thousand.max(1);
        format.decimals = spec.decimals;
    }
    format.units = units.unwrap_or_else(|| {
        let imperial = country
            .measures
            .as_deref()
            .is_some_and(|c| IMPERIAL_COUNTRIES.contains(&c));
        if imperial {
            Units::Imperial
        } else {
            Units::Metric
        }
    });
    format
}

/// The countries the computer is set to, as two letters. Money and measures
/// can be set apart on some systems.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Countries {
    pub money: Option<String>,
    pub measures: Option<String>,
}

impl Countries {
    pub fn of_this_computer() -> Self {
        let general = sys_locale::get_locale();
        let pick = |category: &str| {
            // Unix lets each kind of thing be set apart from the language.
            let set = ["LC_ALL", category]
                .iter()
                .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()));
            set.or_else(|| general.clone())
                .as_deref()
                .and_then(country_of)
        };
        Self {
            money: pick("LC_MONETARY"),
            measures: pick("LC_MEASUREMENT"),
        }
    }
}

/// The country in a name such as `de_DE.UTF-8`, `en-US` or `zh-Hans-CN`.
fn country_of(locale: &str) -> Option<String> {
    let name = locale.split(['.', '@']).next()?;
    name.split(['-', '_'])
        .skip(1)
        .find(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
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

impl Format {
    /// Hundredths of the shown currency for an amount of the simulation's.
    /// Where several would be typed in as the same amount, it is the
    /// roundest, so that a price comes back as it was typed.
    fn shown(&self, cents: u64) -> u128 {
        let rate = u128::from(self.per_thousand);
        let cents = u128::from(cents);
        let smallest: u128 = if self.decimals == 0 { 100 } else { 1 };
        if cents == 0 {
            return 0;
        }
        let low = ((2 * cents - 1) * rate).div_ceil(2000);
        let high = ((2 * cents + 1) * rate - 1) / 2000;
        let mut step: u128 = 10u128.pow(20);
        while step >= smallest {
            let first = low.div_ceil(step) * step;
            if first <= high {
                // Of several as round, the one nearest to the true value.
                let nearest = (cents * rate + 500 * step) / (1000 * step) * step;
                return nearest.clamp(first, high / step * step);
            }
            step /= 10;
        }
        (cents * rate + 500 * smallest) / (1000 * smallest) * smallest
    }

    fn with_symbol(&self, sign: &str, number: &str) -> String {
        if self.after {
            format!("{sign}{number} {}", self.symbol)
        } else {
            format!("{sign}{}{number}", self.symbol)
        }
    }

    fn money(&self, amount: Money) -> String {
        let sign = if amount.cents() < 0 { "-" } else { "" };
        let shown = self.shown(amount.cents().unsigned_abs());
        let whole = u64::try_from(shown / 100).unwrap_or(u64::MAX);
        let mut number = grouped(whole);
        if !shown.is_multiple_of(100) {
            number.push_str(&format!(".{:02}", shown % 100));
        }
        self.with_symbol(sign, &number)
    }

    /// A price too fine for cents, given in thousandths of the simulation's
    /// unit, such as `$0.14` or `$0.112`.
    fn fine_price(&self, mills: u32) -> String {
        let shown = (u64::from(mills) * u64::from(self.per_thousand) + 500) / 1000;
        let text = format!("{}.{:03}", grouped(shown / 1000), shown % 1000);
        let text = text.strip_suffix('0').unwrap_or(&text);
        self.with_symbol("", text)
    }

    /// What a player types for a price, in the shown currency.
    fn parse(&self, text: &str) -> Option<Money> {
        let text = text.trim();
        let symbol = self.symbol.trim();
        let text = text.strip_prefix(symbol).unwrap_or(text);
        let text = text.strip_suffix(symbol).unwrap_or(text).trim();
        let hundredths = parse_hundredths(text)?;
        let rate = i128::from(self.per_thousand);
        let cents = (i128::from(hundredths) * 1000 + rate / 2) / rate;
        i64::try_from(cents).ok().map(Money::from_cents)
    }

    /// A length given in meters.
    fn metres(&self, metres: u64) -> String {
        match self.units {
            Units::Metric => format!("{metres} m"),
            Units::Imperial => format!("{} ft", tenths(metres, 1_000_000, 3_048)),
        }
    }

    /// A length given in millimeters.
    fn millimetres(&self, mm: u64) -> String {
        match self.units {
            Units::Metric => format!("{mm} mm"),
            Units::Imperial => format!("{} in", tenths(mm, 1_000, 254)),
        }
    }
}

/// `value * times / over`, to one decimal that is left off when it is nought.
fn tenths(value: u64, times: u64, over: u64) -> String {
    let tenths = (u128::from(value) * u128::from(times) / u128::from(over) + 5) / 10;
    // The factors above give hundredths, rounded here to tenths.
    let (whole, part) = (tenths / 10, tenths % 10);
    if part == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{part}")
    }
}

/// `1200`, `1,200.50` or `9,99`, in hundredths. Nothing for what is not a
/// price.
fn parse_hundredths(text: &str) -> Option<i64> {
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
    units.checked_mul(100)?.checked_add(cents)
}

/// An amount in the currency of a country, if that is not the one on show.
pub fn money_in(registry: &Registry, country: &str, amount: Money) -> Option<String> {
    let there = Countries {
        money: Some(country.to_owned()),
        measures: None,
    };
    let format = chosen(registry, None, None, &there);
    let same = current(|c| c.symbol == format.symbol && c.per_thousand == format.per_thousand);
    (!same).then(|| format.money(amount))
}

/// An amount with thousands separators, such as `$40,000` or `-$1,234.50`.
pub fn money(amount: Money) -> String {
    current(|f| f.money(amount))
}

pub fn fine_price(mills: u32) -> String {
    current(|f| f.fine_price(mills))
}

pub fn parse_money(text: &str) -> Option<Money> {
    current(|f| f.parse(text))
}

/// Whether a character may be part of a typed price.
pub fn in_a_price(c: char) -> bool {
    c.is_ascii_digit() || ".,".contains(c) || current(|f| f.symbol.contains(c))
}

pub fn metres(metres: u64) -> String {
    current(|f| f.metres(metres))
}

pub fn millimetres(mm: u64) -> String {
    current(|f| f.millimetres(mm))
}

/// A temperature given in thousandths of a degree Celsius, to the degree.
pub fn temperature(milli: i32) -> String {
    let (milli, unit) = if imperial() {
        (i64::from(milli) * 9 / 5 + 32_000, "F")
    } else {
        (i64::from(milli), "C")
    };
    format!("{} °{unit}", (milli + 500).div_euclid(1000))
}

/// The same without the unit's letter, where room is short.
pub fn degrees(milli: i32) -> String {
    let full = temperature(milli);
    let number = full.split(' ').next().unwrap_or_default();
    format!("{number}°")
}

/// A difference between two temperatures, to the degree.
pub fn temperature_rise(milli: i32) -> String {
    let (milli, unit) = if imperial() {
        (i64::from(milli) * 9 / 5, "F")
    } else {
        (i64::from(milli), "C")
    };
    format!("{} °{unit}", (milli + 500).div_euclid(1000))
}

pub fn imperial() -> bool {
    current(|f| f.units == Units::Imperial)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Registry {
        crate::mods::load_bundled().unwrap().0.registry
    }

    fn format(code: &str) -> Format {
        let id = format!("base:currency/{code}");
        chosen(&registry(), Some(&id), None, &Countries::default())
    }

    #[test]
    fn every_currency_gives_back_what_was_typed() {
        let registry = registry();
        for id in registry.currency.keys() {
            let id = id.to_string();
            let format = chosen(&registry, Some(&id), None, &Countries::default());
            // A yen is worth less than a cent of the simulation's money, but
            // not every whole number of them can be had.
            for typed in [1, 5, 9, 10, 20, 100, 250, 1000, 12_000, 1_000_000] {
                let text = typed.to_string();
                let Some(money) = format.parse(&text) else {
                    panic!("{id} {text}");
                };
                if format.per_thousand > 100_000 && typed < 100 {
                    continue;
                }
                let shown = format.money(money);
                assert_eq!(format.parse(&shown), Some(money), "{id} {shown}");
                let grouped = format.with_symbol("", &grouped(typed));
                assert_eq!(shown, grouped, "{id}");
            }
        }
    }

    #[test]
    fn cents_come_back_too() {
        for code in ["usd", "eur", "gbp", "cad", "sek"] {
            let format = format(code);
            for typed in ["0.99", "9.99", "49.50", "1234.56"] {
                let money = format.parse(typed).unwrap();
                let shown = format.money(money);
                assert_eq!(format.parse(&shown), Some(money), "{code} {shown}");
                // What one cent of the simulation's money comes to is as
                // close as a price can be held.
                let shown: String = shown
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                let had = parse_hundredths(&shown).unwrap();
                let off = had.abs_diff(parse_hundredths(typed).unwrap());
                assert!(
                    off <= u64::from(format.per_thousand / 1000),
                    "{code} {typed} {shown}"
                );
            }
        }
        for (code, typed) in [
            ("usd", "9.99"),
            ("cad", "0.99"),
            ("cad", "49.50"),
            ("eur", "9.99"),
        ] {
            let format = format(code);
            let shown = format.money(format.parse(typed).unwrap());
            assert!(
                shown.ends_with(typed.trim_end_matches('0')) || shown.ends_with(typed),
                "{code} {shown}"
            );
        }
    }

    #[test]
    fn rates_and_symbols_are_applied() {
        let amount = Money::from_units(1000);
        assert_eq!(format("usd").money(amount), "$1,000");
        assert_eq!(format("eur").money(amount), "\u{20ac}900");
        assert_eq!(format("sek").money(amount), "10,500 kr");
        assert_eq!(format("jpy").money(Money::from_cents(-100)), "-\u{a5}150");
        assert_eq!(format("usd").fine_price(112), "$0.112");
        assert_eq!(format("usd").fine_price(1000), "$1.00");
        assert_eq!(format("eur").fine_price(140), "\u{20ac}0.126");
    }

    #[test]
    fn lengths_are_converted_only_when_imperial() {
        let mut format = Format::default();
        assert_eq!(format.metres(5), "5 m");
        assert_eq!(format.millimetres(158), "158 mm");
        format.units = Units::Imperial;
        assert_eq!(format.metres(1), "3.3 ft");
        assert_eq!(format.metres(100), "328.1 ft");
        assert_eq!(format.millimetres(127), "5 in");
        assert_eq!(format.millimetres(158), "6.2 in");
    }

    #[test]
    fn the_computers_country_picks_both() {
        let registry = registry();
        let at = |code: &str| Countries {
            money: Some(code.into()),
            measures: Some(code.into()),
        };
        let german = chosen(&registry, None, None, &at("DE"));
        assert_eq!(
            (german.symbol.as_str(), german.units),
            ("\u{20ac}", Units::Metric)
        );
        let american = chosen(&registry, None, None, &at("US"));
        assert_eq!(
            (american.symbol.as_str(), american.units),
            ("$", Units::Imperial)
        );
        let unknown = chosen(&registry, None, None, &at("ZZ"));
        assert_eq!(unknown, Format::default());
        // A choice outranks the computer, and a currency that has gone with
        // its mod does not.
        let chosen_one = chosen(&registry, Some("base:currency/gbp"), None, &at("DE"));
        assert_eq!(chosen_one.symbol, "\u{a3}");
        let gone = chosen(&registry, Some("old:currency/groat"), None, &at("DE"));
        assert_eq!(gone.symbol, "\u{20ac}");
    }

    #[test]
    fn locale_names_give_languages() {
        for (name, code) in [
            ("en_US.UTF-8", "en"),
            ("fr-CA", "fr"),
            ("de_DE@euro", "de"),
            ("zh-Hans-CN", "cn"),
            ("zh_TW", "en"),
            ("ja_JP", "jp"),
            ("es_ES", "es"),
            ("es-MX", "mx"),
            ("es", "es"),
            ("pt_BR", "pt"),
            ("sv_SE", "en"),
            ("", "en"),
        ] {
            assert_eq!(language_of(name), code, "{name}");
        }
    }

    #[test]
    fn countries_are_read_from_locale_names() {
        for (name, country) in [
            ("de_DE.UTF-8", Some("DE")),
            ("en-US", Some("US")),
            ("zh-Hans-CN", Some("CN")),
            ("sr_RS@latin", Some("RS")),
            ("C", None),
            ("POSIX", None),
            ("en", None),
        ] {
            assert_eq!(country_of(name).as_deref(), country, "{name}");
        }
    }
}
