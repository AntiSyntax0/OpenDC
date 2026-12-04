//! Natural disasters. Each place has its own odds for each kind, a season for
//! it, and the sites there can build protection against it and insure what is
//! left. Every disaster costs a clean-up bill, cuts the lines in, and does
//! damage to what stands outside and sometimes to what is inside.

use std::collections::BTreeSet;

use opendc_data::defs::{CoolingRole, Hazard, Hazards, Service};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::business::Event;
use crate::plant::{Component, Kind};
use crate::{GameState, Money, Rng, TICKS_PER_DAY};

/// All the kinds, in the order they are rolled for.
pub const HAZARDS: [Hazard; 9] = [
    Hazard::Hurricane,
    Hazard::Tornado,
    Hazard::Blizzard,
    Hazard::Flood,
    Hazard::Wildfire,
    Hazard::Quake,
    Hazard::Tsunami,
    Hazard::Blackout,
    Hazard::Extreme,
];

/// The most past disasters that a site remembers.
const REMEMBERED: usize = 12;

/// The name of a kind in data and in the text keys.
pub fn key(hazard: Hazard) -> &'static str {
    match hazard {
        Hazard::Hurricane => "hurricane",
        Hazard::Tornado => "tornado",
        Hazard::Blizzard => "blizzard",
        Hazard::Flood => "flood",
        Hazard::Wildfire => "wildfire",
        Hazard::Quake => "quake",
        Hazard::Tsunami => "tsunami",
        Hazard::Blackout => "blackout",
        Hazard::Extreme => "extreme",
    }
}

/// How often a kind strikes a place, in times in ten years.
pub fn rate(hazards: &Hazards, hazard: Hazard) -> u32 {
    u32::from(match hazard {
        Hazard::Hurricane => hazards.hurricane,
        Hazard::Tornado => hazards.tornado,
        Hazard::Blizzard => hazards.blizzard,
        Hazard::Flood => hazards.flood,
        Hazard::Wildfire => hazards.wildfire,
        Hazard::Quake => hazards.quake,
        Hazard::Tsunami => hazards.tsunami,
        Hazard::Blackout => hazards.blackout,
        Hazard::Extreme => hazards.extreme,
    })
}

/// The sum of how often each kind strikes a place: its risk.
pub fn risk(hazards: &Hazards) -> u32 {
    HAZARDS.iter().map(|&h| rate(hazards, h)).sum()
}

/// How much more likely than the year's average a kind is in a month, in
/// percent. Months are counted from zero, and seasons turn over in the
/// southern half of the world.
fn season(hazard: Hazard, month: usize, south: bool) -> u32 {
    let month = if south { (month + 6) % 12 } else { month };
    let in_months = |from: usize, to: usize| (from..=to).contains(&month);
    match hazard {
        Hazard::Hurricane if in_months(5, 10) => 200,
        Hazard::Hurricane => 0,
        Hazard::Tornado if in_months(2, 6) => 240,
        Hazard::Tornado => 20,
        Hazard::Blizzard if in_months(11, 11) || in_months(0, 2) => 300,
        Hazard::Blizzard => 0,
        Hazard::Flood if in_months(2, 5) => 160,
        Hazard::Flood => 70,
        Hazard::Wildfire if in_months(6, 9) => 260,
        Hazard::Wildfire => 20,
        Hazard::Extreme if in_months(5, 7) || in_months(11, 11) || in_months(0, 1) => 160,
        Hazard::Extreme => 50,
        Hazard::Quake | Hazard::Tsunami | Hazard::Blackout => 100,
    }
}

/// Days of warning that a kind comes with.
fn lead_days(hazard: Hazard) -> u64 {
    match hazard {
        Hazard::Hurricane => 4,
        Hazard::Blizzard | Hazard::Flood => 2,
        Hazard::Wildfire => 1,
        Hazard::Extreme => 3,
        Hazard::Tornado | Hazard::Quake | Hazard::Tsunami | Hazard::Blackout => 0,
    }
}

