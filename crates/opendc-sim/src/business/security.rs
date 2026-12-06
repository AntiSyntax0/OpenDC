//! Attacks on clients, break-ins on servers and switches, holes found in the
//! software of switches, routers and servers, and clients whose machines send
//! out abuse.
//!
//! An attack floods one client. A firewall or router between them and the
//! internet filters some of it out; with filtering switched on for them, and
//! enough of it on the way, they stay up. Without that, the owner may cut
//! their address off the internet, which takes them off for its length but
//! spares everyone else. Otherwise the flood slows every client.

use std::collections::BTreeSet;

use opendc_data::defs::ProductKind;
use serde::{Deserialize, Serialize};

use super::{Business, Client, ClientState, Event, Ground, Leaving};
use crate::plant::{Hole, Network, Plant};
use crate::{CommandError as E, Complexity, Money};

/// What switching filtering on for a client costs a day, in hundredths.
pub const FILTER_FEE_CENTS_A_DAY: i64 = 30;
/// The chance in a thousand each day that an attack begins, besides one more
/// for each [`ATTACK_POINTS`] points of reputation, up to
/// [`MOST_ATTACK_CHANCE`].
const ATTACK_CHANCE: u32 = 3;
const ATTACK_POINTS: u32 = 100;
const MOST_ATTACK_CHANCE: u32 = 30;
/// How big an attack is, in Mb/s: this, and this for each point of reputation.
/// A first router filters what comes at a company of the first level or two.
const ATTACK_BASE_MBPS: u32 = 200;
const ATTACK_MBPS_A_POINT: u32 = 1;
/// The chance in a thousand each day that a hole is found.
const HOLE_CHANCE: u32 = 12;
/// How many days there are to patch a hole before it is used.
pub const HOLE_DAYS: u32 = 7;
/// What a device broken into costs in reputation, in thousandths of a point,
/// and the most devices that are counted in a day.
const BREACH_LOSS: i64 = 4000;
const MOST_BREACHES: usize = 3;
/// The chance in a thousand each day that a hole is found in a server
/// operating system that a pool runs.
const SERVER_HOLE_CHANCE: u32 = 10;
/// How long a server is down while it is patched, in minutes.
pub const SERVER_PATCH_MINUTES: u8 = 15;
/// The chance in a thousand each day that someone tries to break into a
/// server or switch, besides one more for each twenty points of reputation,
/// up to [`MOST_INTRUSION_CHANCE`].
const INTRUSION_CHANCE: u32 = 2;
const MOST_INTRUSION_CHANCE: u32 = 15;
/// For its first days a company is too new to be noticed: no hole is found
/// in a server's system and nobody tries to break in. Holes in switches and
/// routers come as they always did.
const QUIET_DAYS: u32 = 90;
/// What a break-in costs in reputation, in thousandths of a point, and how
/// long the equipment is down while it is cleaned up, in minutes.
const INTRUSION_LOSS: i64 = 3000;
pub const INTRUSION_MINUTES: u8 = 30;
/// The purposes of the security dice that came with servers' holes and
/// break-ins. Those before them keep their numbers.
const SALT_SERVER_HOLE: u64 = 10;
const SALT_SERVER_HOLE_PICK: u64 = 11;
const SALT_INTRUSION: u64 = 12;
const SALT_INTRUSION_PICK: u64 = 13;
/// The chance in ten thousand each day that a client's machines send abuse.
const ABUSE_CHANCE: u32 = 2;
/// What a day of abuse costs in reputation, and the days the provider waits
/// before cutting the client off.
const ABUSE_LOSS: i64 = 2000;
pub const ABUSE_DAYS: u8 = 5;

/// An attack under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attack {
    pub client: u32,
    pub mbps: u32,
    pub days_left: u8,
    /// The client's address is cut off the internet, by the owner.
    pub null_route: bool,
}

/// What an attack does to those it reaches, this minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// Who is off the network.
    pub down: Option<u32>,
    /// Whether everyone else is slowed.
    pub slows_all: bool,
}

/// The machine of a client that attacks are aimed at, and abuse comes from.
pub(super) fn machine_of(plant: &Plant, client: &Client) -> Option<u32> {
    match client.terms.product {
        ProductKind::Colo => plant.client_gear(client.number).map(|(id, _)| id).next(),
        _ => client.host,
    }
}

