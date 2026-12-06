//! Finding everything that wants attention.

use opendc_data::defs::UnitRole;
use opendc_sim::business::{ClientState, DEBT_DAYS, DriveAlert, FirewallTrouble};
use opendc_sim::plant::{
    DeviceState, End, HeatStage, Kind, LONG_PERCENT, Plant, PowerFlow, Task, UnitState,
};
use opendc_sim::{CommandError, Complexity, Money};

use super::super::business::contracts::standing;
use super::super::business::{Tab, offline_reason};
use super::super::power::{cable_state, care_state};
use super::super::words::{fill, name_of};
use super::super::{Screen, World};
use crate::catalog::{bandwidth, money};
use crate::gear::{end_label, label_of, wait_label};
use crate::strings::Strings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Something is not working.
    Broken,
    /// It works, but badly, or is close to not working.
    Warning,
    /// It costs more than it earns.
    Money,
}

impl Level {
    pub fn key(self) -> &'static str {
        match self {
            Self::Broken => "ui.problems.level.broken",
            Self::Warning => "ui.problems.level.warning",
            Self::Money => "ui.problems.level.money",
        }
    }
}

/// Where a problem can be seen to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goto {
    Gear(u32),
    /// A circuit in the power window, by its cable.
    Circuit(u32),
    /// The upkeep of a piece of power gear.
    Care(u32),
    /// The cables of a piece of equipment, with one of them chosen if it is
    /// known which.
    Cables(u32, Option<u32>),
    Business(Tab),
    Window(Screen),
    /// The list of areas being moved.
    Moves,
    /// How worn a server's drives are.
    Drives(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub level: Level,
    /// What it is about.
    pub subject: String,
    pub text: String,
    /// The equipment to ask "Why?" about.
    pub gear: Option<u32>,
    pub goto: Goto,
}

struct List<'a> {
    strings: &'a Strings,
    world: &'a World<'a>,
    found: Vec<Problem>,
}

impl List<'_> {
    fn gear(&mut self, level: Level, id: u32, text: String) {
        self.found.push(Problem {
            level,
            subject: label_of(self.strings, self.world.game, id),
            text,
            gear: Some(id),
            goto: Goto::Gear(id),
        });
    }

    fn company(&mut self, level: Level, goto: Goto, text: String) {
        self.found.push(Problem {
            level,
            subject: self.strings.get("ui.problems.company"),
            text,
            gear: None,
            goto,
        });
    }
}

/// The cables that have failed. At the expert level only what can be seen of
/// it is told: where something does not get through.
fn cables(list: &mut List<'_>) {
    let (world, strings) = (list.world, list.strings);
    let (game, plant) = (world.game, world.game.plant());
    // The technician sees to these without being asked.
    if game.level_of(opendc_sim::Skill::Cabling) == Complexity::Technician {
        return;
    }
    let expert = game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert;
    let mut told: Vec<(u32, &str)> = Vec::new();
    for (number, link) in plant.failed_cables() {
        let flapping = link.fault.is_some_and(|f| f.flapping);
        let level = if flapping {
            Level::Warning
        } else {
            Level::Broken
        };
        let data = matches!(link.a, End::Net { .. }) || matches!(link.b, End::Net { .. });
        // Data is looked for at the near end, and power where it should
        // arrive.
        let gear = if data {
            link.a.gear().or_else(|| link.b.gear())
        } else {
            link.b.gear().or_else(|| link.a.gear())
        };
        let Some(gear) = gear else {
            continue;
        };
        let (text, goto) = if expert {
            let key = match (data, flapping) {
                (true, true) => "ui.problems.link_drops",
                (true, false) => "ui.problems.link_dead",
                (false, _) => "ui.problems.power_dead",
            };
            if told.contains(&(gear, key)) {
                continue;
            }
            told.push((gear, key));
            (strings.get(key), Goto::Cables(gear, None))
        } else {
            let ends = fill(
                strings,
                "ui.problems.cable",
                &[
                    &end_label(strings, game, link.a),
                    &end_label(strings, game, link.b),
                ],
            );
            let (state, _) = cable_state(strings, world, number, link);
            (format!("{ends}: {state}"), Goto::Cables(gear, Some(number)))
        };
        list.found.push(Problem {
            level,
            subject: label_of(strings, game, gear),
            text,
            gear: Some(gear),
            goto,
        });
    }
}

