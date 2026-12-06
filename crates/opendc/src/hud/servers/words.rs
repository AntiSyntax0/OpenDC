//! Parts, slots, figures and reasons in words.

use opendc_data::defs::{Management, Media, NetFamily, NetRole, Routing, SlotKind, SpanningTree};
use opendc_data::{Id, Registry};
use opendc_sim::Money;
use opendc_sim::server::{Design, Figures, Reason, Slot, cpu_of_dimm};

use crate::catalog::{bandwidth, money, quantity};
use crate::locale;
use crate::strings::Strings;

/// A text with each `{}` replaced in turn.
pub fn fill(strings: &Strings, key: &str, values: &[&str]) -> String {
    let text = strings.get(key);
    let mut pieces = text.split("{}");
    let mut out = pieces.next().unwrap_or_default().to_owned();
    let mut values = values.iter();
    for piece in pieces {
        out.push_str(values.next().copied().unwrap_or("{}"));
        out.push_str(piece);
    }
    out
}

/// Why suppliers will not sell a part to this company yet, if they will not.
pub fn locked_words(
    strings: &Strings,
    registry: &Registry,
    part: &Id,
    trust: opendc_sim::server::Trust,
) -> Option<String> {
    use opendc_sim::server::{SaleLock, lock_on};
    Some(match lock_on(registry, part, trust)? {
        SaleLock::Reputation(needed) => fill(
            strings,
            "ui.servers.needs_reputation",
            &[
                &crate::strings::standing(strings, needed),
                &crate::strings::standing(strings, trust.reputation),
            ],
        ),
        SaleLock::Research(project) => fill(
            strings,
            "ui.servers.needs_research",
            &[name_of(registry, &project)],
        ),
    })
}

/// Why something is wrong.
pub fn say(strings: &Strings, reason: &Reason) -> String {
    // The simulation gives lengths as bare numbers of millimeters.
    let lengths = matches!(reason.key, "rule.cooler_height" | "rule.card_length");
    let args: Vec<String> = reason
        .args
        .iter()
        .map(|arg| match arg.parse() {
            Ok(mm) if lengths => locale::millimetres(mm),
            _ => arg.clone(),
        })
        .collect();
    let values: Vec<&str> = args.iter().map(String::as_str).collect();
    fill(strings, reason.key, &values)
}

pub fn name_of<'a>(registry: &'a Registry, id: &'a Id) -> &'a str {
    registry.name_of(id).unwrap_or(id.as_str())
}

/// A length of game time, to the minute below a day and to the hour above.
pub fn duration(strings: &Strings, minutes: u64) -> String {
    let (days, hours) = (minutes / (24 * 60), minutes / 60);
    if days > 0 {
        let rest = (hours % 24).to_string();
        fill(strings, "ui.time.days", &[&days.to_string(), &rest])
    } else if hours > 0 {
        let rest = (minutes % 60).to_string();
        fill(strings, "ui.time.hours", &[&hours.to_string(), &rest])
    } else {
        strings.with("ui.time.minutes", &minutes.to_string())
    }
}

fn watts(value: u32) -> String {
    quantity("watts", i64::from(value))
}

fn capacity(gb: u64) -> String {
    quantity("capacity_gb", i64::try_from(gb).unwrap_or(i64::MAX))
}

fn memory_speed(mbs: u64) -> String {
    format!("{} GB/s", (mbs + 500) / 1000)
}

pub fn slot_name(strings: &Strings, registry: &Registry, design: &Design, slot: Slot) -> String {
    let number = (u32::from(slot.index) + 1).to_string();
    let board = registry.motherboard.get(&design.board);
    match slot.kind {
        SlotKind::Cpu => strings.with("ui.slot.cpu", &number),
        SlotKind::Cooler => strings.with("ui.slot.cooler", &number),
        SlotKind::Memory => {
            let socket = board.map_or(0, |b| cpu_of_dimm(&b.spec.item, slot.index));
            let socket = (u32::from(socket) + 1).to_string();
            fill(strings, "ui.slot.memory", &[&number, &socket])
        }
        SlotKind::Card => {
            let wired = board.and_then(|b| b.spec.item.pcie_slots.get(usize::from(slot.index)));
            let (lanes, generation) = wired.map_or((0, 0), |s| (s.lanes, s.generation));
            let (lanes, generation) = (lanes.to_string(), generation.to_string());
            fill(strings, "ui.slot.card", &[&number, &lanes, &generation])
        }
        SlotKind::LffBay => strings.with("ui.slot.lff_bay", &number),
        SlotKind::SffBay => strings.with("ui.slot.sff_bay", &number),
        SlotKind::U2Bay => strings.with("ui.slot.u2_bay", &number),
        SlotKind::M2Slot => strings.with("ui.slot.m2_slot", &number),
        SlotKind::Psu => strings.with("ui.slot.psu", &number),
    }
}

