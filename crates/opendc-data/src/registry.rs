//! The merged, typed content of all active mods.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Date, Id, Picture, defs, fnv1a64};

/// A named piece of content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry<T> {
    pub name: String,
    pub description: String,
    pub spec: T,
}

/// How a part is sold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    /// Whole currency units.
    pub price: i64,
    #[serde(default)]
    pub available_from: Option<Date>,
    #[serde(default)]
    pub available_until: Option<Date>,
    /// Reputation needed to buy it.
    #[serde(default)]
    pub reputation: u32,
    /// A project of the lab that has to be done before it can be bought.
    #[serde(default)]
    pub research: Option<Id>,
    /// Hours until a supplier can have it here.
    #[serde(default = "usual_lead")]
    pub lead_hours: u16,
    /// Sold second hand, refurbished.
    #[serde(default)]
    pub used: bool,
}

/// How long an ordinary part takes to arrive.
fn usual_lead() -> u16 {
    8
}

const LISTING_FIELDS: [&str; 7] = [
    "price",
    "available_from",
    "available_until",
    "reputation",
    "research",
    "lead_hours",
    "used",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Part<T> {
    pub listing: Listing,
    pub item: T,
}

fn take_text(table: &mut toml::Table, key: &str) -> Result<Option<String>, String> {
    match table.remove(key) {
        None => Ok(None),
        Some(toml::Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("'{key}' must be text")),
    }
}

fn typed<T: DeserializeOwned>(table: toml::Table) -> Result<T, String> {
    toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string().trim().to_owned())
}

/// Splits off the name and description that every kind has.
fn entry<T>(
    mut table: toml::Table,
    spec: impl FnOnce(toml::Table) -> Result<T, String>,
) -> Result<Entry<T>, String> {
    let name = take_text(&mut table, "name")?
        .filter(|n| !n.trim().is_empty())
        .ok_or("needs a 'name'")?;
    let description = take_text(&mut table, "description")?.unwrap_or_default();
    Ok(Entry {
        name,
        description,
        spec: spec(table)?,
    })
}

fn part<T: DeserializeOwned>(mut table: toml::Table) -> Result<Part<T>, String> {
    let mut listing = toml::Table::new();
    for key in LISTING_FIELDS {
        if let Some(value) = table.remove(key) {
            listing.insert(key.to_owned(), value);
        }
    }
    Ok(Part {
        listing: typed(listing)?,
        item: typed(table)?,
    })
}

/// A part for sale, described generically so it can be listed without knowing
/// its kind.
#[derive(Clone, Debug)]
pub struct PartInfo<'a> {
    pub id: &'a Id,
    pub name: &'a str,
    pub description: &'a str,
    pub listing: &'a Listing,
    /// The fields particular to this kind, by their names in data files.
    pub fields: toml::Table,
}

fn fields_of(spec: &impl Serialize) -> toml::Table {
    toml::Table::try_from(spec).expect("content is always serializable")
}

/// A rack blueprint file that a mod comes with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlueprintText {
    /// The mod's ID.
    pub mod_id: String,
    /// The file's name, without folder or extension.
    pub file: String,
    pub text: String,
}

