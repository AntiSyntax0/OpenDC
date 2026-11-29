//! Orders mods and merges their data. A faulty mod is left out and reported; it
//! never stops the game, unless it is the base game itself.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::picture::PictureCache;
use crate::validate::validate;
use crate::{BASE_MOD, BlueprintText, Id, Manifest, ModSource, Registry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisabledMod {
    /// Mod ID, or where it came from if it has no readable ID.
    pub id: String,
    pub reason: String,
}

/// Two unrelated mods changed the same thing. The later one wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub target: Id,
    /// Dotted field path, or empty for the whole entry.
    pub field: String,
    pub overridden: String,
    pub winner: String,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Active mods in load order.
    pub loaded: Vec<Manifest>,
    pub disabled: Vec<DisabledMod>,
    pub conflicts: Vec<Conflict>,
}

/// The scripts of one mod that was loaded. This crate runs none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModScripts {
    pub mod_id: String,
    /// Paths within the mod and their text, in name order.
    pub files: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct LoadOutcome {
    pub registry: Registry,
    pub report: Report,
    /// In load order, for the mods that have any.
    pub scripts: Vec<ModScripts>,
}

#[derive(Debug)]
pub struct LoadError(pub String);

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadError {}

struct Candidate {
    manifest: Manifest,
    source: ModSource,
}

struct Failure {
    mod_id: String,
    reason: String,
}

/// Content before it is given types, so that other mods can patch it.
struct Raw {
    table: toml::Table,
    /// The last mod that added or changed this entry.
    last_writer: String,
}

#[derive(Default)]
struct Merge {
    entries: BTreeMap<Id, Raw>,
    removed: BTreeMap<Id, String>,
    /// For each entry, the fields changed by mods and who changed them.
    changes: BTreeMap<Id, Vec<(String, String)>>,
    conflicts: Vec<Conflict>,
    lang: BTreeMap<String, BTreeMap<String, String>>,
    blueprints: Vec<BlueprintText>,
}

/// Whether one dotted path contains the other.
fn overlaps(a: &str, b: &str) -> bool {
    let within = |outer: &str, inner: &str| {
        outer.is_empty()
            || inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    within(a, b) || within(b, a)
}

/// Merges `changes` into `base`. Tables merge; every other value replaces.
fn deep_merge(base: &mut toml::Table, changes: toml::Table, prefix: &str, paths: &mut Vec<String>) {
    for (key, value) in changes {
        let path = format!("{prefix}{key}");
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(old)), toml::Value::Table(new)) => {
                deep_merge(old, new, &format!("{path}."), paths);
            }
            (_, value) => {
                base.insert(key, value);
                paths.push(path);
            }
        }
    }
}

const OPERATIONS: [&str; 3] = ["replace", "patch", "remove"];

struct Operation {
    file: String,
    table: toml::Table,
}

/// Everything one mod's data files ask for.
#[derive(Default)]
struct ModData {
    /// Table name and entry, with the file it came from.
    adds: Vec<(String, Operation)>,
    operations: BTreeMap<&'static str, Vec<Operation>>,
}

fn parse_data(source: &ModSource) -> Result<ModData, String> {
    let mut data = ModData::default();
    for (file, text) in source.files.iter().filter(|(p, _)| p.starts_with("data/")) {
        let table: toml::Table = toml::from_str(text).map_err(|e| format!("{file}: {e}"))?;
        for (key, value) in table {
            let not_list = || format!("{file}: '{key}' must be written as [[{key}]]");
            let toml::Value::Array(items) = value else {
                return Err(not_list());
            };
            let operation = OPERATIONS.into_iter().find(|o| *o == key);
            if operation.is_none() && !Registry::KINDS.contains(&key.as_str()) {
                return Err(format!("{file}: unknown kind of content '{key}'"));
            }
            for item in items {
                let toml::Value::Table(table) = item else {
                    return Err(not_list());
                };
                let entry = Operation {
                    file: file.clone(),
                    table,
                };
                match operation {
                    Some(name) => data.operations.entry(name).or_default().push(entry),
                    None => data.adds.push((key.clone(), entry)),
                }
            }
        }
    }
    Ok(data)
}