/// Power gear with a known fault, or overdue for its upkeep.
fn upkeep(list: &mut List<'_>) {
    let (world, strings) = (list.world, list.strings);
    let plant = world.game.plant();
    for (id, gear) in plant.gear() {
        if !gear.installed || opendc_sim::plant::Plant::care_sort(world.registry, gear).is_none() {
            continue;
        }
        let faulty = gear.care.faulty && gear.care.known;
        if !faulty && !world.game.upkeep_behind(world.registry, id) {
            continue;
        }
        let (text, _) = care_state(strings, world, id);
        list.found.push(Problem {
            level: if faulty {
                Level::Broken
            } else {
                Level::Warning
            },
            subject: label_of(strings, world.game, id),
            text,
            gear: Some(id),
            goto: Goto::Care(id),
        });
    }
}

/// Servers with a part that is dead or says it will be. A hung one is told of
/// with those that are offline.
fn hardware(list: &mut List<'_>) {
    let (world, strings) = (list.world, list.strings);
    for (id, gear) in world.game.plant().gear() {
        if !gear.installed {
            continue;
        }
        for text in crate::hud::health::troubles(strings, world, id, gear) {
            list.gear(Level::Warning, id, text);
        }
    }
}

/// Machines that are too warm, and fans and units that do nothing.
fn heat(list: &mut List<'_>, power: &PowerFlow) {
    let (world, strings) = (list.world, list.strings);
    let plant = world.game.plant();
    let mut hot = false;
    for (&id, load) in &power.devices {
        let Some(gear) = plant.item(id) else {
            continue;
        };
        let climate = gear.climate;
        let level = match (climate.stage, load.state) {
            (HeatStage::Off, _) | (_, DeviceState::Overheated) => Level::Broken,
            (HeatStage::Fine, _) => continue,
            // Nothing says a machine is merely warm unless it can be asked.
            (HeatStage::Warm, _) if !crate::hud::health::readable(gear) => continue,
            _ => Level::Warning,
        };
        hot = true;
        let air = crate::locale::temperature(climate.inlet);
        let text = if climate.dry_plate {
            strings.get("ui.problem.dry_plate")
        } else {
            strings.with(crate::hud::cooling::stage_key(climate.stage), &air)
        };
        list.gear(level, id, text);
    }
    for (id, gear) in plant.gear() {
        if !gear.installed {
            continue;
        }
        // A rack counts for what is fitted to it.
        let unit = Plant::cooler_of(world.registry, gear)
            .or_else(|| Plant::water_unit(world.registry, gear));
        let Some(role) = unit.map(|u| u.role) else {
            continue;
        };
        let unfed = role.takes_power() && plant.link_at(End::Input { pdu: id }).is_none();
        if let Some((number, link)) = plant.link_at(End::Input { pdu: id })
            && link.trip.tripped
        {
            list.found.push(Problem {
                level: Level::Broken,
                subject: label_of(strings, world.game, id),
                text: strings.get("ui.state.tripped"),
                gear: Some(id),
                goto: Goto::Circuit(number),
            });
            continue;
        }
        let (level, key) = match gear.climate.state {
            _ if unfed => (Level::Warning, "ui.cooling.no_circuit"),
            UnitState::NoPower => (Level::Broken, "ui.cooling.state.no_power"),
            UnitState::NoLines => {
                let key = if role.on_water_loop() {
                    "ui.cooling.state.no_pipes"
                } else {
                    "ui.cooling.state.no_lines"
                };
                (Level::Warning, key)
            }
            UnitState::NoFlow => {
                let key = crate::hud::cooling::state_key_for(role, UnitState::NoFlow);
                (Level::Warning, key)
            }
            UnitState::NoWater => (Level::Broken, "ui.cooling.state.no_water"),
            UnitState::Broken => (Level::Broken, "ui.cooling.state.broken"),
            // Flat out is no trouble while it is enough.
            UnitState::Full if hot => (Level::Warning, "ui.cooling.state.full"),
            _ => continue,
        };
        list.gear(level, id, strings.get(key));
    }
}

