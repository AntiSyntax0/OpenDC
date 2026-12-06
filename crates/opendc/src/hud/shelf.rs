//! How each part for sale is found, filtered and sorted.

use opendc_data::defs::{DriveForm, DriveInterface, Media};
use opendc_data::{Id, Registry};
use opendc_render::Rgba;
use opendc_ui::{Pass, Rect};
use toml::Value;

use super::finder::{self, By, Card};
use crate::catalog::quantity;
use crate::strings::Strings;

/// Which card key holds what.
const PRICE: usize = 0;
const FIGURE: usize = 1;
const WAIT: usize = 2;

/// Kinds whose names do not begin with a maker.
const UNBRANDED: [&str; 3] = ["breaker", "cable", "power_unit"];

/// The filters of a kind of part, by the keys of their names.
fn filters_of(kind: &str) -> &'static [&'static str] {
    match kind {
        "chassis" => &["height", "bays"],
        "motherboard" => &["socket", "board"],
        "cpu" => &["socket", "cores"],
        "memory" => &["memory", "capacity"],
        "drive" => &["connection", "grade", "size"],
        "controller" => &["mode"],
        "nic" => &["speed", "port"],
        "accelerator" => &["slots"],
        "psu" => &["supply"],
        "cooler" => &["socket"],
        "rack" => &["height", "sides"],
        "rack_shelf" => &["height"],
        "switch" => &["device", "speed", "port", "ports"],
        "net_module" => &["module"],
        "pdu" => &["strip", "amps", "mains"],
        "panel" => &["amps", "mains"],
        "breaker" => &["amps", "poles", "mains"],
        "power_unit" => &["role", "mains"],
        "cable" => &["medium"],
        "transceiver" => &["speed", "fiber"],
        "cooling_unit" => &["role", "mains"],
        _ => &[],
    }
}

/// What the biggest-first order of a kind is called.
fn figure_of(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "chassis" => "bays",
        "motherboard" => "memory_slots",
        "cpu" => "compute",
        "memory" | "drive" => "capacity",
        "controller" => "drive_ports",
        "nic" | "switch" => "bandwidth",
        "accelerator" => "ai",
        "psu" => "watts",
        "cooler" => "cooling",
        "rack" | "rack_shelf" => "height",
        "pdu" => "outlets",
        "panel" | "breaker" => "amps",
        "power_unit" => "rating",
        "transceiver" => "bandwidth",
        "cooling_unit" => "cooling",
        _ => return None,
    })
}

/// The room a padlock takes on a line, with the gap after it.
pub const LOCK_ROOM: i32 = 10;

/// A little padlock, for what the company's reputation has not unlocked yet.
/// `color` is that of the line it is on.
pub fn padlock(pass: &mut Pass<'_>, x: i32, y: i32, color: Rgba) {
    // The shackle, then the body with its keyhole left open.
    for (dx, dy, w, h) in [
        (2, 0, 3, 1),
        (1, 1, 1, 3),
        (5, 1, 1, 3),
        (0, 3, 7, 2),
        (0, 5, 3, 2),
        (4, 5, 3, 2),
        (0, 7, 7, 1),
    ] {
        pass.fill(Rect::new(x + dx, y + dy, w, h), color);
    }
}

/// The names of a kind's filters. Every kind can also be filtered by whether
/// it is used, and most by who made it.
pub fn filters(strings: &Strings, kind: &str) -> Vec<String> {
    let mut keys: Vec<&str> = filters_of(kind).to_vec();
    if !UNBRANDED.contains(&kind) {
        keys.push("brand");
    }
    keys.push("condition");
    finder::names(strings, &keys)
}

pub fn sorts(strings: &Strings, kind: &str) -> Vec<(String, By)> {
    let named = |key: &str, by: By| finder::sort(strings, key, by);
    let mut sorts = vec![
        named("cheapest", By::Low(PRICE)),
        named("dearest", By::High(PRICE)),
        named("name", By::Name),
    ];
    if let Some(figure) = figure_of(kind) {
        sorts.push(named(figure, By::High(FIGURE)));
    }
    sorts.push(named("soonest", By::Low(WAIT)));
    sorts
}

/// A number and how it reads, in its place among the others.
fn number(field: &str, value: u64) -> Vec<(i64, String)> {
    let value = i64::try_from(value).unwrap_or(i64::MAX);
    vec![(value, quantity(field, value))]
}

fn plain(value: u64, text: String) -> Vec<(i64, String)> {
    vec![(i64::try_from(value).unwrap_or(i64::MAX), text)]
}

fn word(text: String) -> Vec<(i64, String)> {
    vec![(0, text)]
}