/// How long the lines are out for at the least, in hours, and the clearing-up
/// bill at the least, in whole currency units. Both grow with how bad it is.
fn effects(hazard: Hazard) -> (u64, i64) {
    match hazard {
        Hazard::Hurricane => (12, 8_000),
        Hazard::Tornado => (3, 12_000),
        Hazard::Blizzard => (8, 3_000),
        Hazard::Flood => (4, 10_000),
        Hazard::Wildfire => (6, 5_000),
        Hazard::Quake => (2, 15_000),
        Hazard::Tsunami => (24, 30_000),
        Hazard::Blackout => (3, 0),
        Hazard::Extreme => (0, 0),
    }
}

/// Which lines a kind takes out.
fn cuts(hazard: Hazard) -> &'static [Service] {
    match hazard {
        Hazard::Hurricane | Hazard::Quake | Hazard::Tsunami | Hazard::Flood | Hazard::Wildfire => {
            &[Service::Power, Service::Internet]
        }
        Hazard::Tornado | Hazard::Blizzard | Hazard::Blackout => &[Service::Power],
        Hazard::Extreme => &[],
    }
}

/// How many pieces of equipment a disaster of the least severity harms.
fn hits(hazard: Hazard) -> u32 {
    match hazard {
        Hazard::Hurricane | Hazard::Tornado | Hazard::Wildfire => 1,
        Hazard::Flood | Hazard::Quake | Hazard::Tsunami => 2,
        Hazard::Blizzard | Hazard::Blackout | Hazard::Extreme => 0,
    }
}

/// A disaster that is coming or under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disaster {
    pub hazard: Hazard,
    /// From 1, a small one, to 3, a terrible one.
    pub severity: u8,
    pub from: u64,
    pub until: u64,
    /// Whether the forecast has been given, and
    pub told: bool,
    /// whether it has struck.
    pub begun: bool,
}

/// One that has happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    pub hazard: Hazard,
    pub severity: u8,
    pub at: u64,
    /// What clearing up cost, and what insurance paid of it.
    pub bill: Money,
    pub insured: Money,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disasters {
    rng: Rng,
    pub(crate) coming: Vec<Disaster>,
    pub(crate) past: Vec<Past>,
    /// The policy the site is insured by.
    pub(crate) policy: Option<Id>,
    /// What has been built against disasters.
    pub(crate) safeguards: BTreeSet<Id>,
    /// Fractions of a cent owed for insurance and safeguards.
    fee_remainder: u32,
}

impl Default for Disasters {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Disasters {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            // A stream of its own, so that disasters shift nothing else.
            rng: Rng::new(seed, 4),
            coming: Vec::new(),
            past: Vec::new(),
            policy: None,
            safeguards: BTreeSet::new(),
            fee_remainder: 0,
        }
    }

    pub fn coming(&self) -> &[Disaster] {
        &self.coming
    }

    pub fn past(&self) -> &[Past] {
        &self.past
    }

    pub fn policy(&self) -> Option<&Id> {
        self.policy.as_ref()
    }

    pub fn safeguards(&self) -> &BTreeSet<Id> {
        &self.safeguards
    }

    /// For tests: brings a disaster about at once.
    #[doc(hidden)]
    pub fn bring_now(&mut self, hazard: Hazard, severity: u8, now: u64, minutes: u64) {
        self.coming.push(Disaster {
            hazard,
            severity,
            from: now,
            until: now + minutes,
            told: true,
            begun: false,
        });
    }
}

impl GameState {
    /// What the site has built against a kind of disaster: the most that any
    /// one safeguard cuts, in percent.
    pub fn protection(&self, registry: &Registry, hazard: Hazard) -> u32 {
        self.disasters
            .safeguards
            .iter()
            .filter_map(|id| registry.safeguard.get(id))
            .filter(|s| s.spec.protects == hazard)
            .map(|s| u32::from(s.spec.cut_percent))
            .max()
            .unwrap_or(0)
    }

