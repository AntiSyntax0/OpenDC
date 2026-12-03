//! Modular core switches and routers: what goes in a chassis, the rules for
//! what fits, and what the whole comes to.

use std::borrow::Cow;

use opendc_data::defs::{
    Inlet, NetChassis, NetFamily, NetModule, NetPlatform, NetPorts, NetRole, Routing, Switch,
};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::Kind;
use crate::server::Reason;

/// A chassis and the modules in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetBuild {
    pub chassis: Id,
    #[serde(default)]
    pub supervisors: Vec<Id>,
    #[serde(default)]
    pub fabrics: Vec<Id>,
    /// By slot, from the top. An empty slot is `None`.
    #[serde(default)]
    pub cards: Vec<Option<Id>>,
    #[serde(default)]
    pub supplies: Vec<Id>,
    #[serde(default)]
    pub fans: Vec<Id>,
}

/// A build and the operating system it is to run: what can be saved and
/// ordered. No system means the maker's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetDesign {
    pub build: NetBuild,
    #[serde(default)]
    pub os: Option<Id>,
}

/// The most of any one sort of module a build may name, whatever the chassis
/// takes. It only keeps files and commands from bloating the state.
const MOST_NAMED: usize = 16;

impl NetBuild {
    pub fn empty(chassis: Id) -> Self {
        Self {
            chassis,
            supervisors: Vec::new(),
            fabrics: Vec::new(),
            cards: Vec::new(),
            supplies: Vec::new(),
            fans: Vec::new(),
        }
    }

    /// Every fitted module, once for each that is fitted.
    pub fn modules(&self) -> impl Iterator<Item = &Id> {
        self.supervisors
            .iter()
            .chain(&self.fabrics)
            .chain(self.cards.iter().flatten())
            .chain(&self.supplies)
            .chain(&self.fans)
    }

    /// The chassis and every module.
    pub fn parts(&self) -> impl Iterator<Item = &Id> {
        std::iter::once(&self.chassis).chain(self.modules())
    }

    /// No longer than any chassis could want, and without empty slots at the
    /// end of the cards, so that one build is written one way.
    pub fn is_tidy(&self) -> bool {
        [&self.supervisors, &self.fabrics, &self.supplies, &self.fans]
            .iter()
            .all(|l| l.len() <= MOST_NAMED)
            && self.cards.len() <= MOST_NAMED
            && self.cards.last() != Some(&None)
    }

    pub fn card(&self, slot: usize) -> Option<&Id> {
        self.cards.get(slot).and_then(Option::as_ref)
    }

    /// Puts a card in a slot, or empties it.
    pub fn set_card(&mut self, slot: usize, card: Option<Id>) {
        if slot >= MOST_NAMED {
            return;
        }
        if self.cards.len() <= slot {
            self.cards.resize(slot + 1, None);
        }
        self.cards[slot] = card;
        while self.cards.last() == Some(&None) {
            self.cards.pop();
        }
    }
}

fn chassis_of<'a>(registry: &'a Registry, build: &NetBuild) -> Option<&'a NetChassis> {
    registry
        .net_chassis
        .get(&build.chassis)
        .map(|e| &e.spec.item)
}

fn module<'a>(registry: &'a Registry, id: &Id) -> Option<&'a NetModule> {
    registry.net_module.get(id).map(|e| &e.spec.item)
}

/// Whether a module goes into this sort of chassis.
pub fn module_fits(module: &NetModule, family: NetFamily) -> bool {
    module.families.is_empty() || module.families.contains(&family)
}

/// Where the ports of the card in a slot begin among all of the device's
/// ports, and how many it has.
pub fn card_ports(registry: &Registry, build: &NetBuild, slot: usize) -> (u16, u16) {
    let count = |card: Option<&Option<Id>>| {
        card.and_then(Option::as_ref)
            .and_then(|id| module(registry, id))
            .map_or(0, |m| m.ports.iter().map(|p| u16::from(p.count)).sum())
    };
    let first = (0..slot).map(|s| count(build.cards.get(s))).sum();
    (first, count(build.cards.get(slot)))
}