macro_rules! registry {
    (
        plain { $($plain:ident: $plain_type:ident,)* }
        parts { $($part:ident: $part_type:ident,)* }
    ) => {
        #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
        pub struct Registry {
            $(pub $plain: BTreeMap<Id, Entry<defs::$plain_type>>,)*
            $(pub $part: BTreeMap<Id, Entry<Part<defs::$part_type>>>,)*
            /// Text by language code, then key.
            #[serde(skip)]
            pub lang: BTreeMap<String, BTreeMap<String, String>>,
            /// Decoded sprite sheets.
            #[serde(skip)]
            pub image: BTreeMap<Id, Picture>,
            #[serde(skip)]
            pub sprite: BTreeMap<Id, defs::Sprite>,
            /// The names of the loaded mods, by their IDs.
            #[serde(skip)]
            pub mods: BTreeMap<String, String>,
            /// The rack blueprints that mods come with, as their files have
            /// them. They are not part of what a save was played with.
            #[serde(skip)]
            pub blueprint_files: Vec<BlueprintText>,
            /// Only a matter of showing money, so not part of what a save
            /// was played with.
            #[serde(skip)]
            pub currency: BTreeMap<Id, Entry<defs::Currency>>,
        }

        impl Registry {
            /// The table names that data files may use to add content.
            pub const KINDS: &[&str] = &[
                "image", "sprite", "currency",
                $(stringify!($plain),)* $(stringify!($part),)*
            ];

            pub(crate) fn insert(
                &mut self,
                id: Id,
                table: toml::Table,
            ) -> Result<(), String> {
                match id.kind() {
                    $(stringify!($plain) => {
                        let value = entry(table, typed)?;
                        self.$plain.insert(id, value);
                    })*
                    $(stringify!($part) => {
                        let value = entry(table, part)?;
                        self.$part.insert(id, value);
                    })*
                    "sprite" => {
                        self.sprite.insert(id, typed(table)?);
                    }
                    "currency" => {
                        let value = entry(table, typed)?;
                        self.currency.insert(id, value);
                    }
                    other => return Err(format!("unknown kind of content '{other}'")),
                }
                Ok(())
            }

            /// The kinds of content that are sold.
            pub const PART_KINDS: &[&str] = &[$(stringify!($part),)*];

            /// The parts of one kind, in order of their IDs.
            pub fn parts(&self, kind: &str) -> Vec<PartInfo<'_>> {
                match kind {
                    $(stringify!($part) => self
                        .$part
                        .iter()
                        .map(|(id, entry)| PartInfo {
                            id,
                            name: &entry.name,
                            description: &entry.description,
                            listing: &entry.spec.listing,
                            fields: fields_of(&entry.spec.item),
                        })
                        .collect(),)*
                    _ => Vec::new(),
                }
            }

            /// How a part is sold, whatever kind it is.
            pub fn listing(&self, id: &Id) -> Option<&Listing> {
                None
                    $(.or_else(|| self.$part.get(id).map(|e| &e.spec.listing)))*
            }

            /// Whether there is any entry with this ID.
            pub fn has(&self, id: &Id) -> bool {
                self.name_of(id).is_some()
                    || self.sprite.contains_key(id)
                    || self.image.contains_key(id)
                    || self.currency.contains_key(id)
            }

            /// The display name of an entry.
            pub fn name_of(&self, id: &Id) -> Option<&str> {
                None
                    $(.or_else(|| self.$plain.get(id).map(|e| e.name.as_str())))*
                    $(.or_else(|| self.$part.get(id).map(|e| e.name.as_str())))*
            }

            /// A copy of the content for the interface to show, with each
            /// name and description in `language` where the language files
            /// have it (see [`Registry::text_key`]), then in English ones, and
            /// otherwise as the data has it. The decoded images, which only
            /// the art needs, are left out. The simulation keeps working with
            /// the content as it is, so that games are the same in every
            /// language.
            pub fn shown_in(&self, language: &str) -> Self {
                let tables: Vec<&BTreeMap<String, String>> = [language, "en"]
                    .iter()
                    .filter_map(|code| self.lang.get(*code))
                    .filter(|table| {
                        table
                            .range("data.".to_owned()..)
                            .next()
                            .is_some_and(|(key, _)| key.starts_with("data."))
                    })
                    .collect();
                let text = |id: &Id, field: &str| -> Option<String> {
                    let key = Self::text_key(id, field);
                    tables
                        .iter()
                        .find_map(|table| table.get(&key))
                        .filter(|text| !text.trim().is_empty())
                        .cloned()
                };
                Self {
                    $($plain: shown(&self.$plain, &text),)*
                    $($part: shown(&self.$part, &text),)*
                    currency: shown(&self.currency, &text),
                    lang: self.lang.clone(),
                    image: BTreeMap::new(),
                    sprite: self.sprite.clone(),
                    mods: self.mods.clone(),
                    blueprint_files: self.blueprint_files.clone(),
                }
            }

            /// Every entry with a name and description, by ID.
            pub fn texts(&self) -> Vec<(&Id, &str, &str)> {
                let mut all = Vec::new();
                $(all.extend(self.$plain.iter().map(|(id, e)| (id, e.name.as_str(), e.description.as_str())));)*
                $(all.extend(self.$part.iter().map(|(id, e)| (id, e.name.as_str(), e.description.as_str())));)*
                all.extend(self.currency.iter().map(|(id, e)| (id, e.name.as_str(), e.description.as_str())));
                all
            }

            /// Number of entries of each kind.
            pub fn counts(&self) -> Vec<(&'static str, usize)> {
                vec![
                    $((stringify!($plain), self.$plain.len()),)*
                    $((stringify!($part), self.$part.len()),)*
                    ("image", self.image.len()),
                    ("sprite", self.sprite.len()),
                    ("currency", self.currency.len()),
                ]
            }

            /// Number of purchasable parts.
            pub fn part_count(&self) -> usize {
                0 $(+ self.$part.len())*
            }
        }
    };
}