/// What matters most about a part, in a few words, and a number to sort parts
/// of one kind by size.
pub fn summary(registry: &Registry, strings: &Strings, id: &Id) -> (String, u64) {
    let number = |n: u64| n.to_string();
    if let Some(e) = registry.chassis.get(id) {
        let c = &e.spec.item;
        let bays = u64::from(c.lff_bays) + u64::from(c.sff_bays) + u64::from(c.u2_bays);
        let values = [
            &number(c.rack_units.into()),
            &number(bays),
            &number(c.expansion_slots.into()),
        ];
        let mut text = fill(strings, "ui.spec.chassis", &values.map(String::as_str));
        if c.nodes > 1 {
            let each = strings.with("ui.spec.chassis_nodes", &number(c.nodes.into()));
            text = format!("{each} {text}");
        }
        let swaps = match (c.hot_swap_drives, c.hot_swap_psus, c.hot_swap_fans) {
            (true, true, true) => Some("ui.spec.hot_all"),
            (true, true, false) => Some("ui.spec.hot_drives_psus"),
            (true, false, _) => Some("ui.spec.hot_drives"),
            _ => None,
        };
        if let Some(key) = swaps {
            text = format!("{text}, {}", strings.get(key));
        }
        if c.tower {
            text = format!("{} {text}", strings.get("ui.spec.chassis_tower"));
        }
        return (text, u64::from(c.rack_units) * 1000 + bays);
    }
    if let Some(e) = registry.motherboard.get(id) {
        let b = &e.spec.item;
        let values = [
            &number(b.cpu_sockets.into()),
            &number(b.dimm_slots.into()),
            &number(b.pcie_slots.len() as u64),
        ];
        let mut text = fill(strings, "ui.spec.board", &values.map(String::as_str));
        if let Some(management) = b.management {
            let key = match management {
                Management::Dedicated => "ui.spec.ipmi_dedicated",
                Management::Shared => "ui.spec.ipmi_shared",
            };
            text = format!("{text}, {}", strings.get(key));
        }
        return (text, u64::from(b.dimm_slots));
    }
    if let Some(e) = registry.cpu.get(id) {
        let c = &e.spec.item;
        let values = [
            &number(c.cores.into()),
            &quantity("base_mhz", i64::from(c.base_mhz)),
            &watts(c.tdp_w.into()),
        ];
        let text = fill(strings, "ui.spec.cpu", &values.map(String::as_str));
        return (text, u64::from(c.compute_score));
    }
    if let Some(e) = registry.cooler.get(id) {
        let c = &e.spec.item;
        let key = if c.liquid {
            "ui.spec.cold_plate"
        } else if c.runs_warm_mk > 0 {
            "ui.spec.cooler_warm"
        } else if c.passive {
            "ui.spec.cooler_passive"
        } else {
            "ui.spec.cooler"
        };
        let height = locale::millimetres(c.height_mm.into());
        let values = [&watts(c.max_tdp_w.into()), &height];
        let text = fill(strings, key, &values.map(String::as_str));
        return (text, u64::from(c.max_tdp_w));
    }
    if let Some(e) = registry.memory.get(id) {
        let m = &e.spec.item;
        let values = [
            &capacity(m.capacity_gb.into()),
            &quantity("speed_mt", i64::from(m.speed_mt)),
        ];
        let text = fill(strings, "ui.spec.memory", &values.map(String::as_str));
        return (text, u64::from(m.capacity_gb));
    }
    if let Some(e) = registry.drive.get(id) {
        let d = &e.spec.item;
        let media = match d.media {
            Media::Hdd => "ui.spec.hdd",
            Media::Ssd => "ui.spec.ssd",
        };
        let interface = toml::Value::try_from(d.interface).ok();
        let interface = interface.as_ref().and_then(toml::Value::as_str);
        let values = [
            &capacity(d.capacity_gb.into()),
            &strings.get(media),
            &strings.value(interface.unwrap_or_default()),
        ];
        let text = fill(strings, "ui.spec.drive", &values.map(String::as_str));
        return (text, u64::from(d.capacity_gb));
    }
    if let Some(e) = registry.nic.get(id) {
        let n = &e.spec.item;
        let speed = bandwidth(n.ports.speed_mbps.into());
        let values = [&number(n.ports.count.into()), &speed];
        let text = fill(strings, "ui.spec.nic", &values.map(String::as_str));
        let total = u64::from(n.ports.count) * u64::from(n.ports.speed_mbps);
        return (text, total);
    }
    if let Some(e) = registry.controller.get(id) {
        let ports = u64::from(e.spec.item.drive_ports);
        return (strings.with("ui.spec.controller", &number(ports)), ports);
    }
    if let Some(e) = registry.accelerator.get(id) {
        let a = &e.spec.item;
        let values = [&number(a.ai_score.into()), &watts(a.tdp_w.into())];
        let text = fill(strings, "ui.spec.accelerator", &values.map(String::as_str));
        return (text, u64::from(a.ai_score));
    }
    if let Some(e) = registry.psu.get(id) {
        let p = &e.spec.item;
        let values = [
            &watts(p.watts.into()),
            &quantity("efficiency_50", i64::from(p.efficiency_50)),
        ];
        let text = fill(strings, "ui.spec.psu", &values.map(String::as_str));
        return (text, u64::from(p.watts));
    }
    if let Some(e) = registry.rack.get(id) {
        let r = &e.spec.item;
        let values = [&number(r.units.into()), &number(r.side_slots.into())];
        let text = fill(strings, "ui.spec.rack", &values.map(String::as_str));
        return (text, u64::from(r.units));
    }
    if let Some(e) = registry.switch.get(id) {
        let s = &e.spec.item;
        let ports: Vec<String> = s
            .ports
            .iter()
            .map(|p| {
                let values = [&number(p.count.into()), &bandwidth(p.speed_mbps.into())];
                fill(strings, "ui.spec.nic", &values.map(String::as_str))
            })
            .collect();
        let total = s
            .ports
            .iter()
            .map(|p| u64::from(p.count) * u64::from(p.speed_mbps))
            .sum();
        let capacity = bandwidth(u64::from(s.switching_gbps()) * 1000);
        let key = match s.routing {
            Some(Routing::Edge) => "ui.spec.edge_router",
            Some(Routing::Core) => "ui.spec.core_router",
            None => "ui.spec.switch",
        };
        let mut text = fill(strings, key, &[&capacity, &ports.join(", ")]);
        // The rapid kind is the usual one and goes without saying.
        let tree = match (s.routing, s.spanning_tree) {
            (None, Some(SpanningTree::None)) => Some("ui.spec.tree_none"),
            (None, Some(SpanningTree::Classic)) => Some("ui.spec.tree_classic"),
            _ => None,
        };
        if let Some(tree) = tree {
            text = format!("{text}. {}", strings.get(tree));
        }
        if s.pairing {
            text = format!("{text}. {}", strings.get("ui.spec.pairs"));
        }
        if s.routing.is_some() {
            let lines = s.line_limit().to_string();
            text = format!("{text}. {}", strings.with("ui.spec.lines", &lines));
        }
        return (text, total);
    }
    if let Some(e) = registry.net_chassis.get(id) {
        let c = &e.spec.item;
        let key = match c.family {
            NetFamily::Router => "ui.spec.net_router",
            NetFamily::Switch => "ui.spec.net_switch",
        };
        let values =
            [c.rack_units, c.card_slots, c.fabric_slots, c.supply_slots].map(|n| number(n.into()));
        let text = fill(strings, key, &values.each_ref().map(String::as_str));
        return (text, u64::from(c.card_slots));
    }
    if let Some(e) = registry.net_module.get(id) {
        let m = &e.spec.item;
        return match m.role {
            NetRole::Supervisor => {
                let text = strings.with("ui.spec.supervisor", &number(m.mpps.into()));
                (text, u64::from(m.mpps))
            }
            NetRole::Fabric => {
                let capacity = bandwidth(u64::from(m.capacity_gbps) * 1000);
                let text = strings.with("ui.spec.fabric", &capacity);
                (text, u64::from(m.capacity_gbps))
            }
            NetRole::LineCard => {
                let ports: Vec<String> = m
                    .ports
                    .iter()
                    .map(|p| {
                        let values = [&number(p.count.into()), &bandwidth(p.speed_mbps.into())];
                        let text = fill(strings, "ui.spec.nic", &values.map(String::as_str));
                        match toml::Value::try_from(p.port) {
                            Ok(toml::Value::String(shape)) => {
                                format!("{text} {}", strings.value(&shape))
                            }
                            _ => text,
                        }
                    })
                    .collect();
                let total = m
                    .ports
                    .iter()
                    .map(|p| u64::from(p.count) * u64::from(p.speed_mbps))
                    .sum();
                (strings.with("ui.spec.line_card", &ports.join(", ")), total)
            }
            NetRole::PowerSupply => {
                let text = strings.with("ui.spec.net_supply", &watts(m.watts.into()));
                (text, u64::from(m.watts))
            }
            NetRole::FanTray => (strings.get("ui.spec.fan_tray"), 0),
        };
    }
    if let Some(e) = registry.pdu.get(id) {
        let p = &e.spec.item;
        let outlets = u64::from(p.c13_outlets) + u64::from(p.c19_outlets);
        let values = [&number(p.amps.into()), &number(outlets)];
        let text = fill(strings, "ui.spec.pdu", &values.map(String::as_str));
        return (text, u64::from(p.amps) * u64::from(p.poles));
    }
    if let Some(e) = registry.panel.get(id) {
        let p = &e.spec.item;
        let values = [&number(p.main_amps.into()), &number(p.slots.into())];
        let text = fill(strings, "ui.spec.panel", &values.map(String::as_str));
        return (text, u64::from(p.main_amps));
    }
    if let Some(e) = registry.cooling_unit.get(id) {
        use opendc_data::defs::CoolingRole as Role;
        let c = &e.spec.item;
        let kw = |w: u32| {
            let tenths = (w + 50) / 100;
            format!("{}.{}", tenths / 10, tenths % 10)
        };
        let (key, values) = match c.role {
            Role::ExhaustFan => (
                "ui.spec.exhaust_fan",
                vec![number(c.exchange_w_per_k.into()), number(c.power_w.into())],
            ),
            Role::WallUnit => (
                "ui.spec.wall_unit",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::IndoorUnit => (
                "ui.spec.indoor_unit",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Crac => (
                "ui.spec.crac",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Condenser => (
                if c.roof {
                    "ui.spec.roof_condenser"
                } else {
                    "ui.spec.condenser"
                },
                vec![kw(c.cooling_w), number(c.circuits.into())],
            ),
            Role::Rooftop => (
                "ui.spec.rooftop",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Chiller => (
                if c.pump_w > 0 {
                    "ui.spec.chiller_pump"
                } else if c.roof {
                    "ui.spec.roof_chiller"
                } else {
                    "ui.spec.chiller"
                },
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::WaterChiller => (
                "ui.spec.water_chiller",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Tower => (
                if c.roof {
                    "ui.spec.roof_tower"
                } else {
                    "ui.spec.tower"
                },
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::DryCooler => (
                if c.roof {
                    "ui.spec.roof_dry_cooler"
                } else {
                    "ui.spec.dry_cooler"
                },
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Pump => ("ui.spec.pump", vec![kw(c.pump_w), number(c.power_w.into())]),
            Role::Crah => (
                "ui.spec.crah",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Evaporative => (
                "ui.spec.evaporative",
                vec![number(c.exchange_w_per_k.into()), number(c.power_w.into())],
            ),
            Role::WaterTank => ("ui.spec.water_tank", vec![number(c.tank_litres.into())]),
            Role::InRow => (
                "ui.spec.in_row",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::InRowWater => (
                "ui.spec.in_row_water",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Cdu => (
                "ui.spec.cdu",
                vec![kw(c.cooling_w), number(c.power_w.into())],
            ),
            Role::Manifold => ("ui.spec.manifold", vec![]),
            Role::RearDoor => ("ui.spec.rear_door", vec![kw(c.cooling_w)]),
            Role::Humidifier => ("ui.spec.humidifier", vec![number(c.power_w.into())]),
            Role::Dehumidifier => ("ui.spec.dehumidifier", vec![number(c.power_w.into())]),
        };
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        return (fill(strings, key, &values), u64::from(c.cooling_w));
    }
    if let Some(e) = registry.power_unit.get(id) {
        use opendc_data::defs::UnitRole as Role;
        let u = &e.spec.item;
        let energy = |wh: u32| {
            let tenths = (wh + 50) / 100;
            format!("{}.{}", tenths / 10, tenths % 10)
        };
        let (key, values) = match u.role {
            Role::Transformer => ("ui.spec.transformer", vec![number(u.kw.into())]),
            Role::TransferSwitch => ("ui.spec.transfer_switch", vec![number(u.kw.into())]),
            Role::Ups => (
                "ui.spec.ups",
                vec![number(u.kw.into()), energy(u.battery_wh)],
            ),
            Role::BatteryCabinet => ("ui.spec.battery_cabinet", vec![energy(u.battery_wh)]),
            Role::Generator => (
                "ui.spec.generator",
                vec![
                    number(u.kw.into()),
                    number((u.full_ml_per_hour / 1000).into()),
                    number(u.tank_litres.into()),
                ],
            ),
            Role::FuelTank => ("ui.spec.fuel_tank", vec![number(u.tank_litres.into())]),
        };
        let values: Vec<&str> = values.iter().map(String::as_str).collect();
        let text = fill(strings, key, &values);
        let order = u64::from(u.kw) + u64::from(u.battery_wh) + u64::from(u.tank_litres);
        return (text, order);
    }
    if let Some(e) = registry.rack_shelf.get(id) {
        let most = e.spec.item.most_units;
        let text = strings.with("ui.spec.rack_shelf", &number(most.into()));
        return (text, u64::from(most));
    }
    if let Some(e) = registry.breaker.get(id) {
        let b = &e.spec.item;
        let values = [&number(b.amps.into()), &number(b.poles.into())];
        let text = fill(strings, "ui.spec.breaker", &values.map(String::as_str));
        return (text, u64::from(b.amps) * u64::from(b.poles));
    }
    if let Some(e) = registry.cable.get(id) {
        let c = &e.spec.item;
        let medium = toml::Value::try_from(c.medium).ok();
        let medium = medium.as_ref().and_then(toml::Value::as_str);
        let longest = c.lengths_m.last().copied().unwrap_or_default();
        let values = [
            &strings.value(medium.unwrap_or_default()),
            &locale::metres(longest.into()),
        ];
        let text = fill(strings, "ui.spec.cable", &values.map(String::as_str));
        return (text, u64::from(longest));
    }
    if let Some(e) = registry.transceiver.get(id) {
        let t = &e.spec.item;
        let medium = toml::Value::try_from(t.fiber).ok();
        let medium = medium.as_ref().and_then(toml::Value::as_str);
        let values = [
            &bandwidth(t.speed_mbps.into()),
            &strings.value(medium.unwrap_or_default()),
            &locale::metres(t.reach_m.into()),
        ];
        let text = fill(strings, "ui.spec.transceiver", &values.map(String::as_str));
        return (
            text,
            u64::from(t.speed_mbps) * 100_000 + u64::from(t.reach_m),
        );
    }
    (String::new(), 0)
}

/// A finished design's figures, one fact to a line. Those that do not apply
/// are left out.
pub fn figures(strings: &Strings, f: &Figures) -> Vec<String> {
    let mut lines = Vec::new();
    let mut add = |key: &str, values: &[&str]| lines.push(fill(strings, key, values));
    if f.cores > 0 {
        let (cores, threads) = (f.cores.to_string(), f.threads.to_string());
        add("ui.figure.cores", &[&cores, &threads]);
        let (compute, best) = (f.compute.to_string(), f.compute_best.to_string());
        if f.compute < f.compute_best {
            add("ui.figure.compute_held", &[&compute, &best]);
        } else {
            add("ui.figure.compute", &[&compute]);
        }
    }
    if f.memory_gb > 0 {
        add("ui.figure.memory", &[&capacity(f.memory_gb.into())]);
        let (speed, best) = (memory_speed(f.memory_mbs), memory_speed(f.memory_best_mbs));
        if f.memory_mbs < f.memory_best_mbs {
            add("ui.figure.bandwidth_held", &[&speed, &best]);
        } else {
            add("ui.figure.bandwidth", &[&speed]);
        }
    }
    for (key, gb) in [("ui.figure.hdd", f.hdd_gb), ("ui.figure.ssd", f.ssd_gb)] {
        if gb > 0 {
            add(key, &[&capacity(gb)]);
        }
    }
    if f.read_mbs > 0 {
        let read = quantity("read_mbs", i64::try_from(f.read_mbs).unwrap_or(i64::MAX));
        let iops = quantity("iops", i64::try_from(f.iops).unwrap_or(i64::MAX));
        add("ui.figure.disk", &[&read, &iops]);
    }
    if f.network_ports > 0 {
        let ports = f.network_ports.to_string();
        add("ui.figure.network", &[&ports, &bandwidth(f.network_mbps)]);
    }
    for (key, score) in [("ui.figure.ai", f.ai), ("ui.figure.video", f.video)] {
        if score > 0 {
            add(key, &[&score.to_string()]);
        }
    }
    add("ui.figure.idle", &[&watts(f.idle_w)]);
    add("ui.figure.most", &[&watts(f.max_w)]);
    add("ui.figure.wall", &[&watts(f.wall_w)]);
    add("ui.figure.supplies", &[&watts(f.supply_w)]);
    add("ui.figure.height", &[&f.rack_units.to_string()]);
    if f.nodes > 1 {
        add("ui.figure.nodes", &[&f.nodes.to_string()]);
    }
    lines
}

fn signed(now: u64, then: u64, show: impl Fn(u64) -> String) -> Option<String> {
    let sign = match now.cmp(&then) {
        std::cmp::Ordering::Greater => '+',
        std::cmp::Ordering::Less => '-',
        std::cmp::Ordering::Equal => return None,
    };
    Some(format!("{sign}{}", show(now.abs_diff(then))))
}

/// How the price and figures differ between two designs.
pub fn changes(
    strings: &Strings,
    (then, then_price): (&Figures, Money),
    (now, now_price): (&Figures, Money),
) -> Vec<String> {
    let cents = |m: Money| u64::try_from(m.cents()).unwrap_or(0);
    let price = |c: u64| money(Money::from_cents(i64::try_from(c).unwrap_or(i64::MAX)));
    let count = |n: u64| n.to_string();
    let power = |n: u64| watts(u32::try_from(n).unwrap_or(u32::MAX));
    let wide = u64::from;
    let all = [
        (
            "ui.change.price",
            signed(cents(now_price), cents(then_price), price),
        ),
        (
            "ui.change.power",
            signed(wide(now.max_w), wide(then.max_w), power),
        ),
        (
            "ui.change.compute",
            signed(wide(now.compute), wide(then.compute), count),
        ),
        (
            "ui.change.memory",
            signed(wide(now.memory_gb), wide(then.memory_gb), capacity),
        ),
        (
            "ui.change.bandwidth",
            signed(now.memory_mbs, then.memory_mbs, memory_speed),
        ),
        ("ui.change.hdd", signed(now.hdd_gb, then.hdd_gb, capacity)),
        ("ui.change.ssd", signed(now.ssd_gb, then.ssd_gb, capacity)),
        (
            "ui.change.network",
            signed(now.network_mbps, then.network_mbps, bandwidth),
        ),
        ("ui.change.ai", signed(wide(now.ai), wide(then.ai), count)),
        (
            "ui.change.video",
            signed(wide(now.video), wide(then.video), count),
        ),
    ];
    all.into_iter()
        .filter_map(|(key, change)| Some(strings.with(key, &change?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods;

    #[test]
    fn values_fill_the_gaps_in_order() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let strings = Strings::new(&registry, "en");
        let text = fill(&strings, "ui.slot.card", &["2", "{}", "4"]);
        assert_eq!(text, "Card slot 2 (x{} Gen 4)");
        assert_eq!(duration(&strings, 45), "45 min");
        assert_eq!(duration(&strings, 6 * 60), "6 h 0 min");
        assert_eq!(duration(&strings, 74 * 60 + 5), "3 d 2 h");
    }

    #[test]
    fn every_part_has_a_summary() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let strings = Strings::new(&registry, "en");
        for kind in Registry::PART_KINDS {
            for part in registry.parts(kind) {
                let (text, _) = summary(&registry, &strings, part.id);
                assert!(!text.is_empty() && !text.contains('{'), "{}", part.id);
            }
        }
        assert_eq!(strings.take_missing(), Vec::<String>::new());
    }
}