/// What a build is as a switch or router. None if its chassis is unknown.
/// Modules that are unknown count for nothing.
pub fn assembled(registry: &Registry, build: &NetBuild) -> Option<Switch> {
    let chassis = chassis_of(registry, build)?;
    let all = |list: &[Id]| -> Vec<&NetModule> {
        list.iter().filter_map(|id| module(registry, id)).collect()
    };
    let ports: Vec<NetPorts> = build
        .cards
        .iter()
        .flatten()
        .filter_map(|id| module(registry, id))
        .flat_map(|card| card.ports.iter().cloned())
        .collect();
    let (mut idle, mut max) = (u32::from(chassis.idle_w), u32::from(chassis.idle_w));
    for fitted in build.modules().filter_map(|id| module(registry, id)) {
        idle += u32::from(fitted.idle_w);
        max += u32::from(fitted.max_w);
    }
    let short = |watts: u32| u16::try_from(watts).unwrap_or(u16::MAX);
    let capacity: u32 = all(&build.fabrics).iter().map(|f| f.capacity_gbps).sum();
    let supplies = all(&build.supplies);
    Some(Switch {
        spanning_tree: None,
        // A modular switch pairs by its operating system.
        pairing: false,
        lines: None,
        routing: (chassis.family == NetFamily::Router).then_some(Routing::Core),
        capacity_gbps: Some(capacity),
        mpps: Some(all(&build.supervisors).first().map_or(0, |s| s.mpps)),
        // A core router filters a little of an attack, as an edge one does.
        filter_gbps: (chassis.family == NetFamily::Router).then_some(CORE_ROUTER_FILTER_GBPS),
        rack_units: chassis.rack_units,
        ports,
        idle_w: short(idle),
        max_w: short(max),
        inlets: u8::try_from(supplies.len()).unwrap_or(u8::MAX),
        inlet: supplies.first().map_or(Inlet::C14, |s| s.inlet),
    })
}

/// What a piece of equipment is as a switch or router, if it is either.
pub fn spec_of<'a>(registry: &'a Registry, kind: &Kind) -> Option<Cow<'a, Switch>> {
    match kind {
        Kind::Switch(part) => registry
            .switch
            .get(part)
            .map(|e| Cow::Borrowed(&e.spec.item)),
        Kind::Chassis(build) => assembled(registry, build).map(Cow::Owned),
        _ => None,
    }
}

/// The watts one of a build's power supplies gives.
pub fn supply_watts(registry: &Registry, build: &NetBuild) -> u32 {
    build
        .supplies
        .first()
        .and_then(|id| module(registry, id))
        .map_or(0, |m| u32::from(m.watts))
}

/// What a device runs on, for the operating systems that can run on it.
pub fn platform_of(registry: &Registry, kind: &Kind) -> Option<NetPlatform> {
    let spec = spec_of(registry, kind)?;
    match (kind, spec.routing) {
        (Kind::Chassis(_), Some(_)) => Some(NetPlatform::CoreRouter),
        (Kind::Chassis(_), None) => Some(NetPlatform::CoreSwitch),
        (_, Some(Routing::Edge)) => Some(NetPlatform::EdgeRouter),
        (_, Some(Routing::Core)) => Some(NetPlatform::CoreRouter),
        // A fixed switch runs its maker's system and no other.
        (_, None) => None,
    }
}

/// Whether an operating system other than the maker's own runs on a device.
pub fn os_runs_on(registry: &Registry, os: &Id, kind: &Kind) -> bool {
    let Some(platform) = platform_of(registry, kind) else {
        return false;
    };
    registry
        .net_os
        .get(os)
        .is_some_and(|o| o.spec.runs_on.contains(&platform))
}

/// How long a device is down to restart under an operating system.
pub fn restart_minutes(registry: &Registry, os: Option<&Id>) -> u8 {
    os.and_then(|id| registry.net_os.get(id))
        .map_or(MAKERS_RESTART_MINUTES, |o| o.spec.restart_minutes)
}

/// What a modular core router filters out of an attack, in Gb/s.
pub const CORE_ROUTER_FILTER_GBPS: u32 = 10;

/// The restart time under the maker's own system.
pub const MAKERS_RESTART_MINUTES: u8 = 10;

/// What a build comes to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetFigures {
    pub ports: u32,
    /// The traffic of all ports at once, both ways, in Gb/s.
    pub port_gbps: u32,
    /// What the fabric modules switch, both ways, in Gb/s.
    pub capacity_gbps: u32,
    /// Packets forwarded at most, in thousands a second, under the chosen
    /// operating system.
    pub kpps: u64,
    pub idle_w: u32,
    pub max_w: u32,
    /// What all the power supplies give together.
    pub supply_w: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetReport {
    /// Why it cannot be built. Empty when it can.
    pub problems: Vec<Reason>,
    /// What is worth knowing about one that can.
    pub warnings: Vec<Reason>,
    pub figures: NetFigures,
}