/// A number from 0 up to but not including `below`, which depends only on
/// the game's seed, the day and what it is for. The game's own dice are left
/// alone, so that what is rolled for here changes nothing else.
pub(crate) fn dice(seed: u64, day: u32, salt: u64, below: u32) -> u32 {
    let mut z = seed
        .wrapping_add(u64::from(day).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(salt.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 11) % u64::from(below.max(1))) as u32
}

impl Business {
    pub(super) fn roll(&self, salt: u64, below: u32) -> u32 {
        dice(self.security_seed, self.day, salt, below)
    }

    /// Starts an attack, for tests.
    #[doc(hidden)]
    pub fn pretend_attack(&mut self, client: u32, mbps: u32, days: u8) {
        self.attack = Some(Attack {
            client,
            mbps,
            days_left: days,
            null_route: false,
        });
    }

    /// Finds a hole in the maker's own software, for tests.
    #[doc(hidden)]
    pub fn pretend_hole(&mut self, deadline_in: u32) -> u32 {
        self.hole_numbers += 1;
        self.holes.push(Hole {
            number: self.hole_numbers,
            software: None,
            found: self.day,
            deadline: self.day + deadline_in,
        });
        self.hole_numbers
    }

    /// Finds a hole in a server operating system, for tests.
    #[doc(hidden)]
    pub fn pretend_server_hole(&mut self, system: opendc_data::Id, deadline_in: u32) -> u32 {
        self.hole_numbers += 1;
        self.holes.push(Hole {
            number: self.hole_numbers,
            software: Some(system),
            found: self.day,
            deadline: self.day + deadline_in,
        });
        self.hole_numbers
    }

    /// Has a client's machines send abuse, for tests.
    #[doc(hidden)]
    pub fn pretend_abuse(&mut self, client: u32) {
        self.abuse.insert(client, 0);
    }

    pub fn attack(&self) -> Option<Attack> {
        self.attack
    }

    /// The holes found that are not yet closed or used.
    pub fn holes(&self) -> &[Hole] {
        &self.holes
    }

    /// Whether filtering is on for a client.
    pub fn is_filtered(&self, client: u32) -> bool {
        self.filtered.contains(&client)
    }