impl Merge {
    fn record(&mut self, target: &Id, field: String, writer: &Candidate) {
        let writer_id = &writer.manifest.id;
        let history = self.changes.entry(target.clone()).or_default();
        for (old_field, old_writer) in history.iter() {
            // Overriding a mod you know about is intentional.
            let intended = old_writer == writer_id
                || writer.manifest.dependencies.contains_key(old_writer)
                || writer.manifest.load_after.contains(old_writer);
            if !intended && overlaps(old_field, &field) {
                let conflict = Conflict {
                    target: target.clone(),
                    field: if old_field.len() > field.len() {
                        old_field.clone()
                    } else {
                        field.clone()
                    },
                    overridden: old_writer.clone(),
                    winner: writer_id.clone(),
                };
                if !self.conflicts.contains(&conflict) {
                    self.conflicts.push(conflict);
                }
            }
        }
        history.push((field, writer_id.clone()));
    }

    fn add(&mut self, mod_id: &str, kind: &str, mut op: Operation) -> Result<(), String> {
        let name = match op.table.remove("id") {
            Some(toml::Value::String(name)) => name,
            _ => return Err(format!("{}: every [[{kind}]] needs a text 'id'", op.file)),
        };
        let id = Id::from_parts(mod_id, kind, &name).map_err(|_| {
            format!(
                "{}: '{name}' is not a valid entry name; write only the last part, in lowercase",
                op.file
            )
        })?;
        let raw = Raw {
            table: op.table,
            last_writer: mod_id.to_owned(),
        };
        if self.entries.insert(id.clone(), raw).is_some() {
            return Err(format!("{}: {id} is defined twice", op.file));
        }
        Ok(())
    }

    fn change(&mut self, mod_: &Candidate, kind: &str, mut op: Operation) -> Result<(), String> {
        let file = op.file.clone();
        let fail = |message: String| format!("{file}: [[{kind}]] {message}");
        let target: Id = match op.table.remove("target") {
            Some(toml::Value::String(text)) => text.parse().map_err(&fail)?,
            _ => return Err(fail("needs a 'target' ID".into())),
        };
        let optional = match op.table.remove("optional") {
            None => false,
            Some(toml::Value::Boolean(value)) => value,
            Some(_) => return Err(fail("'optional' must be true or false".into())),
        };
        let table_field = |table: &mut toml::Table, key: &str| match table.remove(key) {
            None => Ok(None),
            Some(toml::Value::Table(value)) => Ok(Some(value)),
            Some(_) => Err(fail(format!("'{key}' must be a table"))),
        };
        let (mut set, mut value, mut unset) = (None, None, Vec::new());
        match kind {
            "patch" => {
                set = table_field(&mut op.table, "set")?;
                if let Some(list) = op.table.remove("unset") {
                    unset = list
                        .try_into::<Vec<String>>()
                        .map_err(|_| fail("'unset' must be a list of field names".into()))?;
                }
                if set.is_none() && unset.is_empty() {
                    return Err(fail("needs 'set' or 'unset'".into()));
                }
            }
            "replace" => {
                value = Some(
                    table_field(&mut op.table, "value")?
                        .ok_or_else(|| fail("needs a 'value' table".into()))?,
                );
            }
            _ => {}
        }
        if let Some(extra) = op.table.keys().next() {
            return Err(fail(format!("does not understand '{extra}'")));
        }
        let Some(raw) = self.entries.get_mut(&target) else {
            return if optional {
                Ok(())
            } else {
                Err(fail(format!("targets {target}, which does not exist")))
            };
        };
        raw.last_writer = mod_.manifest.id.clone();
        let mut paths = Vec::new();
        match kind {
            "patch" => {
                if let Some(set) = set {
                    deep_merge(&mut raw.table, set, "", &mut paths);
                }
                for field in unset {
                    raw.table.remove(&field);
                    paths.push(field);
                }
            }
            "replace" => {
                raw.table = value.expect("checked above");
                paths.push(String::new());
            }
            _ => {
                self.entries.remove(&target);
                self.removed
                    .insert(target.clone(), mod_.manifest.id.clone());
                paths.push(String::new());
            }
        }
        for path in paths {
            self.record(&target, path, mod_);
        }
        Ok(())
    }