impl NetReport {
    pub fn complete(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Checks a design against the rules.
pub fn net_report(registry: &Registry, design: &NetDesign) -> NetReport {
    let build = &design.build;
    let mut problems = Vec::new();
    let mut warnings = Vec::new();
    let Some(chassis) = chassis_of(registry, build) else {
        return NetReport {
            problems: vec![Reason::plain("netrule.unknown")],
            warnings,
            figures: NetFigures::default(),
        };
    };
    let count = |n: u8| n.to_string();
    let sorts = [
        (
            &build.supervisors,
            NetRole::Supervisor,
            chassis.supervisor_slots,
        ),
        (&build.fabrics, NetRole::Fabric, chassis.fabric_slots),
        (&build.supplies, NetRole::PowerSupply, chassis.supply_slots),
        (&build.fans, NetRole::FanTray, chassis.fan_slots),
    ];
    let cards: Vec<Id> = build.cards.iter().flatten().cloned().collect();
    // Each module is known, does what its slot is for and fits the chassis.
    let named = sorts
        .iter()
        .map(|&(list, role, _)| (list.as_slice(), role))
        .chain([(cards.as_slice(), NetRole::LineCard)]);
    for (list, role) in named {
        for id in list {
            let name = registry.name_of(id).unwrap_or(id.name()).to_owned();
            match module(registry, id) {
                None => problems.push(Reason::new("netrule.unknown_part", [name])),
                Some(m) if m.role != role => {
                    problems.push(Reason::new("netrule.wrong_slot", [name]));
                }
                Some(m) if !module_fits(m, chassis.family) => {
                    problems.push(Reason::new("netrule.wrong_family", [name]));
                }
                Some(_) => {}
            }
        }
    }
    problems.dedup();
    for (list, role, slots) in sorts {
        let key = match role {
            NetRole::Supervisor => "netrule.too_many_supervisors",
            NetRole::Fabric => "netrule.too_many_fabrics",
            NetRole::PowerSupply => "netrule.too_many_supplies",
            NetRole::FanTray | NetRole::LineCard => "netrule.too_many_fans",
        };
        if list.len() > usize::from(slots) {
            problems.push(Reason::new(key, [count(slots)]));
        }
    }
    if build.cards.len() > usize::from(chassis.card_slots) {
        let slots = [count(chassis.card_slots)];
        problems.push(Reason::new("netrule.too_many_cards", slots));
    }
    if build.supervisors.is_empty() {
        problems.push(Reason::plain("netrule.no_supervisor"));
    }
    if build.fabrics.is_empty() {
        problems.push(Reason::plain("netrule.no_fabric"));
    }
    if cards.is_empty() {
        problems.push(Reason::plain("netrule.no_card"));
    }
    if build.supplies.is_empty() {
        problems.push(Reason::plain("netrule.no_supply"));
    }
    if build.fans.len() < usize::from(chassis.fans_needed) {
        let needed = [count(chassis.fans_needed)];
        problems.push(Reason::new("netrule.few_fans", needed));
    }
    // A spare supervisor or supply has to match the one it stands in for.
    let mixed = |list: &[Id]| list.windows(2).any(|w| w[0] != w[1]);
    for (list, key) in [
        (&build.supervisors, "netrule.mixed_supervisors"),
        (&build.fabrics, "netrule.mixed_fabrics"),
        (&build.supplies, "netrule.mixed_supplies"),
    ] {
        if mixed(list) {
            problems.push(Reason::plain(key));
        }
    }

    let Some(spec) = assembled(registry, build) else {
        return NetReport {
            problems,
            warnings,
            figures: NetFigures::default(),
        };
    };
    let os = design.os.as_ref().and_then(|id| registry.net_os.get(id));
    if let Some(id) = &design.os {
        let kind = Kind::Chassis(Box::new(build.clone()));
        if !os_runs_on(registry, id, &kind) {
            let name = registry.name_of(id).unwrap_or(id.name()).to_owned();
            problems.push(Reason::new("netrule.os", [name]));
        }
    }
    let each = supply_watts(registry, build);
    let supplies = u32::try_from(build.supplies.len()).unwrap_or(u32::MAX);
    let ports = spec.ports.iter().map(|p| u32::from(p.count)).sum();
    let figures = NetFigures {
        ports,
        port_gbps: if ports == 0 { 0 } else { spec.port_gbps() },
        capacity_gbps: spec.capacity_gbps.unwrap_or(0),
        kpps: u64::from(spec.mpps.unwrap_or(0))
            * 10
            * u64::from(os.map_or(100, |o| o.spec.forwarding_percent)),
        idle_w: spec.idle_w.into(),
        max_w: spec.max_w.into(),
        supply_w: each.saturating_mul(supplies),
    };
    if supplies > 0 && figures.supply_w < figures.max_w {
        problems.push(Reason::new(
            "netrule.power",
            [figures.max_w.to_string(), figures.supply_w.to_string()],
        ));
    }
    if problems.is_empty() {
        if build.supervisors.len() < 2 {
            warnings.push(Reason::plain("netwarn.one_supervisor"));
        }
        if build.fabrics.len() < 2 {
            warnings.push(Reason::plain("netwarn.one_fabric"));
        }
        if each.saturating_mul(supplies - 1) < figures.max_w {
            warnings.push(Reason::plain("netwarn.no_spare_supply"));
        }
        if figures.capacity_gbps < figures.port_gbps {
            warnings.push(Reason::new(
                "netwarn.oversubscribed",
                [
                    figures.capacity_gbps.to_string(),
                    figures.port_gbps.to_string(),
                ],
            ));
        }
    }
    NetReport {
        problems,
        warnings,
        figures,
    }
}

/// The cheapest module of a sort that fits, by price and then name.
fn cheapest(
    registry: &Registry,
    family: NetFamily,
    role: NetRole,
    wanted: impl Fn(&Id, &NetModule) -> bool,
) -> Option<Id> {
    registry
        .net_module
        .iter()
        .filter(|(id, e)| {
            let m = &e.spec.item;
            m.role == role && module_fits(m, family) && wanted(id, m)
        })
        .min_by_key(|(id, e)| (e.spec.listing.price, (*id).clone()))
        .map(|(id, _)| id.clone())
}

/// The least that makes a chassis work, from the cheapest parts that may be
/// had, with a spare power supply. A builder starts from this.
pub fn starter_build(registry: &Registry, chassis: &Id, may: impl Fn(&Id) -> bool) -> NetBuild {
    let mut build = NetBuild::empty(chassis.clone());
    let Some(case) = chassis_of(registry, &build).cloned() else {
        return build;
    };
    let pick = |role| cheapest(registry, case.family, role, |id, _| may(id));
    build.supervisors.extend(pick(NetRole::Supervisor));
    build.fabrics.extend(pick(NetRole::Fabric));
    build.set_card(0, pick(NetRole::LineCard));
    for _ in 0..case.fans_needed {
        build.fans.extend(pick(NetRole::FanTray));
    }
    let draw = assembled(registry, &build).map_or(0, |s| u32::from(s.max_w));
    // The cheapest supply of which one can carry it, beside a spare.
    let supply = cheapest(registry, case.family, NetRole::PowerSupply, |id, m| {
        may(id) && u32::from(m.watts) >= draw + 60
    })
    .or_else(|| pick(NetRole::PowerSupply));
    if let Some(supply) = supply {
        let two = usize::from(case.supply_slots.min(2));
        build.supplies = vec![supply; two];
    }
    build
}

/// How many of each module one list of modules has that another has not.
pub fn beyond(have: &NetBuild, than: &NetBuild) -> Vec<Id> {
    let mut left: Vec<&Id> = than.modules().collect();
    have.modules()
        .filter(|&id| match left.iter().position(|&l| l == id) {
            Some(i) => {
                left.swap_remove(i);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// Whether changing one build into another takes the device down: the only
/// supervisor or fabric module cannot be changed for another while it runs.
pub fn needs_restart(from: &NetBuild, to: &NetBuild) -> bool {
    let swapped = |a: &[Id], b: &[Id]| {
        let another = !a.is_empty() && !b.is_empty() && a[0] != b[0];
        another && (a.len() < 2 || b.len() < 2)
    };
    swapped(&from.supervisors, &to.supervisors) || swapped(&from.fabrics, &to.fabrics)
}