    /// The odds of the place the site is in.
    fn hazards_here<'r>(&self, registry: &'r Registry) -> Option<&'r Hazards> {
        let place = self.plant.place()?;
        registry.place.get(place).map(|p| &p.spec.hazards)
    }

    pub fn disasters(&self) -> &Disasters {
        &self.disasters
    }

    /// For tests: the disasters, to bring one about.
    #[doc(hidden)]
    pub fn disasters_mut(&mut self) -> &mut Disasters {
        &mut self.disasters
    }

    /// What the site's insurance and safeguards cost a month.
    pub fn disaster_fees(&self, registry: &Registry) -> Money {
        let mut units = 0;
        if let Some(policy) = self
            .disasters
            .policy
            .as_ref()
            .and_then(|p| registry.policy.get(p))
            && let Some(hazards) = self.hazards_here(registry)
        {
            units += policy.spec.monthly_per_risk * i64::from(risk(hazards));
        }
        for id in &self.disasters.safeguards {
            if let Some(s) = registry.safeguard.get(id) {
                units += s.spec.monthly;
            }
        }
        Money::from_units(units)
    }

    /// A day's insurance and upkeep of safeguards, charged at the day's end.
    pub(crate) fn charge_disaster_fees(&mut self, registry: &Registry) {
        let monthly = self.disaster_fees(registry);
        let accrued = i128::from(monthly.cents()) * 12 + i128::from(self.disasters.fee_remainder);
        let due = Money::from_cents(i64::try_from(accrued / 365).unwrap_or(i64::MAX));
        self.disasters.fee_remainder = (accrued % 365) as u32;
        self.company.cash = self.company.cash.minus(due);
        self.business.record_upkeep(due);
    }

    /// Settles what the day brings: new forecasts, and spells of weather.
    pub(crate) fn plan_disasters(&mut self, registry: &Registry) {
        let now = self.tick();
        let percent = self.grid.wear_percent(now);
        let Some(place) = self.plant.place().and_then(|p| registry.place.get(p)) else {
            return;
        };
        if percent == 0 {
            return;
        }
        let south = place.spec.lat_tenths < 0;
        let month = usize::from(self.date().month().clamp(1, 12)) - 1;
        let start = now - now % u64::from(TICKS_PER_DAY);
        for hazard in HAZARDS {
            let times = rate(&place.spec.hazards, hazard);
            if times == 0 {
                continue;
            }
            // A chance in 365 000 each day, for times in ten years.
            let chance = u64::from(times) * 100 * u64::from(season(hazard, month, south)) / 100
                * u64::from(percent)
                / 100;
            if u64::from(self.disasters.rng.below(365_000)) >= chance {
                continue;
            }
            let roll = self.disasters.rng.below(100);
            let severity = if roll < 60 {
                1
            } else if roll < 90 {
                2
            } else {
                3
            };
            let lead = lead_days(hazard);
            let from = start
                + lead * u64::from(TICKS_PER_DAY)
                + u64::from(self.disasters.rng.below(TICKS_PER_DAY));
            if hazard == Hazard::Extreme {
                self.plan_extreme(registry, severity, lead);
                continue;
            }
            let (hours, _) = effects(hazard);
            let until = from + (hours.max(2) * u64::from(severity)) * 60;
            self.disasters.coming.push(Disaster {
                hazard,
                severity,
                from,
                until,
                told: lead == 0,
                begun: false,
            });
        }
        // Forecasts are given the day they are made.
        let date = self.date();
        let mut told = Vec::new();
        for d in &mut self.disasters.coming {
            if !d.told {
                d.told = true;
                told.push((
                    d.hazard,
                    d.from.saturating_sub(now) / u64::from(TICKS_PER_DAY),
                ));
            }
        }
        for (hazard, days) in told {
            self.business.tell(
                date,
                key(hazard),
                &days.to_string(),
                Event::DisasterForecast,
            );
        }
    }

    /// A spell of heat if it is the warm half of the year, else of cold.
    fn plan_extreme(&mut self, registry: &Registry, severity: u8, lead: u64) {
        let Some(climate) = self.plant.climate(registry) else {
            return;
        };
        let month = usize::from(self.date().month().clamp(1, 12)) - 1;
        let mean: i32 = climate
            .month_tenths
            .iter()
            .map(|&t| i32::from(t))
            .sum::<i32>()
            / 12;
        let warm = i32::from(climate.month_tenths[month]) >= mean;
        let kind = self.protection(registry, Hazard::Extreme);
        let size = 8_000 + 2_000 * i32::from(severity);
        let size = size * (100 - kind as i32) / 100;
        let extra = if warm { size } else { -size * 3 / 2 };
        let days = 3 + u16::from(severity) * 2;
        let from = self.day_number() + lead;
        self.weather.plan_spell(from, days, extra);
    }

    /// One minute of disasters: they strike, and end.
    pub(crate) fn step_disasters(&mut self, registry: &Registry) {
        if self.disasters.coming.is_empty() {
            return;
        }
        let now = self.tick();
        let mut strikes = Vec::new();
        let mut over = Vec::new();
        for d in &mut self.disasters.coming {
            if !d.begun && now >= d.from {
                d.begun = true;
                strikes.push(*d);
            }
            if d.begun && now >= d.until {
                over.push(d.hazard);
            }
        }
        self.disasters
            .coming
            .retain(|d| !(d.begun && now >= d.until));
        for d in strikes {
            self.strike(registry, d);
        }
        let date = self.date();
        for hazard in over {
            self.business
                .tell(date, key(hazard), "", Event::DisasterOver);
        }
    }

    /// A disaster strikes: lines go down, equipment is harmed and there is a
    /// bill for clearing up.
    fn strike(&mut self, registry: &Registry, d: Disaster) {
        let now = self.tick();
        let date = self.date();
        let held = self.protection(registry, d.hazard);
        let severity = u32::from(d.severity);
        self.business.tell(
            date,
            key(d.hazard),
            &d.severity.to_string(),
            Event::DisasterStruck,
        );
        // The lines. Only protection built for blackouts shortens those.
        let (hours, base_bill) = effects(d.hazard);
        let minutes = (hours * 60 * u64::from(d.severity)).max(60);
        let minutes = if d.hazard == Hazard::Blackout {
            minutes * u64::from(100 - held) / 100
        } else {
            minutes
        };
        let mut lines: BTreeSet<(Id, Service)> = BTreeSet::new();
        for (_, hookup) in self.campus.hookups() {
            let Some(active) = &hookup.active else {
                continue;
            };
            let Some(plan) = registry.utility_plan.get(&active.plan) else {
                continue;
            };
            if cuts(d.hazard).contains(&active.service) {
                lines.insert((plan.spec.provider.clone(), active.service));
            }
        }
        for (provider, service) in lines {
            self.grid.fail_now(&provider, service, now, minutes.max(1));
        }
        // Equipment: outdoor cooling first, then servers, then cables.
        let harmed = (hits(d.hazard) * severity * (100 - held) + 50) / 100;
        let harmed = if hits(d.hazard) > 0 {
            harmed.max(u32::from(held < 100))
        } else {
            0
        };
        self.harm_equipment(registry, d.hazard, harmed);
        // The bill, and what insurance pays of it.
        let floors = i64::try_from(self.campus.floors().count()).unwrap_or(0);
        let bill = base_bill * i64::from(d.severity) * (100 + floors) / 100;
        let bill = bill * i64::from(100 - held) / 100;
        let bill = Money::from_units(bill);
        let cover = self
            .disasters
            .policy
            .as_ref()
            .and_then(|p| registry.policy.get(p))
            .map_or(0, |p| i64::from(p.spec.cover_percent));
        let paid = Money::from_cents(bill.cents() * cover / 100);
        let net = bill.minus(paid);
        self.company.cash = self.company.cash.minus(net);
        self.business.record_upkeep(net);
        if bill > Money::ZERO {
            self.business.tell(
                date,
                key(d.hazard),
                if paid > Money::ZERO { "1" } else { "0" },
                Event::DisasterBill,
            );
        }
        self.disasters.past.push(Past {
            hazard: d.hazard,
            severity: d.severity,
            at: now,
            bill,
            insured: paid,
        });
        if self.disasters.past.len() > REMEMBERED {
            self.disasters.past.remove(0);
        }
    }

    /// Breaks `count` pieces of equipment that this kind of disaster harms.
    fn harm_equipment(&mut self, registry: &Registry, hazard: Hazard, count: u32) {
        if count == 0 {
            return;
        }
        let now = self.tick();
        let mut outdoor = Vec::new();
        let mut servers = Vec::new();
        for (id, gear) in self.plant.gear() {
            match &gear.kind {
                Kind::Cooler(part) => {
                    let outside = registry.cooling_unit.get(part).is_some_and(|c| {
                        matches!(
                            c.spec.item.role,
                            CoolingRole::Condenser
                                | CoolingRole::Rooftop
                                | CoolingRole::Chiller
                                | CoolingRole::WaterChiller
                                | CoolingRole::Tower
                                | CoolingRole::DryCooler
                        )
                    });
                    if outside {
                        outdoor.push(id);
                    }
                }
                Kind::Server { .. } => servers.push(id),
                _ => {}
            }
        }
        let wind = matches!(
            hazard,
            Hazard::Hurricane | Hazard::Tornado | Hazard::Wildfire
        );
        for _ in 0..count {
            if wind && !outdoor.is_empty() {
                let i = self.disasters.rng.below(outdoor.len() as u32) as usize;
                let id = outdoor.swap_remove(i);
                self.plant.wreck(id);
            } else if !servers.is_empty() {
                let i = self.disasters.rng.below(servers.len() as u32) as usize;
                let id = servers.swap_remove(i);
                self.plant.break_part(id, Some(Component::Psu(0)));
            } else if !outdoor.is_empty() {
                let i = self.disasters.rng.below(outdoor.len() as u32) as usize;
                let id = outdoor.swap_remove(i);
                self.plant.wreck(id);
            }
        }
        if matches!(hazard, Hazard::Quake | Hazard::Flood | Hazard::Tsunami) {
            let links: Vec<u32> = self.plant.links().map(|(id, _)| id).collect();
            if !links.is_empty() {
                let i = self.disasters.rng.below(links.len() as u32) as usize;
                self.plant.break_cable(links[i], false, now);
            }
        }
    }

    /// For a game saved before there were disasters.
    pub(crate) fn give_old_save_disasters(&mut self) {
        let seed = self.tick() ^ self.company.cash.cents() as u64 ^ 0xD15A_57E2;
        self.disasters = Disasters::new(seed);
    }
}