    /// The clients whose machines are sending abuse, with the days so far.
    pub fn abuse(&self) -> impl Iterator<Item = (u32, u8)> + '_ {
        self.abuse.iter().map(|(&c, &d)| (c, d))
    }

    /// What the attack on a client meets on its way, in Mb/s.
    pub fn filtering_of(
        &self,
        plant: &Plant,
        registry: &opendc_data::Registry,
        network: &Network,
        client: u32,
    ) -> u64 {
        self.client(client)
            .and_then(|c| machine_of(plant, c))
            .map_or(0, |gear| plant.filtering_for(registry, network, gear))
    }

    /// What the attack under way does now.
    pub fn reach(
        &self,
        plant: &Plant,
        registry: &opendc_data::Registry,
        network: &Network,
    ) -> Reach {
        let Some(attack) = self.attack else {
            return Reach::default();
        };
        if attack.null_route {
            return Reach {
                down: Some(attack.client),
                slows_all: false,
            };
        }
        let held = self.levels.network == Complexity::Technician
            || self.filtered.contains(&attack.client)
            || self.managed_protects(registry, plant, network, attack.client);
        let enough =
            self.filtering_of(plant, registry, network, attack.client) >= u64::from(attack.mbps);
        if held && enough {
            Reach::default()
        } else {
            Reach {
                down: Some(attack.client),
                slows_all: true,
            }
        }
    }

    pub(crate) fn set_filtered(&mut self, client: u32, on: bool) -> Result<(), E> {
        if self.levels.network == Complexity::Technician {
            return Err(E::NetworkNotEngineer);
        }
        let known = self
            .client(client)
            .is_some_and(|c| matches!(c.state, ClientState::Setup | ClientState::Active));
        if !known {
            return Err(E::UnknownClient);
        }
        if self.filtered.contains(&client) == on {
            return Err(E::NothingToDo);
        }
        if on {
            self.filtered.insert(client);
        } else {
            self.filtered.remove(&client);
        }
        Ok(())
    }

    pub(crate) fn set_null_route(&mut self, client: u32, on: bool) -> Result<(), E> {
        if self.levels.network == Complexity::Technician {
            return Err(E::NetworkNotEngineer);
        }
        match &mut self.attack {
            Some(attack) if attack.client == client => {
                if attack.null_route == on {
                    return Err(E::NothingToDo);
                }
                attack.null_route = on;
                Ok(())
            }
            _ => Err(E::NotUnderAttack),
        }
    }

    /// Closes the holes found in a switch or router, which restarts it.
    pub(crate) fn patch_device(&mut self, ground: &mut Ground<'_>, gear: u32) -> Result<(), E> {
        if self.levels.network == Complexity::Technician {
            return Err(E::NetworkNotEngineer);
        }
        if ground.plant.item(gear).is_none() {
            return Err(E::NoSuchGear);
        }
        let open = self.open_holes(ground.plant, gear);
        if open.is_empty() {
            return Err(E::NothingToDo);
        }
        self.close_holes(ground, gear, &open);
        Ok(())
    }

    /// The operating system of a server in a pool.
    pub fn server_os(&self, gear: u32) -> Option<&opendc_data::Id> {
        let member = self.member(gear)?;
        self.pool(member.pool).map(|p| &p.system)
    }

    /// The holes found that are open in a switch, router or server.
    pub fn open_holes(&self, plant: &Plant, gear: u32) -> Vec<u32> {
        let mut open = plant.open_holes(gear, &self.holes);
        if let (Some(system), Some(item)) = (self.server_os(gear), plant.item(gear))
            && !item.kind.is_switch()
        {
            open.extend(
                self.holes
                    .iter()
                    .filter(|h| h.software.as_ref() == Some(system))
                    .filter(|h| !item.patched.contains(&h.number))
                    .map(|h| h.number),
            );
        }
        open
    }

    /// Closes holes in a device, which restarts it: a server for longer.
    fn close_holes(&self, ground: &mut Ground<'_>, gear: u32, holes: &[u32]) {
        ground.plant.patch(ground.registry, gear, holes);
        if ground.plant.item(gear).is_some_and(|g| !g.kind.is_switch()) {
            ground.plant.set_restart(gear, SERVER_PATCH_MINUTES);
        }
    }

    /// The day's turn of attacks, holes, abuse and fees. Called before the
    /// day's verdicts.
    pub(super) fn security_day(&mut self, ground: &mut Ground<'_>) {
        let power = ground.plant.power_flow(ground.registry, ground.campus);
        let network = ground.plant.network(ground.registry, ground.campus, &power);
        self.attacks_today(ground);
        self.holes_today(ground, &network);
        self.intrusions_today(ground, &network);
        self.abuse_today(ground, &network);
        self.pay_filters(ground);
        self.firewall_day(ground, &network);
    }

    fn attacks_today(&mut self, ground: &mut Ground<'_>) {
        if let Some(mut attack) = self.attack.take() {
            attack.days_left = attack.days_left.saturating_sub(1);
            if attack.days_left == 0 || self.client(attack.client).is_none() {
                if let Some(c) = self.client(attack.client) {
                    let (who, plan) = (c.name.clone(), c.terms.name.clone());
                    self.tell(ground.date, &who, &plan, Event::AttackEnded);
                }
            } else {
                self.attack = Some(attack);
            }
            return;
        }
        let points = self.reputation();
        let chance = (ATTACK_CHANCE + points / ATTACK_POINTS).min(MOST_ATTACK_CHANCE);
        let targets: Vec<u32> = self
            .clients
            .values()
            .filter(|c| c.state == ClientState::Active)
            .filter(|c| machine_of(ground.plant, c).is_some())
            .map(|c| c.number)
            .collect();
        if targets.is_empty() || self.roll(1, 1000) >= chance {
            return;
        }
        let client = targets[self.roll(2, targets.len() as u32) as usize];
        let size = (ATTACK_BASE_MBPS + points.saturating_mul(ATTACK_MBPS_A_POINT))
            .saturating_mul(50 + self.roll(3, 101))
            / 100;
        let days = 1 + self.roll(4, 3) as u8;
        self.attack = Some(Attack {
            client,
            mbps: size,
            days_left: days,
            null_route: false,
        });
        let c = &self.clients[&client];
        let (who, plan) = (c.name.clone(), format!("{}", size));
        self.tell(ground.date, &who, &plan, Event::AttackBegan);
    }

    fn holes_today(&mut self, ground: &mut Ground<'_>, network: &Network) {
        let day = self.day;
        // At the technician's level, holes are closed out of sight.
        if self.levels.network == Complexity::Technician {
            let gear: Vec<u32> = ground.plant.gear().map(|(id, _)| id).collect();
            for id in gear {
                let open = self.open_holes(ground.plant, id);
                if !open.is_empty() {
                    self.close_holes(ground, id, &open);
                }
            }
        }
        // Holes whose time is up are used on what is still open.
        let mut broken = 0;
        let (due, rest): (Vec<Hole>, Vec<Hole>) = std::mem::take(&mut self.holes)
            .into_iter()
            .partition(|h| h.deadline <= day);
        self.holes = rest;
        for hole in &due {
            let open: Vec<u32> = ground
                .plant
                .gear()
                .filter(|(_, g)| g.installed)
                .map(|(id, _)| id)
                .filter(|&id| self.hole_open_in(ground.plant, id, hole))
                .filter(|&id| !ground.plant.is_shielded(ground.registry, network, id))
                .collect();
            for id in open {
                broken += 1;
                ground.plant.patch(ground.registry, id, &[hole.number]);
                if ground.plant.item(id).is_some_and(|g| !g.kind.is_switch()) {
                    ground.plant.set_restart(id, INTRUSION_MINUTES);
                }
            }
        }
        if broken > 0 {
            self.credit(-BREACH_LOSS * broken.min(MOST_BREACHES) as i64);
            self.tell(ground.date, "", &broken.to_string(), Event::Breach);
        }
        let still: BTreeSet<u32> = self.holes.iter().map(|h| h.number).collect();
        ground.plant.forget_holes(&still);
        self.server_holes_today(ground);
        // A new one may be found, in what some device runs.
        if self.roll(5, 1000) >= HOLE_CHANCE {
            return;
        }
        let mut software: Vec<(Option<opendc_data::Id>, u32)> = Vec::new();
        for (id, gear) in ground.plant.gear() {
            let Some(software_in_use) = ground.plant.software_of(id) else {
                continue;
            };
            if !gear.installed || software.iter().any(|(s, _)| s.as_ref() == software_in_use) {
                continue;
            }
            let weight = software_in_use
                .and_then(|os| ground.registry.net_os.get(os))
                .map_or(opendc_data::defs::MAKERS_WEAKNESS_PERCENT, |os| {
                    os.spec.weakness_percent
                });
            software.push((software_in_use.cloned(), u32::from(weight)));
        }
        let total: u32 = software.iter().map(|(_, w)| w).sum();
        if total == 0 {
            return;
        }
        let mut pick = self.roll(6, total);
        let found = software
            .into_iter()
            .find(|(_, w)| {
                if pick < *w {
                    true
                } else {
                    pick -= w;
                    false
                }
            })
            .map(|(s, _)| s);
        let Some(software) = found else {
            return;
        };
        self.hole_numbers += 1;
        let name = software
            .as_ref()
            .and_then(|os| ground.registry.name_of(os))
            .unwrap_or_default()
            .to_owned();
        self.holes.push(Hole {
            number: self.hole_numbers,
            software,
            found: day,
            deadline: day + HOLE_DAYS,
        });
        let event = if name.is_empty() {
            Event::HoleFoundMakers
        } else {
            Event::HoleFound
        };
        self.tell(ground.date, "", &name, event);
    }

    /// Whether one hole is open in a device: in its own software, or in the
    /// system of the pool a server is in.
    fn hole_open_in(&self, plant: &Plant, gear: u32, hole: &Hole) -> bool {
        let Some(item) = plant.item(gear) else {
            return false;
        };
        if item.patched.contains(&hole.number) {
            return false;
        }
        if item.kind.is_switch() {
            plant.open_holes(gear, std::slice::from_ref(hole)) == [hole.number]
        } else {
            hole.software.is_some() && self.server_os(gear) == hole.software.as_ref()
        }
    }

    /// A hole may be found in an operating system that a pool's servers run.
    /// It rolls dice of its own, so that the holes of switches and routers
    /// come as they did.
    fn server_holes_today(&mut self, ground: &mut Ground<'_>) {
        if self.day < QUIET_DAYS || self.roll(SALT_SERVER_HOLE, 1000) >= SERVER_HOLE_CHANCE {
            return;
        }
        let mut systems: Vec<(opendc_data::Id, u32)> = Vec::new();
        for (id, gear) in ground.plant.gear() {
            if !gear.installed {
                continue;
            }
            let Some(system) = self.server_os(id) else {
                continue;
            };
            if systems.iter().any(|(s, _)| s == system) {
                continue;
            }
            let weight = ground
                .registry
                .os
                .get(system)
                .map_or(100, |os| os.spec.weakness_percent);
            systems.push((system.clone(), u32::from(weight)));
        }
        let total: u32 = systems.iter().map(|(_, w)| w).sum();
        if total == 0 {
            return;
        }
        let mut pick = self.roll(SALT_SERVER_HOLE_PICK, total);
        let Some((system, _)) = systems.into_iter().find(|(_, w)| {
            if pick < *w {
                true
            } else {
                pick -= w;
                false
            }
        }) else {
            return;
        };
        self.hole_numbers += 1;
        let name = ground
            .registry
            .name_of(&system)
            .unwrap_or_default()
            .to_owned();
        self.holes.push(Hole {
            number: self.hole_numbers,
            software: Some(system),
            found: self.day,
            deadline: self.day + HOLE_DAYS,
        });
        self.tell(ground.date, "", &name, Event::HoleFoundServers);
    }

    /// Someone may try to break into a server or a switch. A router or
    /// firewall on its guard in front of it keeps them out.
    fn intrusions_today(&mut self, ground: &mut Ground<'_>, network: &Network) {
        let chance = (INTRUSION_CHANCE + self.reputation() / 20).min(MOST_INTRUSION_CHANCE);
        if self.day < QUIET_DAYS || self.roll(SALT_INTRUSION, 1000) >= chance {
            return;
        }
        let targets: Vec<u32> = ground
            .plant
            .gear()
            .filter(|(_, g)| g.installed)
            .filter(|(_, g)| {
                g.kind.is_switch() || matches!(g.kind, crate::plant::Kind::Server { .. })
            })
            .map(|(id, _)| id)
            .filter(|&id| network.online.contains_key(&id))
            .collect();
        if targets.is_empty() {
            return;
        }
        let target = targets[self.roll(SALT_INTRUSION_PICK, targets.len() as u32) as usize];
        self.intrude(ground, network, target);
    }

    /// Someone tries to break into a server or switch.
    pub(crate) fn intrude(&mut self, ground: &mut Ground<'_>, network: &Network, target: u32) {
        let name = ground
            .plant
            .item(target)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        if ground.plant.is_shielded(ground.registry, network, target) {
            self.tell(ground.date, "", &name, Event::IntrusionBlocked);
            return;
        }
        self.credit(-INTRUSION_LOSS);
        ground.plant.set_restart(target, INTRUSION_MINUTES);
        self.tell(ground.date, "", &name, Event::Intrusion);
    }

    fn abuse_today(&mut self, ground: &mut Ground<'_>, network: &Network) {
        let numbers: Vec<u32> = self
            .clients
            .values()
            .filter(|c| c.state == ClientState::Active)
            .map(|c| c.number)
            .collect();
        for number in numbers {
            let Some(client) = self.client(number) else {
                continue;
            };
            let Some(gear) = machine_of(ground.plant, client) else {
                continue;
            };
            let (who, plan) = (client.name.clone(), client.terms.name.clone());
            let shielded = ground.plant.is_shielded(ground.registry, network, gear)
                || self.managed_protects(ground.registry, ground.plant, network, number);
            match self.abuse.get(&number).copied() {
                Some(days) if shielded => {
                    self.abuse.remove(&number);
                    self.tell(ground.date, &who, &plan, Event::AbuseBlocked);
                    let _ = days;
                }
                Some(days) => {
                    self.credit(-ABUSE_LOSS);
                    if days + 1 >= ABUSE_DAYS {
                        self.abuse.remove(&number);
                        self.leave(ground, number, Leaving::Dropped);
                    } else {
                        self.abuse.insert(number, days + 1);
                    }
                }
                None if self.roll(100 + u64::from(number), 10_000) < ABUSE_CHANCE => {
                    if shielded {
                        self.tell(ground.date, &who, &plan, Event::AbuseBlocked);
                    } else {
                        self.abuse.insert(number, 0);
                        self.tell(ground.date, &who, &plan, Event::AbuseBegan);
                    }
                }
                None => {}
            }
        }
        self.abuse.retain(|c, _| self.clients.contains_key(c));
    }

    fn pay_filters(&mut self, ground: &mut Ground<'_>) {
        self.filtered.retain(|c| self.clients.contains_key(c));
        let fee = Money::from_cents(FILTER_FEE_CENTS_A_DAY * self.filtered.len() as i64);
        if fee > Money::ZERO {
            ground.company.cash = ground.company.cash.minus(fee);
            self.record_licences(fee);
        }
    }
}