registry! {
    plain {
        socket: Socket,
        memory_type: MemoryType,
        form_factor: FormFactor,
        start: Start,
        flooring: Flooring,
        wall: Wall,
        tray: Tray,
        provider: Provider,
        utility_plan: UtilityPlan,
        site: Site,
        server_design: ServerDesign,
        region: Region,
        shelving: Shelving,
        os: Os,
        service_type: ServiceType,
        market: Market,
        addon: Addon,
        segment: Segment,
        ticket: Ticket,
        staff: Staff,
        plan_template: PlanTemplate,
        sla: Sla,
        contract: Contract,
        net_os: NetOs,
        research: Research,
        rival: Rival,
        loan: Loan,
        place: Place,
        landmass: Landmass,
        safeguard: Safeguard,
        policy: Policy,
    }
    parts {
        chassis: Chassis,
        motherboard: Motherboard,
        cpu: Cpu,
        memory: Memory,
        drive: Drive,
        controller: Controller,
        nic: Nic,
        accelerator: Accelerator,
        psu: Psu,
        cooler: Cooler,
        rack: Rack,
        switch: Switch,
        net_chassis: NetChassis,
        net_module: NetModule,
        pdu: Pdu,
        panel: Panel,
        breaker: Breaker,
        rack_shelf: RackShelf,
        power_unit: PowerUnit,
        cooling_unit: CoolingUnit,
        cable: Cable,
        transceiver: Transceiver,
    }
}

/// The entries of one kind, with the names and descriptions that `text` has
/// for them.
fn shown<T: Clone>(
    entries: &BTreeMap<Id, Entry<T>>,
    text: &impl Fn(&Id, &str) -> Option<String>,
) -> BTreeMap<Id, Entry<T>> {
    entries
        .iter()
        .map(|(id, entry)| {
            let mut entry = entry.clone();
            if let Some(name) = text(id, "name") {
                entry.name = name;
            }
            if let Some(description) = text(id, "description") {
                entry.description = description;
            }
            (id.clone(), entry)
        })
        .collect()
}

impl Registry {
    /// The language key that gives an entry's `name` or `description` in
    /// another language: `data.<mod>.<kind>.<name>.<field>`, so
    /// `data.base.chassis.q104.name` for `base:chassis/q104`.
    pub fn text_key(id: &Id, field: &str) -> String {
        format!(
            "data.{}.{}.{}.{field}",
            id.namespace(),
            id.kind(),
            id.name()
        )
    }

    /// Identifies this content, so saves and replays can tell whether they are
    /// being loaded with the same data. Art and language files do not count.
    pub fn fingerprint(&self) -> u64 {
        let bytes = postcard::to_stdvec(self).expect("content is always serializable");
        fnv1a64(&bytes)
    }

    /// The name of the mod that added an entry.
    pub fn mod_of<'a>(&'a self, id: &'a Id) -> &'a str {
        self.mods
            .get(id.namespace())
            .map_or(id.namespace(), String::as_str)
    }

    /// Text for `key` in `language`, falling back to English.
    pub fn text(&self, language: &str, key: &str) -> Option<&str> {
        [language, "en"]
            .iter()
            .find_map(|code| self.lang.get(*code)?.get(key))
            .map(String::as_str)
    }
}