    fn apply(&mut self, mod_: &Candidate) -> Result<(), String> {
        let mut data = parse_data(&mod_.source)?;
        for (kind, op) in data.adds {
            self.add(&mod_.manifest.id, &kind, op)?;
        }
        // Fixed order, so file names do not change the meaning of a mod.
        for kind in OPERATIONS {
            for op in data.operations.remove(kind).unwrap_or_default() {
                self.change(mod_, kind, op)?;
            }
        }
        for (path, text) in mod_.source.blueprints() {
            let name = path.rsplit('/').next().unwrap_or(path);
            self.blueprints.push(BlueprintText {
                mod_id: mod_.manifest.id.clone(),
                file: name.trim_end_matches(".toml").to_owned(),
                text: text.clone(),
            });
        }
        for (file, text) in &mod_.source.files {
            let Some(code) = file
                .strip_prefix("lang/")
                .and_then(|f| f.strip_suffix(".toml"))
            else {
                continue;
            };
            let strings: BTreeMap<String, String> =
                toml::from_str(text).map_err(|e| format!("{file}: {e}"))?;
            self.lang
                .entry(code.to_owned())
                .or_default()
                .extend(strings);
        }
        Ok(())
    }
}

/// Merges and checks the given mods, or says which one is at fault.
fn build(
    order: &[&Candidate],
    pictures: &mut PictureCache,
) -> Result<(Registry, Vec<Conflict>), Vec<Failure>> {
    let mut merge = Merge::default();
    for mod_ in order {
        merge.apply(mod_).map_err(|reason| {
            vec![Failure {
                mod_id: mod_.manifest.id.clone(),
                reason,
            }]
        })?;
    }
    let mut registry = Registry {
        lang: merge.lang,
        blueprint_files: merge.blueprints,
        mods: order
            .iter()
            .map(|c| (c.manifest.id.clone(), c.manifest.name.clone()))
            .collect(),
        ..Registry::default()
    };
    let mut failures = Vec::new();
    let mut pixels = 0;
    for (id, raw) in &merge.entries {
        let added = if id.kind() == "image" {
            // The file belongs to the mod that last wrote the entry.
            let writer = order.iter().find(|c| c.manifest.id == raw.last_writer);
            let source = &writer.expect("writers are loaded mods").source;
            pictures
                .load(source, &raw.last_writer, &raw.table, &mut pixels)
                .map(|picture| {
                    registry.image.insert(id.clone(), picture);
                })
        } else {
            registry.insert(id.clone(), raw.table.clone())
        };
        if let Err(reason) = added {
            failures.push(Failure {
                mod_id: raw.last_writer.clone(),
                reason: format!("{id}: {reason}"),
            });
        }
    }
    if failures.is_empty() {
        for problem in validate(&registry) {
            // If a mod removed what is referred to, that removal is the fault.
            let culprit = problem
                .missing
                .as_ref()
                .and_then(|id| merge.removed.get(id))
                .unwrap_or_else(|| &merge.entries[&problem.entry].last_writer);
            failures.push(Failure {
                mod_id: culprit.clone(),
                reason: format!("{}: {}", problem.entry, problem.message),
            });
        }
    }
    if failures.is_empty() {
        Ok((registry, merge.conflicts))
    } else {
        Err(failures)
    }
}

/// Drops mods whose requirements are not met, then sorts the rest so that
/// dependencies come first and otherwise `preference` is kept.
fn resolve<'a>(
    candidates: &'a BTreeMap<String, Candidate>,
    preference: &[&str],
    excluded: &BTreeSet<String>,
    disabled: &mut Vec<DisabledMod>,
) -> Vec<&'a Candidate> {
    let mut active: BTreeSet<&str> = preference
        .iter()
        .copied()
        .filter(|id| !excluded.contains(*id))
        .collect();
    loop {
        let unmet = active.iter().find_map(|&id| {
            let dependencies = &candidates[id].manifest.dependencies;
            dependencies.iter().find_map(|(name, wanted)| {
                let reason = match candidates.get(name) {
                    _ if !active.contains(name.as_str()) => {
                        format!("requires mod '{name}', which is not active")
                    }
                    Some(found) if !wanted.matches(&found.manifest.version) => format!(
                        "requires '{name}' {wanted}, but version {} is present",
                        found.manifest.version
                    ),
                    _ => return None,
                };
                Some((id, reason))
            })
        });
        let Some((id, reason)) = unmet else { break };
        active.remove(id);
        disabled.push(DisabledMod {
            id: id.to_owned(),
            reason,
        });
    }

    let mut remaining: Vec<&str> = preference
        .iter()
        .copied()
        .filter(|id| active.contains(id))
        .collect();
    let mut order: Vec<&Candidate> = Vec::new();
    while !remaining.is_empty() {
        let waiting: BTreeSet<&str> = remaining.iter().copied().collect();
        let ready = remaining.iter().position(|id| {
            let manifest = &candidates[*id].manifest;
            manifest
                .dependencies
                .keys()
                .chain(&manifest.load_after)
                .all(|needed| !waiting.contains(needed.as_str()))
        });
        let Some(index) = ready else {
            disabled.extend(remaining.iter().map(|id| DisabledMod {
                id: (*id).to_owned(),
                reason: "is part of, or depends on, a load order cycle".into(),
            }));
            break;
        };
        order.push(&candidates[remaining.remove(index)]);
    }
    order
}