/// Insurance and safeguards: what a player can do about disasters.
impl GameState {
    /// Chooses the policy that insures the site, or none.
    pub(crate) fn set_policy(
        &mut self,
        registry: &Registry,
        policy: Option<&Id>,
    ) -> Result<(), crate::CommandError> {
        use crate::CommandError as E;
        if let Some(id) = policy
            && !registry.policy.contains_key(id)
        {
            return Err(E::UnknownItem);
        }
        if self.disasters.policy.as_ref() == policy {
            return Err(E::NothingToDo);
        }
        self.disasters.policy = policy.cloned();
        Ok(())
    }

    /// What a safeguard costs to build.
    pub(crate) fn check_safeguard(
        &self,
        registry: &Registry,
        id: &Id,
    ) -> Result<Money, crate::CommandError> {
        use crate::CommandError as E;
        let safeguard = registry.safeguard.get(id).ok_or(E::UnknownItem)?;
        if self.disasters.safeguards.contains(id) {
            return Err(E::NothingToDo);
        }
        Ok(Money::from_units(safeguard.spec.price))
    }

    pub(crate) fn build_safeguard(
        &mut self,
        registry: &Registry,
        id: &Id,
    ) -> Result<(), crate::CommandError> {
        let price = self.check_safeguard(registry, id)?;
        if !self.can_afford(price) {
            return Err(crate::CommandError::NotEnoughCash);
        }
        self.company.cash = self.company.cash.minus(price);
        self.disasters.safeguards.insert(id.clone());
        Ok(())
    }

    pub(crate) fn remove_safeguard(&mut self, id: &Id) -> Result<(), crate::CommandError> {
        if !self.disasters.safeguards.remove(id) {
            return Err(crate::CommandError::NothingToDo);
        }
        Ok(())
    }
}
