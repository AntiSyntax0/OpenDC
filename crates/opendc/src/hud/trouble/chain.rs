//! The chain one piece of equipment depends on, link by link.

use opendc_data::defs::Service;
use opendc_sim::Money;
use opendc_sim::business::ClientState;
use opendc_sim::campus::Subscription;
use opendc_sim::plant::{
    Component, DeviceState, End, Gear, HeatStage, Kind, Link, Network, Place, Plant, PowerFlow,
    Single, Task, UnitState, device_inlets,
};

use super::super::World;
use super::super::business::offline_reason;
use super::super::words::{fill, name_of};
use crate::catalog::{bandwidth, money, quantity};
use crate::gear::{end_label, label_of, wait_label};
use crate::hud::rack::context::amps;
use crate::strings::Strings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Heading,
    Good,
    /// Where the chain breaks, or is strained.
    Bad,
    /// Worth knowing, and nothing wrong.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub mark: Mark,
    pub text: String,
}

struct Chain<'a> {
    world: &'a World<'a>,
    strings: &'a Strings,
    power: PowerFlow,
    network: Network,
    steps: Vec<Step>,
}

impl Chain<'_> {
    fn add(&mut self, mark: Mark, text: String) {
        self.steps.push(Step { mark, text });
    }

    fn said(&mut self, mark: Mark, key: &str) {
        let text = self.strings.get(key);
        self.add(mark, text);
    }

    fn with(&mut self, mark: Mark, key: &str, values: &[&str]) {
        let text = fill(self.strings, key, values);
        self.add(mark, text);
    }

    fn heading(&mut self, key: &str) {
        self.said(Mark::Heading, key);
    }

    fn name(&self, id: u32) -> String {
        label_of(self.strings, self.world.game, id)
    }

    /// Whether the thing is where it belongs, and if not, what it waits for.
    fn mounting(&mut self, id: u32, gear: &Gear) -> bool {
        if gear.installed {
            match gear.place {
                Place::Rack { rack, unit } => {
                    let rack = self.name(rack);
                    self.with(Mark::Good, "ui.why.in_rack", &[&rack, &unit.to_string()]);
                }
                Place::Side { rack, .. } => {
                    let rack = self.name(rack);
                    self.with(Mark::Good, "ui.why.on_side", &[&rack]);
                }
                _ => self.said(Mark::Good, "ui.why.installed"),
            }
            return true;
        }
        if gear.place == Place::Store {
            self.said(Mark::Bad, "ui.why.in_store");
        } else {
            let plant = self.world.game.plant();
            match plant.waits_for(self.world.game.campus(), Task::Install(id)) {
                Some(wait) => {
                    let wait = wait_label(self.strings, wait);
                    self.with(Mark::Bad, "ui.why.waiting", &[&wait]);
                }
                None => self.said(Mark::Bad, "ui.state.queued"),
            }
        }
        false
    }

    /// The power lines, whatever stands between them and a panel, and the
    /// panel.
    fn supply(&mut self, panel: Option<u32>) {
        let (registry, campus) = (self.world.registry, self.world.game.campus());
        let lines: Vec<(u32, &Subscription)> = campus
            .hookups()
            .filter_map(|(number, h)| Some((number, h.active.as_ref()?)))
            .filter(|(_, s)| s.service == Service::Power)
            .collect();
        let capacity = campus.capacity(Service::Power);
        let outage = lines.iter().any(|&(line, _)| campus.line_down(line));
        if campus.suspended() {
            self.said(Mark::Bad, "ui.status.cut_off");
        } else if outage {
            let mark = if capacity == 0 { Mark::Bad } else { Mark::Note };
            self.said(mark, "ui.why.outage");
        } else if capacity == 0 {
            self.said(Mark::Bad, "ui.why.no_utility");
        } else {
            let plan = lines
                .first()
                .and_then(|(_, s)| registry.utility_plan.get(&s.plan));
            let name = plan.map_or("?", |p| p.name.as_str());
            self.with(Mark::Good, "ui.why.utility", &[name, &capacity.to_string()]);
        }
        let panel = panel
            .and_then(|id| self.power.panel(id))
            .or_else(|| self.power.panels.first())
            .copied();
        let Some(panel) = panel else {
            self.said(Mark::Bad, "ui.why.no_panel");
            return;
        };
        self.feeders(panel.panel);
        let name = self.name(panel.panel);
        let tripped = self
            .world
            .game
            .plant()
            .item(panel.panel)
            .is_some_and(|g| g.main.tripped);
        if tripped {
            self.with(Mark::Bad, "ui.why.panel_tripped", &[&name]);
            return;
        }
        let peak = panel.phase_ma.into_iter().max().unwrap_or(0);
        let mark = if !panel.live || peak > panel.rating_ma {
            Mark::Bad
        } else {
            Mark::Good
        };
        let load = [amps(peak), amps(panel.rating_ma)];
        self.with(mark, "ui.why.panel", &[&name, &load[0], &load[1]]);
    }

    /// The units that feed a panel or a unit, from the source towards it.
    fn feeders(&mut self, to: u32) {
        let plant = self.world.game.plant();
        let mut found = Vec::new();
        let mut at = (to, 0);
        while found.len() < 8 {
            let end = End::PowerIn {
                gear: at.0,
                input: at.1,
            };
            let Some((_, link)) = plant.link_at(end).filter(|(_, l)| l.installed) else {
                break;
            };
            let End::PowerOut { gear } = link.a else {
                break;
            };
            let standby = plant.item(gear).is_some_and(|g| g.energy.standby);
            found.push(gear);
            at = (gear, u8::from(standby));
        }
        for id in found.into_iter().rev() {
            self.unit(id);
        }
    }

    /// How one piece of the power chain stands.
    fn unit(&mut self, id: u32) {
        let name = self.name(id);
        let Some(load) = self.power.units.get(&id).copied() else {
            self.with(Mark::Bad, "ui.why.unit_waiting", &[&name]);
            return;
        };
        let tripped = self
            .world
            .game
            .plant()
            .item(id)
            .is_some_and(|g| g.main.tripped);
        let state = crate::hud::power::unit_state(self.strings, self.world, id, &load);
        let mark = if tripped {
            Mark::Bad
        } else if load.live {
            Mark::Good
        } else {
            Mark::Note
        };
        self.with(mark, "ui.why.unit", &[&name, &state]);
    }

    /// The panel a strip is fed from.
    fn panel_feeding(&self, pdu: u32) -> Option<u32> {
        let (_, link) = self.world.game.plant().link_at(End::Input { pdu })?;
        match link.a {
            End::Breaker { panel, .. } => Some(panel),
            _ => None,
        }
    }

    /// The panel behind the first strip a device has a cord to.
    fn panel_of(&self, device: u32) -> Option<u32> {
        let plant = self.world.game.plant();
        plant.links().find_map(|(_, l)| match (l.a, l.b) {
            (End::Outlet { pdu, .. }, End::Inlet { gear, .. }) if gear == device => {
                self.panel_feeding(pdu)
            }
            _ => None,
        })
    }

    /// A power strip, from its feed to its own breaker.
    fn strip(&mut self, pdu: u32) {
        let plant = self.world.game.plant();
        let name = self.name(pdu);
        let Some(gear) = plant.item(pdu) else {
            return;
        };
        let circuit = self.power.circuits.get(&pdu).copied();
        let feed = circuit.and_then(|c| c.feed).and_then(|f| plant.link(f));
        match (circuit, feed) {
            (Some(circuit), Some(link)) => {
                let breaker = link.breaker.as_ref();
                let breaker = breaker.map_or("?", |b| name_of(self.world.registry, b));
                let (mark, key) = if !link.installed {
                    (Mark::Bad, "ui.why.feed_waiting")
                } else if !link.works() {
                    (Mark::Bad, "ui.why.feed_dead")
                } else if link.trip.tripped {
                    (Mark::Bad, "ui.why.feed_tripped")
                } else if !link.on {
                    (Mark::Bad, "ui.why.feed_off")
                } else {
                    (Mark::Good, "ui.why.feed")
                };
                self.with(mark, key, &[breaker, &name]);
                if !gear.installed {
                    self.with(Mark::Bad, "ui.why.strip_waiting", &[&name]);
                } else if gear.main.tripped {
                    self.with(Mark::Bad, "ui.why.strip_tripped", &[&name]);
                } else if circuit.live {
                    let rating = circuit.rating_ma.min(circuit.strip_ma);
                    let mark = if circuit.peak_ma() > rating {
                        Mark::Bad
                    } else {
                        Mark::Good
                    };
                    let load = [amps(circuit.peak_ma()), amps(rating)];
                    self.with(mark, "ui.why.strip", &[&name, &load[0], &load[1]]);
                }
            }
            _ => self.with(Mark::Bad, "ui.why.no_feed", &[&name]),
        }
    }

    /// Everything between the utility and a server or switch.
    fn power_of(&mut self, id: u32, gear: &Gear) {
        self.heading("ui.why.power");
        let panel = self.panel_of(id);
        self.supply(panel);
        let plant = self.world.game.plant();
        let inlets = device_inlets(self.world.registry, &gear.kind);
        let cords: Vec<(u8, &Link)> = plant
            .links()
            .filter_map(|(_, l)| match (l.a, l.b) {
                (End::Outlet { .. }, End::Inlet { gear, inlet }) if gear == id => Some((inlet, l)),
                _ => None,
            })
            .collect();
        let mut shown = Vec::new();
        for &(_, link) in &cords {
            if let End::Outlet { pdu, .. } = link.a
                && !shown.contains(&pdu)
            {
                shown.push(pdu);
                self.strip(pdu);
            }
        }
        for number in 0..inlets.len() {
            let supply = (number + 1).to_string();
            if u8::try_from(number).is_ok_and(|n| gear.health.known_dead(Component::Psu(n))) {
                self.with(Mark::Bad, "ui.health.supply_dead", &[&supply]);
                continue;
            }
            let cord = cords.iter().find(|(i, _)| usize::from(*i) == number);
            match cord {
                Some((_, link)) => {
                    let from = end_label(self.strings, self.world.game, link.a);
                    let (mark, key) = if link.installed && !link.works() {
                        (Mark::Bad, "ui.why.cord_dead")
                    } else if link.installed {
                        (Mark::Good, "ui.why.cord")
                    } else {
                        (Mark::Bad, "ui.why.cord_waiting")
                    };
                    self.with(mark, key, &[&supply, &from]);
                }
                None => {
                    // A second supply is a spare while another has a cord.
                    let mark = if cords.is_empty() {
                        Mark::Bad
                    } else {
                        Mark::Note
                    };
                    self.with(mark, "ui.why.no_cord", &[&supply]);
                }
            }
        }
        if let Some(load) = self.power.devices.get(&id).copied() {
            match load.state {
                DeviceState::Running => {
                    let draws = quantity("watts", load.watts.into());
                    self.with(Mark::Good, "ui.why.running", &[&draws]);
                }
                DeviceState::NoPower => self.said(Mark::Bad, "ui.state.no_power"),
                DeviceState::SupplyOverload => {
                    self.said(Mark::Bad, "ui.state.supply_overload");
                }
                DeviceState::Shed => self.said(Mark::Bad, "ui.state.shed"),
                DeviceState::Overheated => self.said(Mark::Bad, "ui.state.overheated"),
                DeviceState::Booting => self.said(Mark::Note, "ui.state.booting"),
                DeviceState::SwitchedOff => self.said(Mark::Note, "ui.why.colo_suspended"),
            }
        }
    }

    /// The air a machine takes in, and what that does to it.
    fn air_of(&mut self, gear: &Gear) {
        self.heading("ui.why.cooling");
        let climate = gear.climate;
        let air = crate::locale::temperature(climate.inlet);
        let mark = match climate.stage {
            HeatStage::Fine => Mark::Good,
            HeatStage::Warm | HeatStage::FastFans => Mark::Note,
            HeatStage::Throttled | HeatStage::Off => Mark::Bad,
        };
        if !crate::hud::health::readable(gear) && climate.stage <= HeatStage::Warm {
            self.said(Mark::Note, "ui.health.no_readings");
            return;
        }
        if climate.dry_plate {
            self.said(Mark::Bad, "ui.problem.dry_plate");
        }
        self.with(mark, crate::hud::cooling::stage_key(climate.stage), &[&air]);
        if gear.health.known_dead(Component::Fan) {
            self.said(Mark::Bad, "ui.health.fan_dead");
        }
        for (part, key) in [
            (Component::Dust, "ui.health.dusty"),
            (Component::Memory, "ui.health.memory_errors"),
            (Component::Cpu, "ui.health.cpu_errors"),
            (Component::Sag, "ui.health.supply_sags"),
        ] {
            if gear.health.known_dead(part) {
                self.said(Mark::Note, key);
            }
        }
    }

    /// What a fan or unit needs, and what it does.
    fn cooler(&mut self, id: u32, gear: &Gear) {
        let Some(role) = Plant::cooler_of(self.world.registry, gear).map(|u| u.role) else {
            return;
        };
        if role.takes_power() {
            self.heading("ui.why.power");
            let panel = self.panel_feeding(id);
            self.supply(panel);
            let load = self.power.coolers.get(&id).copied();
            if panel.is_none() {
                self.said(Mark::Bad, "ui.cooling.no_circuit");
            } else if load.is_some_and(|l| l.live) {
                self.said(Mark::Good, "ui.cooling.circuit_live");
            } else {
                self.said(Mark::Bad, "ui.cooling.circuit_dead");
            }
        }
        self.heading("ui.why.cooling");
        let climate = gear.climate;
        let mark = match climate.state {
            UnitState::NoPower
            | UnitState::NoLines
            | UnitState::NoFlow
            | UnitState::NoWater
            | UnitState::Broken => Mark::Bad,
            UnitState::Full | UnitState::Standby | UnitState::Off => Mark::Note,
            UnitState::Idle | UnitState::Working => Mark::Good,
        };
        self.said(
            mark,
            crate::hud::cooling::state_key_for(role, climate.state),
        );
        let doing = crate::hud::cooling::doing(self.strings, role, climate);
        self.add(Mark::Note, doing);
    }

    /// The way to the internet, or where it stops.
    fn network_of(&mut self, id: u32) {
        self.heading("ui.why.network");
        let game = self.world.game;
        let plant = game.plant();
        if let Some(&speed) = self.network.online.get(&id) {
            let mut at = Some(id);
            // The way is never longer than the switches there are.
            for _ in 0..64 {
                let Some(here) = at else {
                    break;
                };
                let Some(&(cable, next)) = self.network.toward.get(&here) else {
                    break;
                };
                let Some(link) = plant.link(cable) else {
                    break;
                };
                let far = if link.a.gear() == Some(here) {
                    link.b
                } else {
                    link.a
                };
                let speed = self.network.links.get(&cable).copied().unwrap_or(0);
                let from = self.name(here);
                let to = end_label(self.strings, game, far);
                let load = game.business().traffic().links.get(&cable).copied();
                let mark = if load.is_some_and(|l| l.peak_percent() > 100) {
                    Mark::Bad
                } else {
                    Mark::Good
                };
                let speed = bandwidth(speed.into());
                self.with(mark, "ui.why.hop", &[&from, &to, &speed]);
                let registry = self.world.registry;
                let device = next.filter(|&d| plant.capacity_limit(registry, d).is_some());
                if let Some(device) = device
                    && let Some(load) = game.business().traffic().devices.get(&device)
                    && load.peak_percent() > 100
                {
                    let name = self.name(device);
                    let percent = load.peak_percent().to_string();
                    self.with(Mark::Bad, "ui.why.device_full", &[&name, &percent]);
                }
                at = next;
            }
            let speed = bandwidth(speed.into());
            self.with(Mark::Good, "ui.why.online", &[&speed]);
            let internet = game.business().traffic().internet;
            if internet.capacity_mbps > 0 && internet.peak_percent() > 100 {
                self.said(Mark::Bad, "ui.monitor.internet_full");
            }
            self.backups_of(id);
            self.jobs_of(id);
            return;
        }
        for (number, link) in plant.links() {
            let (here, there) = match (link.a, link.b) {
                (End::Net { gear, .. }, _) if gear == id => (link.a, link.b),
                (_, End::Net { gear, .. }) if gear == id => (link.b, link.a),
                _ => continue,
            };
            let ends = [
                end_label(self.strings, game, here),
                end_label(self.strings, game, there),
            ];
            let speed = self.network.links.get(&number).copied();
            let (mark, state) = if !link.installed {
                (Mark::Bad, self.strings.get("ui.why.cable_waiting"))
            } else if let Some(speed) = speed {
                let speed = bandwidth(speed.into());
                (Mark::Good, self.strings.with("ui.state.link_up", &speed))
            } else {
                (Mark::Bad, self.strings.get("ui.why.no_link"))
            };
            self.with(mark, "ui.why.cable", &[&ends[0], &ends[1], &state]);
        }
        let why = offline_reason(self.strings, self.world, &self.power, id);
        self.add(Mark::Bad, why);
        self.vlan_fault_of(id);
    }

    /// What VLANs keep a machine off the network, with the numbers.
    fn vlan_fault_of(&mut self, id: u32) {
        let Some(&fault) = self.network.vlan_faults.get(&id) else {
            return;
        };
        let (game, strings) = (self.world.game, self.strings);
        let plant = game.plant();
        let label = |n| crate::hud::rack::vlans::label(strings, plant, n);
        match fault {
            opendc_sim::plant::VlanFault::Wrong { has, wants } => {
                self.with(
                    Mark::Note,
                    "ui.why.vlan_wrong",
                    &[&label(has), &label(wants)],
                );
            }
            opendc_sim::plant::VlanFault::NoAddress { vlan, room } => {
                self.with(
                    Mark::Note,
                    "ui.why.no_address",
                    &[&label(vlan), &room.to_string()],
                );
            }
            opendc_sim::plant::VlanFault::Conflict { vlan, with } => {
                self.with(
                    Mark::Note,
                    "ui.why.address_clash",
                    &[&label(vlan), &label(with)],
                );
            }
            opendc_sim::plant::VlanFault::Denied { device, rule } => {
                let name = plant
                    .item(device)
                    .map(|g| crate::gear::label(strings, g))
                    .unwrap_or_default();
                let rules = plant.rules_of(device);
                let line = rules.get(usize::from(rule)).map_or_else(String::new, |&r| {
                    crate::hud::rules::rule_line(strings, plant, usize::from(rule), r)
                });
                self.with(Mark::Note, "ui.why.rule_denied", &[&name, &line]);
            }
            opendc_sim::plant::VlanFault::PoolFull { vlan, size } => {
                self.with(
                    Mark::Note,
                    "ui.why.pool_full",
                    &[&label(vlan), &size.to_string()],
                );
            }
            opendc_sim::plant::VlanFault::SameAddress { vlan, with } => match with {
                Some(other) => {
                    let name = plant
                        .item(other)
                        .map(|g| crate::gear::label(strings, g))
                        .unwrap_or_default();
                    self.with(Mark::Note, "ui.why.same_address", &[&label(vlan), &name]);
                }
                None => self.with(Mark::Note, "ui.why.address_in_pool", &[&label(vlan)]),
            },
            opendc_sim::plant::VlanFault::OutsideBlock { vlan } => {
                self.with(Mark::Note, "ui.why.outside_block", &[&label(vlan)]);
            }
            opendc_sim::plant::VlanFault::Blocked { cable, vlan } => {
                let Some(link) = plant.link(cable) else {
                    return;
                };
                let ends = [link.a, link.b].map(|end| end_label(strings, game, end));
                self.with(
                    Mark::Note,
                    "ui.why.vlan_blocked",
                    &[&ends[0], &ends[1], &label(vlan)],
                );
            }
        }
    }

    /// What the way to the internet could not do without.
    fn backups_of(&mut self, id: u32) {
        self.heading("ui.why.backup");
        let (registry, game) = (self.world.registry, self.world.game);
        let plant = game.plant();
        let singles = plant.single_points(registry, game.campus(), &self.power, &self.network, id);
        if singles.is_empty() {
            self.said(Mark::Good, "ui.why.backed");
        }
        for single in singles {
            match single {
                Single::Device(device) => {
                    let name = self.name(device);
                    self.with(Mark::Note, "ui.why.only_device", &[&name]);
                }
                Single::Cable(cable) => {
                    let Some(link) = plant.link(cable) else {
                        continue;
                    };
                    let ends = [link.a, link.b].map(|end| end_label(self.strings, game, end));
                    self.with(Mark::Note, "ui.why.only_cable", &[&ends[0], &ends[1]]);
                }
                Single::Provider(provider) => {
                    let name = name_of(registry, &provider).to_owned();
                    self.with(Mark::Note, "ui.why.only_provider", &[&name]);
                }
            }
        }
    }

    /// The nightly copies to and from a server.
    fn jobs_of(&mut self, id: u32) {
        let business = self.world.game.business();
        let jobs: Vec<_> = business
            .backup_jobs()
            .iter()
            .filter(|j| j.from == id || j.to == id)
            .copied()
            .collect();
        for job in jobs {
            let other = self.name(if job.from == id { job.to } else { job.from });
            let key = if job.from == id {
                "ui.why.job_to"
            } else {
                "ui.why.job_from"
            };
            let left = (job.left_mb / 1000).to_string();
            let port = bandwidth(job.port_mbps.into());
            self.with(Mark::Note, key, &[&left, &other, &port]);
        }
    }

    /// What a server does, and what slows it.
    fn work_of(&mut self, id: u32) {
        self.heading("ui.why.work");
        let business = self.world.game.business();
        let Some(member) = business.member(id).copied() else {
            self.said(Mark::Bad, "ui.why.no_pool");
            return;
        };
        let pool = business.pool(member.pool).map_or("?", |p| p.name.as_str());
        self.with(Mark::Good, "ui.why.pool", &[pool]);
        if member.install_left > 0 {
            let left = member.install_left.to_string();
            self.with(Mark::Note, "ui.why.installing", &[&left]);
        }
        let clients = business
            .hosted(id)
            .filter(|c| c.state == ClientState::Active)
            .count();
        let units = business.contract_units_on(id);
        self.with(
            Mark::Note,
            "ui.why.serves",
            &[&clients.to_string(), &units.to_string()],
        );
        if business.faults_on(id).any(|(_, f)| !f.swapped) {
            self.said(Mark::Bad, "ui.problems.dead_drive");
        }
        if business
            .replacements()
            .any(|(g, _, r)| g == id && r.stops_the_server())
        {
            self.said(Mark::Bad, "ui.problems.cloning");
        }
        if member.wired < member.nodes {
            let (wired, nodes) = (member.wired.to_string(), member.nodes.to_string());
            self.with(Mark::Bad, "ui.problems.nodes", &[&wired, &nodes]);
        }
        if let Some(load) = business.traffic().hosts.get(&id).copied() {
            let figures = [load.cpu, load.memory, load.disk].map(|f| f.to_string());
            let (mark, key) = if load.overloaded() {
                (Mark::Bad, "ui.problems.slow")
            } else {
                (Mark::Good, "ui.why.load")
            };
            self.with(mark, key, &[&figures[0], &figures[1], &figures[2]]);
        }
    }

    /// What a server earns against what it costs.
    fn money_of(&mut self, id: u32) {
        self.heading("ui.why.money");
        let earnings = self
            .world
            .game
            .earnings(self.world.registry, &self.power, id);
        self.with(Mark::Note, "ui.why.income", &[&money(earnings.income)]);
        let costs = [earnings.power, earnings.licences, earnings.addons].map(money);
        self.with(
            Mark::Note,
            "ui.why.costs",
            &[&costs[0], &costs[1], &costs[2]],
        );
        if earnings.other_work {
            self.said(Mark::Note, "ui.why.other_work");
        }
        let net = earnings.net();
        if net >= Money::ZERO {
            self.with(Mark::Good, "ui.why.earns", &[&money(net)]);
        } else if !earnings.other_work {
            let short = money(Money::ZERO.minus(net));
            self.with(Mark::Bad, "ui.why.short", &[&short]);
        }
    }

    fn rack(&mut self, id: u32) {
        let plant = self.world.game.plant();
        let mounted: Vec<(u32, bool, bool)> = plant
            .mounted(id)
            .map(|(number, g)| (number, g.installed, g.kind.is_device()))
            .collect();
        self.heading("ui.why.in_this_rack");
        if mounted.is_empty() {
            self.said(Mark::Note, "ui.why.rack_empty");
        }
        for (number, installed, device) in mounted {
            let name = self.name(number);
            if !installed {
                self.with(Mark::Bad, "ui.why.gear_waiting", &[&name]);
            } else if !device {
                self.with(Mark::Good, "ui.why.gear_in", &[&name]);
            } else if !self.power.running(number) {
                self.with(Mark::Bad, "ui.why.gear_off", &[&name]);
            } else if !self.network.online.contains_key(&number) {
                self.with(Mark::Bad, "ui.why.gear_offline", &[&name]);
            } else {
                self.with(Mark::Good, "ui.why.gear_fine", &[&name]);
            }
        }
    }

    fn panel(&mut self, id: u32) {
        self.heading("ui.why.power");
        self.supply(Some(id));
        self.heading("ui.why.circuits");
        let feeds: Vec<u32> = self
            .world
            .game
            .plant()
            .links()
            .filter_map(|(_, l)| match (l.a, l.b) {
                (End::Breaker { panel, .. }, End::Input { pdu }) if panel == id => Some(pdu),
                _ => None,
            })
            .collect();
        if feeds.is_empty() {
            self.said(Mark::Note, "ui.why.no_circuits");
        }
        for pdu in feeds {
            self.strip(pdu);
        }
    }
}