/// Whether a router is online, for equipment that needs one.
pub fn has_router(world: &World<'_>, network: &opendc_sim::plant::Network) -> bool {
    let plant = world.game.plant();
    network
        .online
        .keys()
        .any(|&id| plant.is_router(world.registry, id))
}

/// Everything that is wrong, the worst first.
pub fn find(world: &World<'_>, strings: &Strings) -> Vec<Problem> {
    let (registry, game) = (world.registry, world.game);
    let (plant, campus, business) = (game.plant(), game.campus(), game.business());
    let power = game.power_flow(registry);
    let network = game.network(registry);
    let mut list = List {
        strings,
        world,
        found: Vec::new(),
    };
    let say = |key: &str| strings.get(key);

    if campus.suspended() {
        let text = say("ui.status.cut_off");
        list.company(Level::Broken, Goto::Window(Screen::Utilities), text);
    } else if business.days_in_debt() > 0 {
        let left = DEBT_DAYS.1.saturating_sub(business.days_in_debt());
        let text = strings.with("ui.business.in_debt", &left.to_string());
        list.company(Level::Warning, Goto::Business(Tab::Overview), text);
    }

    // Equipment that has been ordered into place and cannot get there.
    for (id, gear) in plant.gear() {
        if !gear.installed
            && let Some(wait) = plant.waits_for(campus, Task::Install(id))
        {
            list.gear(Level::Warning, id, wait_label(strings, wait));
        }
    }
    for (number, link) in plant.links() {
        if !link.installed
            && let Some(wait) = plant.waits_for(campus, Task::Cable(number))
        {
            let ends = fill(
                strings,
                "ui.problems.cable",
                &[
                    &end_label(strings, game, link.a),
                    &end_label(strings, game, link.b),
                ],
            );
            let text = format!("{ends}: {}", wait_label(strings, wait));
            if let Some(id) = link.a.gear().or_else(|| link.b.gear()) {
                list.gear(Level::Warning, id, text);
            }
        }
    }

    cables(&mut list);
    upkeep(&mut list);
    // Attacks, holes in software, and abuse.
    if let Some(attack) = business.attack() {
        list.company(
            Level::Warning,
            Goto::Business(Tab::Clients),
            strings.with("ui.security.problem_attack", &bandwidth(attack.mbps.into())),
        );
    }
    let technician = game.level_of(opendc_sim::Skill::Network) == Complexity::Technician;
    for (id, _) in plant.gear() {
        let open = business.open_holes(plant, id);
        if !open.is_empty() && !technician {
            list.gear(Level::Warning, id, say("ui.security.problem_hole"));
        }
        // A router or firewall in use whose own rules let everything in.
        if !technician
            && network.online.contains_key(&id)
            && plant.has_rules(registry, id)
            && !opendc_sim::plant::on_guard(&plant.rules_of(id))
        {
            list.gear(Level::Warning, id, say("ui.rules.problem_open"));
        }
    }
    // Firewalls that clients require, or pay for, and do not get.
    for (client, trouble) in business.firewall_troubles(registry, plant, &network) {
        let Some(c) = business.client(client) else {
            continue;
        };
        let text = match trouble {
            FirewallTrouble::Missing => strings.with("ui.security.problem_no_firewall", &c.name),
            FirewallTrouble::NoDevice => strings.with("ui.security.problem_managed_none", &c.name),
            FirewallTrouble::Short { device, asked } => {
                let has = plant.filter_mbps(registry, device);
                fill(
                    strings,
                    "ui.security.problem_managed_short",
                    &[&c.name, &bandwidth(asked), &bandwidth(has)],
                )
            }
        };
        list.company(Level::Warning, Goto::Business(Tab::Clients), text);
    }
    for (client, _) in business.abuse() {
        let _ = client;
        list.company(
            Level::Warning,
            Goto::Business(Tab::Clients),
            say("ui.security.problem_abuse"),
        );
    }
    // Clients who see someone else's traffic.
    for &id in &network.leaks {
        list.gear(Level::Warning, id, say("ui.vlan.leaks_problem"));
    }

    // Power, from the panel outwards.
    for (id, gear) in plant.gear() {
        if gear.installed && gear.main.tripped {
            let key = match gear.kind {
                Kind::Panel(_) => "ui.power.main_tripped",
                Kind::Unit(_) => "ui.power.unit_tripped",
                _ => "ui.state.strip_tripped",
            };
            list.gear(Level::Broken, id, say(key));
        }
    }
    if campus.hookups().any(|(line, _)| campus.line_down(line)) {
        let text = say("ui.problems.outage");
        list.company(Level::Warning, Goto::Window(Screen::Utilities), text);
    }
    if game.level_of(opendc_sim::Skill::Power) == Complexity::Expert {
        for panel in power.panels.iter().filter(|p| p.live && p.unbalanced()) {
            let percent = panel.imbalance_percent().to_string();
            let text = strings.with("ui.power.unbalanced", &percent);
            list.gear(Level::Warning, panel.panel, text);
        }
    }
    for panel in &power.panels {
        if !panel.live
            && !campus.suspended()
            && plant.item(panel.panel).is_some_and(|g| !g.main.tripped)
        {
            list.gear(Level::Broken, panel.panel, say("ui.power.no_utility"));
        }
    }
    for (&id, load) in &power.units {
        if load.on_battery {
            let percent = load.charge * 100 / load.capacity.max(1);
            let text = strings.with("ui.problems.on_battery", &percent.to_string());
            list.gear(Level::Warning, id, text);
        }
    }
    for (&id, circuit) in &power.circuits {
        if circuit.on_battery && circuit.watts > 0 {
            let percent = circuit.battery_charge * 100 / circuit.battery_capacity.max(1);
            let text = strings.with("ui.problems.on_battery", &percent.to_string());
            list.gear(Level::Warning, id, text);
        }
    }
    // Fuel, once there is anything to burn it.
    let generators = plant.gear().find(|(_, g)| {
        g.installed
            && opendc_sim::plant::Plant::unit_of(registry, g)
                .is_some_and(|u| u.role == UnitRole::Generator)
    });
    if let Some((id, _)) = generators {
        let capacity = u64::from(plant.fuel_capacity(registry)) * 1000;
        let level = plant.fuel().level_ml;
        if level == 0 {
            list.gear(Level::Warning, id, say("ui.problems.no_fuel"));
        } else if level < capacity / 5 {
            let percent = level * 100 / capacity.max(1);
            let text = strings.with("ui.problems.low_fuel", &percent.to_string());
            list.gear(Level::Warning, id, text);
        }
    }
    for (&pdu, circuit) in &power.circuits {
        let feed = circuit.feed.and_then(|f| Some((f, plant.link(f)?)));
        let Some((number, link)) = feed else {
            list.gear(Level::Broken, pdu, say("ui.state.no_feed"));
            continue;
        };
        let mut on_circuit = |level, text| {
            list.found.push(Problem {
                level,
                subject: label_of(strings, game, pdu),
                text,
                gear: Some(pdu),
                goto: Goto::Circuit(number),
            });
        };
        if link.trip.tripped {
            on_circuit(Level::Broken, say("ui.state.tripped"));
        } else if link.installed && !link.on {
            on_circuit(Level::Broken, say("ui.state.off"));
        } else if circuit.live {
            let rating = circuit.rating_ma.min(circuit.strip_ma).max(1);
            let percent = u64::from(circuit.peak_ma()) * 100 / u64::from(rating);
            if percent > LONG_PERCENT {
                let text = strings.with("ui.problems.circuit_busy", &percent.to_string());
                on_circuit(Level::Warning, text);
            }
        }
    }
    for (&id, load) in &power.devices {
        let key = match load.state {
            DeviceState::Running => continue,
            DeviceState::NoPower => "ui.state.no_power",
            DeviceState::SupplyOverload => "ui.state.supply_overload",
            DeviceState::Shed => "ui.state.shed",
            DeviceState::Booting => "ui.state.booting",
            // Switched off on purpose, while its owner's service is suspended.
            DeviceState::SwitchedOff => continue,
            // The heat is told of below, with the temperature.
            DeviceState::Overheated => continue,
        };
        list.gear(Level::Broken, id, say(key));
    }
    heat(&mut list, &power);
    hardware(&mut list);

    // The way to the internet, for whatever is running.
    for (id, gear) in plant.gear() {
        if gear.installed
            && gear.kind.is_device()
            && power.running(id)
            && !network.online.contains_key(&id)
        {
            let why = offline_reason(strings, world, &power, id);
            list.gear(Level::Broken, id, why);
        }
    }

    // What is slowed down.
    for (id, member) in business.members() {
        if business.faults_on(id).any(|(_, f)| !f.swapped) {
            list.gear(Level::Warning, id, say("ui.problems.dead_drive"));
        }
        let drives = plant.drives_in(world.registry, id);
        for (slot, part) in drives {
            let Some(media) = world.registry.drive.get(&part).map(|d| d.spec.item.media) else {
                continue;
            };
            // What is being seen to is not a problem any more.
            if business.replacement(id, slot).is_some()
                || business.faults_on(id).any(|(s, _)| s == slot)
            {
                continue;
            }
            let wear = plant.drive_wear(id, slot);
            let Some(alert) = business.drive_alert(media, &wear) else {
                continue;
            };
            let key = match alert {
                DriveAlert::Failing => "ui.problems.drive_failing",
                DriveAlert::Worn => "ui.problems.drive_worn",
            };
            let name = name_of(world.registry, &part);
            list.gear(Level::Warning, id, strings.with(key, name));
            if let Some(problem) = list.found.last_mut() {
                problem.goto = Goto::Drives(id);
            }
        }
        if business
            .replacements()
            .any(|(g, _, r)| g == id && r.stops_the_server())
        {
            list.gear(Level::Warning, id, say("ui.problems.cloning"));
        }
        if member.wired < member.nodes {
            let text = fill(
                strings,
                "ui.problems.nodes",
                &[&member.wired.to_string(), &member.nodes.to_string()],
            );
            list.gear(Level::Warning, id, text);
        }
        if let Some(load) = business.traffic().hosts.get(&id)
            && load.overloaded()
        {
            let text = fill(
                strings,
                "ui.problems.slow",
                &[
                    &load.cpu.to_string(),
                    &load.memory.to_string(),
                    &load.disk.to_string(),
                ],
            );
            list.gear(Level::Warning, id, text);
        }
    }
    for (&number, load) in &business.traffic().links {
        if load.peak_percent() > 100
            && let Some(link) = plant.link(number)
            && let Some(id) = link.a.gear().or_else(|| link.b.gear())
        {
            let other = if link.a.gear() == Some(id) {
                link.b
            } else {
                link.a
            };
            let text = fill(
                strings,
                "ui.problems.link_full",
                &[
                    &end_label(strings, game, other),
                    &load.peak_percent().to_string(),
                ],
            );
            list.gear(Level::Warning, id, text);
        }
    }
    // Switches and routers asked for more than they can switch.
    for (&id, load) in &business.traffic().devices {
        if load.peak_percent() > 100 && plant.capacity_limit(registry, id).is_some() {
            let percent = load.peak_percent().to_string();
            let text = strings.with("ui.problems.device_full", &percent);
            list.gear(Level::Warning, id, text);
        }
    }
    // Colocation on offer in a company with no router for what would arrive.
    if plant.router_rule()
        && !has_router(world, &network)
        && business
            .plans()
            .iter()
            .any(|p| p.terms.on_sale && p.terms.product == opendc_data::defs::ProductKind::Colo)
    {
        let text = say("ui.problems.colo_no_router");
        list.company(Level::Warning, Goto::Business(Tab::Plans), text);
    }
    let internet = business.traffic().internet;
    if internet.capacity_mbps > 0 && internet.peak_percent() > 100 {
        let text = say("ui.monitor.internet_full");
        list.company(Level::Warning, Goto::Window(Screen::Utilities), text);
    }

    // Servers that cost more than they bring in.
    for (id, gear) in plant.gear() {
        if !gear.installed || !matches!(gear.kind, Kind::Server { .. }) || !power.running(id) {
            continue;
        }
        let earnings = game.earnings(registry, &power, id);
        if earnings.other_work || earnings.net() >= Money::ZERO {
            continue;
        }
        let costs = money(earnings.costs());
        let text = if business.member(id).is_none() {
            strings.with("ui.problems.idle", &costs)
        } else if earnings.income == Money::ZERO {
            strings.with("ui.problems.unsold", &costs)
        } else {
            fill(
                strings,
                "ui.problems.loses",
                &[&money(earnings.income), &costs],
            )
        };
        list.gear(Level::Money, id, text);
    }

    // A move that something is in the way of. Cables on their way are not.
    for (_, moving) in game.moves() {
        if let Some(why) = moving.waiting
            && why != CommandError::WaitingForParts
        {
            list.found.push(Problem {
                level: Level::Warning,
                subject: moving.name.clone(),
                text: strings.with("ui.areas.waiting", &strings.get(why.key())),
                gear: None,
                goto: Goto::Moves,
            });
        }
    }

    // The business.
    let asking = business
        .clients()
        .filter(|c| c.state == ClientState::Requested)
        .count();
    if asking > 0 {
        let text = strings.with("ui.monitor.asking", &asking.to_string());
        list.company(Level::Warning, Goto::Business(Tab::Clients), text);
    }
    let behind = business
        .clients()
        .filter(|c| c.state == ClientState::Active && c.arrears.is_some())
        .count();
    if behind > 0 {
        let text = strings.with("ui.monitor.behind", &behind.to_string());
        list.company(Level::Money, Goto::Business(Tab::Clients), text);
    }
    for contract in business.contracts() {
        let (text, warn) = standing(world, strings, contract);
        if warn {
            list.found.push(Problem {
                level: Level::Warning,
                subject: contract.job.client.clone(),
                text,
                gear: None,
                goto: Goto::Business(Tab::Contracts),
            });
        }
    }
    let (cared, room) = business.care_load(registry);
    if cared > room {
        let text = fill(
            strings,
            "ui.problems.stretched",
            &[&cared.to_string(), &room.to_string()],
        );
        list.company(Level::Warning, Goto::Business(Tab::Staff), text);
    }
    let late = business.tickets().iter().filter(|t| t.late).count();
    if late > 0 {
        let text = strings.with("ui.monitor.late_tickets", &late.to_string());
        list.company(Level::Warning, Goto::Business(Tab::Tickets), text);
    }

    // Stable, so that within a level the order above stays.
    list.found.sort_by_key(|p| p.level);
    list.found
}