/// Loads mods. `enabled` lists the wanted mods in the preferred order; without
/// it, every mod is enabled, the base game first and the rest by ID. The base
/// game is always enabled.
pub fn load(sources: Vec<ModSource>, enabled: Option<&[String]>) -> Result<LoadOutcome, LoadError> {
    let mut disabled = Vec::new();
    let mut candidates: BTreeMap<String, Candidate> = BTreeMap::new();
    for source in sources {
        let manifest = source
            .files
            .get("mod.toml")
            .ok_or_else(|| "has no mod.toml".to_owned())
            .and_then(|text| Manifest::parse(text));
        match manifest {
            Ok(manifest) if candidates.contains_key(&manifest.id) => {
                disabled.push(DisabledMod {
                    id: source.origin.clone(),
                    reason: format!("another mod already uses the ID '{}'", manifest.id),
                });
            }
            Ok(manifest) => {
                candidates.insert(manifest.id.clone(), Candidate { manifest, source });
            }
            Err(reason) => disabled.push(DisabledMod {
                id: source.origin,
                reason,
            }),
        }
    }
    if !candidates.contains_key(BASE_MOD) {
        let details: Vec<_> = disabled
            .iter()
            .map(|d| format!("{}: {}", d.id, d.reason))
            .collect();
        return Err(LoadError(format!(
            "the base game mod was not found. {}",
            details.join("; ")
        )));
    }

    let mut preference: Vec<&str> = vec![BASE_MOD];
    match enabled {
        Some(list) => {
            for id in list {
                match candidates.get_key_value(id) {
                    Some((id, _)) if !preference.contains(&id.as_str()) => preference.push(id),
                    Some(_) => {}
                    None => disabled.push(DisabledMod {
                        id: id.clone(),
                        reason: "is enabled but not installed".into(),
                    }),
                }
            }
        }
        None => preference.extend(
            candidates
                .keys()
                .map(String::as_str)
                .filter(|id| *id != BASE_MOD),
        ),
    }

    let mut pictures = PictureCache::default();
    // Mods whose content turned out to be faulty.
    let mut faulty = BTreeSet::new();
    // Each failed attempt removes at least one mod, so this ends.
    loop {
        let mut reported = disabled.clone();
        let order = resolve(&candidates, &preference, &faulty, &mut reported);
        // The base game loads first, whatever other mods ask for.
        if order.first().is_none_or(|c| c.manifest.id != BASE_MOD) {
            return Err(LoadError(
                "the base game cannot load first; check its dependencies".into(),
            ));
        }
        match build(&order, &mut pictures) {
            Ok((registry, conflicts)) => {
                let loaded = order.iter().map(|c| c.manifest.clone()).collect();
                let scripts = order
                    .iter()
                    .map(|c| ModScripts {
                        mod_id: c.manifest.id.clone(),
                        files: c.source.scripts(),
                    })
                    .filter(|s| !s.files.is_empty())
                    .collect();
                let report = Report {
                    loaded,
                    disabled: reported,
                    conflicts,
                };
                return Ok(LoadOutcome {
                    registry,
                    report,
                    scripts,
                });
            }
            Err(failures) => {
                if let Some(base) = failures.iter().find(|f| f.mod_id == BASE_MOD) {
                    return Err(LoadError(format!(
                        "the base game is broken: {}",
                        base.reason
                    )));
                }
                // Only blame the first mod: later errors may be its doing.
                let first = failures.into_iter().next().expect("a failure has a reason");
                if !faulty.insert(first.mod_id.clone()) {
                    // Cannot happen, but looping forever would be worse.
                    return Err(LoadError(format!("cannot load mods: {}", first.reason)));
                }
                disabled.push(DisabledMod {
                    id: first.mod_id,
                    reason: first.reason,
                });
            }
        }
    }
}