/// What a piece of equipment depends on, from the source towards it.
pub fn chain(world: &World<'_>, strings: &Strings, id: u32) -> Vec<Step> {
    let Some(gear) = world.game.plant().item(id) else {
        return Vec::new();
    };
    let mut chain = Chain {
        world,
        strings,
        power: world.game.power_flow(world.registry),
        network: world.game.network(world.registry),
        steps: Vec::new(),
    };
    let there = chain.mounting(id, gear);
    match &gear.kind {
        Kind::Server { .. } => {
            chain.power_of(id, gear);
            if there {
                chain.air_of(gear);
                chain.network_of(id);
                chain.work_of(id);
                chain.money_of(id);
            }
        }
        Kind::Switch(_) | Kind::Chassis(_) | Kind::Client(_) => {
            chain.power_of(id, gear);
            if there {
                chain.network_of(id);
            }
        }
        Kind::Pdu(_) => {
            chain.heading("ui.why.power");
            let panel = chain.panel_feeding(id);
            chain.supply(panel);
            chain.strip(id);
        }
        Kind::Unit(_) => {
            chain.heading("ui.why.power");
            chain.feeders(id);
            chain.unit(id);
        }
        Kind::Panel(_) => chain.panel(id),
        Kind::Rack(_) => chain.rack(id),
        Kind::Cooler(_) => {
            if there {
                chain.cooler(id, gear);
            }
        }
    }
    chain.steps
}