/// The value of a choice that data files spell out.
fn spelled(fields: &toml::Table, key: &str) -> Option<String> {
    fields.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn named(registry: &Registry, id: &Id) -> String {
    registry
        .name_of(id)
        .map_or_else(|| id.to_string(), str::to_owned)
}

/// One part's values under each of its kind's filters, and its figure.
fn figures(
    registry: &Registry,
    strings: &Strings,
    kind: &str,
    id: &Id,
    fields: &toml::Table,
) -> (Vec<Vec<(i64, String)>>, u64) {
    let rack_units = |n: u8| plain(n.into(), format!("{n}U"));
    let value = |key: &str| spelled(fields, key).map_or_else(Vec::new, |v| word(strings.value(&v)));
    let regions = |regions: &[Id]| -> Vec<(i64, String)> {
        regions.iter().map(|r| (0, named(registry, r))).collect()
    };
    let found = match kind {
        "chassis" => registry.chassis.get(id).map(|e| {
            let c = &e.spec.item;
            let bays: Vec<(i64, String)> =
                [(c.lff_bays, "lff"), (c.sff_bays, "sff"), (c.u2_bays, "u2")]
                    .into_iter()
                    .enumerate()
                    .filter(|(_, (n, _))| *n > 0)
                    .map(|(at, (_, key))| (at as i64, strings.get(&format!("ui.find.bay.{key}"))))
                    .collect();
            let total = u64::from(c.lff_bays) + u64::from(c.sff_bays) + u64::from(c.u2_bays);
            (
                vec![rack_units(c.rack_units), bays],
                total * u64::from(c.nodes),
            )
        }),
        "motherboard" => registry.motherboard.get(id).map(|e| {
            let b = &e.spec.item;
            (
                vec![
                    word(named(registry, &b.socket)),
                    word(named(registry, &b.form_factor)),
                ],
                b.dimm_slots.into(),
            )
        }),
        "cpu" => registry.cpu.get(id).map(|e| {
            let c = &e.spec.item;
            let (place, key) = match c.cores {
                0..=8 => (0, "few"),
                9..=16 => (1, "some"),
                17..=32 => (2, "many"),
                _ => (3, "most"),
            };
            (
                vec![
                    word(named(registry, &c.socket)),
                    plain(place, strings.get(&format!("ui.find.cores.{key}"))),
                ],
                c.compute_score.into(),
            )
        }),
        "memory" => registry.memory.get(id).map(|e| {
            let m = &e.spec.item;
            (
                vec![
                    word(named(registry, &m.memory_type)),
                    number("capacity_gb", m.capacity_gb.into()),
                ],
                m.capacity_gb.into(),
            )
        }),
        "drive" => registry.drive.get(id).map(|e| {
            let d = &e.spec.item;
            let key = match (d.form, d.interface, d.media) {
                (DriveForm::M2, ..) => "m2",
                (_, DriveInterface::NvmeU2, _) => "u2",
                (_, DriveInterface::Sas, Media::Hdd) => "sas_hdd",
                (_, DriveInterface::Sas, _) => "sas_ssd",
                (_, _, Media::Hdd) => "sata_hdd",
                _ => "sata_ssd",
            };
            let size = match d.form {
                DriveForm::Lff => "lff",
                DriveForm::Sff => "sff",
                DriveForm::M2 => "m2",
            };
            (
                vec![
                    word(strings.get(&format!("ui.find.drive.{key}"))),
                    value("grade"),
                    word(strings.get(&format!("ui.find.bay.{size}"))),
                ],
                d.capacity_gb.into(),
            )
        }),
        "controller" => registry
            .controller
            .get(id)
            .map(|e| (vec![value("mode")], e.spec.item.drive_ports.into())),
        "nic" => registry.nic.get(id).map(|e| {
            let p = &e.spec.item.ports;
            (
                vec![
                    number("speed_mbps", p.speed_mbps.into()),
                    value_of(strings, &p.port),
                ],
                u64::from(p.speed_mbps) * u64::from(p.count),
            )
        }),
        "accelerator" => registry.accelerator.get(id).map(|e| {
            let a = &e.spec.item;
            let slots = strings.with("ui.find.slots", &a.slots.to_string());
            (vec![plain(a.slots.into(), slots)], a.ai_score.into())
        }),
        "psu" => registry.psu.get(id).map(|e| {
            let p = &e.spec.item;
            (vec![word(named(registry, &p.form_factor))], p.watts.into())
        }),
        "cooler" => registry.cooler.get(id).map(|e| {
            let c = &e.spec.item;
            let sockets = c.sockets.iter().map(|s| (0, named(registry, s))).collect();
            (vec![sockets], c.max_tdp_w.into())
        }),
        "rack" => registry.rack.get(id).map(|e| {
            let r = &e.spec.item;
            let sides = strings.with("ui.find.sides", &r.side_slots.to_string());
            (
                vec![rack_units(r.units), plain(r.side_slots.into(), sides)],
                r.units.into(),
            )
        }),
        "rack_shelf" => registry.rack_shelf.get(id).map(|e| {
            let most = e.spec.item.most_units;
            (vec![rack_units(most)], most.into())
        }),
        "switch" => registry.switch.get(id).map(|e| {
            let s = &e.spec.item;
            let speeds = s
                .ports
                .iter()
                .flat_map(|p| number("speed_mbps", p.speed_mbps.into()))
                .collect();
            let shapes = s
                .ports
                .iter()
                .flat_map(|p| value_of(strings, &p.port))
                .collect();
            // The ports that servers go into, which the uplinks are not.
            let most = s.ports.iter().map(|p| p.count).max().unwrap_or(0);
            let ports = strings.with("ui.find.ports", &most.to_string());
            let total = s
                .ports
                .iter()
                .map(|p| u64::from(p.speed_mbps) * u64::from(p.count))
                .sum();
            let device = if s.routing.is_some() {
                strings.get("ui.find.router")
            } else {
                strings.get("ui.find.switch")
            };
            (
                vec![word(device), speeds, shapes, plain(most.into(), ports)],
                total,
            )
        }),
        "net_module" => registry.net_module.get(id).map(|e| {
            let m = &e.spec.item;
            let rating = u64::from(m.capacity_gbps.max(m.mpps)).max(m.watts.into());
            (vec![value("role")], rating)
        }),
        "pdu" => registry.pdu.get(id).map(|e| {
            let p = &e.spec.item;
            let key = match (p.battery_wh, p.rack_units) {
                (0, 0) => "side",
                (0, _) => "rack",
                _ => "ups",
            };
            (
                vec![
                    word(strings.get(&format!("ui.find.strip.{key}"))),
                    number("amps", p.amps.into()),
                    regions(&p.regions),
                ],
                u64::from(p.c13_outlets) + u64::from(p.c19_outlets),
            )
        }),
        "panel" => registry.panel.get(id).map(|e| {
            let p = &e.spec.item;
            (
                vec![number("amps", p.main_amps.into()), regions(&p.regions)],
                p.main_amps.into(),
            )
        }),
        "breaker" => registry.breaker.get(id).map(|e| {
            let b = &e.spec.item;
            let poles = strings.with("ui.find.poles", &b.poles.to_string());
            (
                vec![
                    number("amps", b.amps.into()),
                    plain(b.poles.into(), poles),
                    regions(&b.regions),
                ],
                b.amps.into(),
            )
        }),
        "power_unit" => registry.power_unit.get(id).map(|e| {
            let u = &e.spec.item;
            // Whatever the thing is measured by.
            let rating = [u.kw.into(), u.battery_wh.into(), u.tank_litres.into()]
                .into_iter()
                .find(|&n: &u64| n > 0)
                .unwrap_or(0);
            (vec![value("role"), regions(&u.regions)], rating)
        }),
        "cooling_unit" => registry.cooling_unit.get(id).map(|e| {
            let c = &e.spec.item;
            let rating = c.cooling_w.max(c.exchange_w_per_k);
            (vec![value("role"), regions(&c.regions)], rating.into())
        }),
        "cable" => Some((vec![value("medium")], 0)),
        "transceiver" => registry.transceiver.get(id).map(|e| {
            let t = &e.spec.item;
            (
                vec![number("speed_mbps", t.speed_mbps.into()), value("fiber")],
                t.speed_mbps.into(),
            )
        }),
        _ => None,
    };
    found.unwrap_or_default()
}

/// A choice as the player reads it.
fn value_of(strings: &Strings, choice: &impl serde::Serialize) -> Vec<(i64, String)> {
    match Value::try_from(choice) {
        Ok(Value::String(text)) => word(strings.value(&text)),
        _ => Vec::new(),
    }
}

/// The cards for some parts of one kind, in the order given.
pub fn cards(registry: &Registry, strings: &Strings, kind: &str, ids: &[Id]) -> Vec<Card> {
    let all = registry.parts(kind);
    ids.iter()
        .map(|id| {
            let Some(part) = all.iter().find(|p| p.id == id) else {
                return Card::default();
            };
            let (mut tags, figure) = figures(registry, strings, kind, id, &part.fields);
            tags.resize(filters_of(kind).len(), Vec::new());
            if !UNBRANDED.contains(&kind) {
                let maker = part.name.split_whitespace().next().unwrap_or_default();
                tags.push(word(maker.to_owned()));
            }
            let (place, condition) = if part.listing.used {
                (1, "ui.find.used")
            } else {
                (0, "ui.find.new")
            };
            tags.push(vec![(place, strings.get(condition))]);
            let figure = i64::try_from(figure).unwrap_or(i64::MAX);
            Card {
                name: part.name.to_owned(),
                words: part.description.to_owned(),
                tags,
                keys: vec![part.listing.price, figure, part.listing.lead_hours.into()],
            }
        })
        .collect()
}
