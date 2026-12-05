//! Several data centers under one company. Each site is a whole world of its
//! own, with a campus, equipment, clients and staff, and every one of them runs
//! every minute. The company's money, loan and the clock are shared. The site
//! on view is kept in the game's own fields; the others are kept here, and
//! the game swaps one for another to run it or to show it.

use std::collections::{BTreeMap, VecDeque};

use opendc_data::{Date, Id};
use serde::{Deserialize, Serialize};

use crate::business::{Business, Employee};
use crate::campus::{Campus, Street};
use crate::disaster::Disasters;
use crate::grid::Grid;
use crate::moves::Moves;
use crate::planning::Planning;
use crate::plant::{Plant, Stock};
use crate::server::Shop;
use crate::state::DaySummary;
use crate::style::Style;
use crate::weather::Weather;

/// The most sites that a company can have.
pub const MAX_SITES: usize = 16;

/// What a site is made of: everything but the company's money, the clock and
/// the dice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct World {
    pub campus: Campus,
    pub shop: Shop,
    pub plant: Plant,
    pub business: Business,
    pub street: Street,
    pub history: VecDeque<DaySummary>,
    pub grid: Grid,
    pub weather: Weather,
    pub planning: Planning,
    pub moves: Moves,
    pub style: Style,
    #[serde(default)]
    pub disasters: Disasters,
}

/// What the company knows of a site apart from its contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteInfo {
    pub id: u32,
    /// Where it is, if it has been put on the map.
    pub place: Option<Id>,
    /// The day it was bought.
    pub since: Date,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sites {
    /// The site on view.
    pub(crate) active: u32,
    /// The number the next site will have.
    pub(crate) next: u32,
    /// All the sites, in the order they were bought. Empty for a game saved
    /// before there could be several: it has the one.
    pub(crate) list: Vec<SiteInfo>,
    /// The sites not on view.
    pub(crate) stored: BTreeMap<u32, World>,
    /// The site whose world is in the game's own fields just now: the one on
    /// view, except while another is being run.
    #[serde(default)]
    pub(crate) current: u32,
    /// Links between sites, by the numbers of the two, lower first.
    #[serde(default)]
    pub(crate) links: Vec<Link>,
    /// Whether each site was serving its clients at the last look.
    #[serde(default)]
    pub(crate) serving: BTreeMap<u32, bool>,
    /// People and parts on the way from one site to another.
    #[serde(default)]
    pub(crate) transit: Vec<Transit>,
}

/// How a site is doing, for the company's overview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteSummary {
    pub id: u32,
    pub place: Option<Id>,
    /// What came in and went out this month so far, and today.
    pub income: Money,
    pub costs: Money,
    pub it_watts: u32,
    pub panel_watts: u32,
    pub pue_hundredths: Option<u32>,
    pub clients: u32,
    pub staff: u32,
    /// Of the minutes clients were owed service today, in thousandths, how
    /// many they got. None while there are none.
    pub uptime_permille: Option<u32>,
    pub serving: bool,
    /// Disasters forecast for it.
    pub coming: u32,
    pub insured: bool,
    pub safeguards: u32,
    pub spares: u32,
}

/// What is on its way between two sites.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cargo {
    /// Someone moving to work at the other site.
    Staff(Box<Employee>),
    /// Spare parts.
    Spares { stock: Stock, count: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transit {
    pub from: u32,
    pub to: u32,
    pub arrives: u64,
    pub cargo: Cargo,
}

/// A line between two sites that carries replication and failover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub a: u32,
    pub b: u32,
    /// What it costs a month, kept the day it was put in.
    pub monthly: Money,
}

impl Sites {
    pub fn list(&self) -> &[SiteInfo] {
        &self.list
    }

    pub fn active(&self) -> u32 {
        self.active
    }

    pub fn count(&self) -> usize {
        self.list.len().max(1)
    }

    pub fn transit(&self) -> &[Transit] {
        &self.transit
    }

    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// Whether a site was serving its clients, or had none to serve.
    pub fn serving(&self, id: u32) -> bool {
        self.serving.get(&id).copied().unwrap_or(true)
    }

    pub fn info(&self, id: u32) -> Option<&SiteInfo> {
        self.list.iter().find(|s| s.id == id)
    }
}

use opendc_data::Registry;

use crate::campus::{Campus as CampusMap, Street as TruckStreet};
use crate::command::{CommandError as E, valid_name};
use crate::grid::NEW_QUIET_DAYS;
use crate::{GameState, Money, Rng, TICKS_PER_DAY};

/// The template that new sites are laid out from.
const NEW_SITE: &str = "base:site/new_plot";

impl GameState {
    /// The sites and which is on view.
    pub fn sites(&self) -> &Sites {
        &self.sites
    }

    /// Where a site is, if it has been put on the map.
    pub fn site_place(&self, site: u32) -> Option<&Id> {
        self.sites.info(site).and_then(|s| s.place.as_ref())
    }

    /// The company's books and clients at a site, whether or not it is on view.
    pub fn site_business(&self, site: u32) -> Option<&Business> {
        if site == self.sites.active {
            Some(&self.business)
        } else {
            self.sites.stored.get(&site).map(|w| &w.business)
        }
    }

    /// How a site is doing, whether or not it is the one on view.
    pub fn site_summary(&self, registry: &Registry, site: u32) -> Option<SiteSummary> {
        let info = self.sites.info(site)?;
        let (business, plant, campus, disasters) = if site == self.sites.active {
            (&self.business, &self.plant, &self.campus, &self.disasters)
        } else {
            let w = self.sites.stored.get(&site)?;
            (&w.business, &w.plant, &w.campus, &w.disasters)
        };
        let flow = plant.power_flow(registry, campus);
        let (month, today) = (business.this_month(), business.today());
        let usage = business.usage();
        let uptime_permille = (usage.service_minutes > 0).then(|| {
            let up = usage.service_minutes - usage.down_minutes.min(usage.service_minutes);
            u32::try_from(up * 1000 / usage.service_minutes).unwrap_or(1000)
        });
        Some(SiteSummary {
            id: site,
            place: info.place.clone(),
            income: month.income().plus(today.income()),
            costs: month.costs().plus(today.costs()),
            it_watts: flow.it_watts(),
            panel_watts: flow.panel_watts(),
            pue_hundredths: flow.pue_hundredths(),
            clients: business.clients().count() as u32,
            staff: business.staff().len() as u32,
            uptime_permille,
            serving: self.sites.serving(site),
            coming: disasters.coming().len() as u32,
            insured: disasters.policy().is_some(),
            safeguards: disasters.safeguards().len() as u32,
            spares: plant.spares().map(|(_, n)| n).sum(),
        })
    }

    /// What a site is called: the player's name for it, or else its city.
    pub fn site_name(&self, registry: &Registry, site: u32) -> String {
        let style = if site == self.sites.active {
            Some(&self.style)
        } else {
            self.sites.stored.get(&site).map(|w| &w.style)
        };
        match style {
            Some(style) if !style.site_name.is_empty() => style.site_name.clone(),
            _ => self
                .site_place(site)
                .and_then(|p| registry.place.get(p))
                .map_or_else(String::new, |p| p.name.clone()),
        }
    }

    /// What buying land in a place costs.
    pub fn plot_price(&self, registry: &Registry, place: &Id) -> Result<Money, E> {
        let place = registry.place.get(place).ok_or(E::UnknownPlace)?;
        let site = NEW_SITE
            .parse::<Id>()
            .ok()
            .and_then(|id| registry.site.get(&id))
            .ok_or(E::UnknownPlace)?;
        let units = site.spec.plot_fee * i64::from(place.spec.land_percent) / 100;
        Ok(Money::from_units(units))
    }

    /// Checks that a plot can be bought, and what it costs.
    pub(crate) fn check_buy_site(
        &self,
        registry: &Registry,
        place: &Id,
        name: &str,
    ) -> Result<Money, E> {
        if !valid_name(name) {
            return Err(E::InvalidName);
        }
        if self.sites.count() >= MAX_SITES {
            return Err(E::TooManySites);
        }
        self.plot_price(registry, place)
    }

    /// Buys land in a place and lays out a new site there. It does not
    /// switch to it.
    pub(crate) fn buy_site(
        &mut self,
        registry: &Registry,
        place: &Id,
        name: &str,
    ) -> Result<(), E> {
        let price = self.check_buy_site(registry, place, name)?;
        if !self.can_afford(price) {
            return Err(E::NotEnoughCash);
        }
        let spot = &registry.place[place].spec;
        let template = NEW_SITE
            .parse::<Id>()
            .ok()
            .and_then(|id| registry.site.get(&id))
            .ok_or(E::UnknownPlace)?;
        let id = self.sites.next;
        // The countryside has a stream of its own, so planting it shifts
        // nothing else.
        let mut campus = CampusMap::new(
            registry,
            &template.spec,
            &mut Rng::new(self.seed_for(id), 1),
        );
        campus.set_prices((spot.land_percent, spot.power_percent, spot.network_percent));
        let seed = self.seed_for(id);
        let outages = self.difficulty().terms().outage_percent;
        let mut style = crate::style::Style::default();
        style.site_name = name.to_owned();
        let plant = self
            .plant
            .branch(spot.standard.clone(), place.clone(), FREE_STORE);
        let world = World {
            campus,
            shop: self.shop.branch(),
            plant,
            business: self.business.branch(seed),
            street: TruckStreet::default(),
            history: VecDeque::new(),
            grid: Grid::new(
                seed,
                outages,
                self.tick() + NEW_QUIET_DAYS * u64::from(TICKS_PER_DAY),
            ),
            weather: Weather::new(seed),
            planning: Planning::default(),
            moves: Moves::default(),
            style,
            disasters: Disasters::new(seed),
        };
        self.company.cash = self.company.cash.minus(price);
        self.sites.stored.insert(id, world);
        self.sites.list.push(SiteInfo {
            id,
            place: Some(place.clone()),
            since: self.date(),
        });
        self.sites.next += 1;
        Ok(())
    }

    /// A seed for a site that is bought later, which depends only on how many
    /// there have been and on the company's dice.
    fn seed_for(&self, id: u32) -> u64 {
        let mut dice = self.rng.clone();
        let seed = (u64::from(dice.next_u32()) << 32) | u64::from(dice.next_u32());
        seed ^ (u64::from(id) << 32) ^ 0x51_7e_5e_ed
    }

    /// For a game saved before there could be several sites: its one site is
    /// on the map nowhere.
    pub(crate) fn give_old_save_sites(&mut self) {
        let since = self.date();
        self.sites = Sites {
            active: 0,
            next: 1,
            list: vec![SiteInfo {
                id: 0,
                place: None,
                since,
            }],
            stored: BTreeMap::new(),
            current: 0,
            links: Vec::new(),
            serving: BTreeMap::new(),
            transit: Vec::new(),
        };
        self.give_old_save_disasters();
    }

    /// Gives the shelving of every site the way it ran before it was kept.
    pub(crate) fn orient_old_shelving(&mut self) {
        self.campus.orient_old_shelving();
        for world in self.sites.stored.values_mut() {
            world.campus.orient_old_shelving();
        }
    }

    /// Puts another site on view.
    pub(crate) fn switch_site(&mut self, site: u32) -> Result<(), E> {
        if site == self.sites.active {
            return Err(E::NothingToDo);
        }
        let mut world = self.sites.stored.remove(&site).ok_or(E::UnknownSite)?;
        self.swap_world(&mut world);
        let was = self.sites.active;
        self.sites.stored.insert(was, world);
        self.sites.active = site;
        self.sites.current = site;
        Ok(())
    }

    /// Whether a site linked to this one, and far enough from it that one
    /// disaster would not take both, is serving.
    pub(crate) fn partner_up(&self, registry: &Registry) -> bool {
        let here = self.sites.current;
        let Some(mine) = self.site_place(here).and_then(|p| registry.place.get(p)) else {
            return false;
        };
        self.sites.links.iter().any(|link| {
            let other = if link.a == here {
                link.b
            } else if link.b == here {
                link.a
            } else {
                return false;
            };
            self.sites.serving(other)
                && self
                    .site_place(other)
                    .and_then(|p| registry.place.get(p))
                    .is_some_and(|theirs| {
                        crate::geo::distance_km(&mine.spec, &theirs.spec) >= crate::geo::APART_KM
                    })
        })
    }

    /// What linking two sites costs to put in, and a month.
    pub fn link_price(&self, registry: &Registry, a: u32, b: u32) -> Result<(Money, Money), E> {
        if a == b {
            return Err(E::NothingToDo);
        }
        let spot = |site| {
            self.site_place(site)
                .and_then(|p| registry.place.get(p))
                .map(|p| &p.spec)
                .ok_or(E::UnknownSite)
        };
        let (install, monthly) = crate::geo::link_prices(spot(a)?, spot(b)?);
        Ok((Money::from_units(install), Money::from_units(monthly)))
    }

    pub(crate) fn link_sites(&mut self, registry: &Registry, a: u32, b: u32) -> Result<(), E> {
        let (a, b) = (a.min(b), a.max(b));
        let (install, monthly) = self.link_price(registry, a, b)?;
        if self.sites.links.iter().any(|l| l.a == a && l.b == b) {
            return Err(E::NothingToDo);
        }
        if !self.can_afford(install) {
            return Err(E::NotEnoughCash);
        }
        self.company.cash = self.company.cash.minus(install);
        self.sites.links.push(Link { a, b, monthly });
        Ok(())
    }

    pub(crate) fn unlink_sites(&mut self, a: u32, b: u32) -> Result<(), E> {
        let (a, b) = (a.min(b), a.max(b));
        let before = self.sites.links.len();
        self.sites.links.retain(|l| !(l.a == a && l.b == b));
        if self.sites.links.len() == before {
            return Err(E::NothingToDo);
        }
        Ok(())
    }

    /// How far apart two sites are.
    fn site_km(&self, registry: &Registry, a: u32, b: u32) -> Result<u32, E> {
        let spot = |site| {
            self.site_place(site)
                .and_then(|p| registry.place.get(p))
                .map(|p| &p.spec)
                .ok_or(E::UnknownSite)
        };
        Ok(crate::geo::distance_km(spot(a)?, spot(b)?))
    }

    /// What sending someone to another site costs, and the minutes it takes.
    pub fn move_price(&self, registry: &Registry, to: u32) -> Result<(Money, u64), E> {
        let km = self.site_km(registry, self.sites.current, to)?;
        let cost = Money::from_units(500 + i64::from(km) / 4);
        Ok((cost, 120 + u64::from(km) * 60 / 800))
    }

    /// What shipping a part costs each, and the minutes it takes.
    pub fn ship_price(&self, registry: &Registry, to: u32) -> Result<(Money, u64), E> {
        let km = self.site_km(registry, self.sites.current, to)?;
        let cost = Money::from_units(40 + i64::from(km) / 40);
        Ok((cost, 24 * 60 + u64::from(km) * 60 / 40 / 24))
    }

    /// Sends a member of staff to work at another site. They are on the way
    /// until they arrive.
    pub(crate) fn transfer_staff(
        &mut self,
        registry: &Registry,
        employee: u32,
        to: u32,
    ) -> Result<(), E> {
        if to == self.sites.current || !self.sites.list.iter().any(|s| s.id == to) {
            return Err(E::UnknownSite);
        }
        let (cost, minutes) = self.move_price(registry, to)?;
        if !self.can_afford(cost) {
            return Err(E::NotEnoughCash);
        }
        let staff = self
            .business
            .staff()
            .iter()
            .find(|e| e.number == employee)
            .cloned()
            .ok_or(E::NothingToDo)?;
        if staff.course.is_some() {
            return Err(E::NothingToDo);
        }
        let (business, mut ground) = self.ground(registry);
        business.dismiss(&mut ground, employee)?;
        let (from, arrives) = (self.sites.current, self.tick() + minutes);
        self.company.cash = self.company.cash.minus(cost);
        self.sites.transit.push(Transit {
            from,
            to,
            arrives,
            cargo: Cargo::Staff(Box::new(staff)),
        });
        Ok(())
    }

    /// Ships spare parts to another site.
    pub(crate) fn ship_spares(
        &mut self,
        registry: &Registry,
        stock: &Stock,
        count: u32,
        to: u32,
    ) -> Result<(), E> {
        if to == self.sites.current || !self.sites.list.iter().any(|s| s.id == to) {
            return Err(E::UnknownSite);
        }
        if count == 0 {
            return Err(E::AmountNotPositive);
        }
        let (each, minutes) = self.ship_price(registry, to)?;
        let cost = Money::from_cents(each.cents() * i64::from(count));
        if !self.can_afford(cost) {
            return Err(E::NotEnoughCash);
        }
        if self.plant.spare_count(stock) < count {
            return Err(E::NothingToDo);
        }
        for _ in 0..count {
            self.plant.take_spare(stock);
        }
        let (from, arrives) = (self.sites.current, self.tick() + minutes);
        self.company.cash = self.company.cash.minus(cost);
        self.sites.transit.push(Transit {
            from,
            to,
            arrives,
            cargo: Cargo::Spares {
                stock: stock.clone(),
                count,
            },
        });
        Ok(())
    }

    /// Hands over what has arrived.
    pub(crate) fn deliver_transit(&mut self) {
        let now = self.tick();
        if self.sites.transit.iter().all(|t| t.arrives > now) {
            return;
        }
        let (arrived, waiting): (Vec<Transit>, Vec<Transit>) =
            std::mem::take(&mut self.sites.transit)
                .into_iter()
                .partition(|t| t.arrives <= now);
        self.sites.transit = waiting;
        for trip in arrived {
            let (business, plant) = if trip.to == self.sites.current {
                (&mut self.business, &mut self.plant)
            } else if let Some(world) = self.sites.stored.get_mut(&trip.to) {
                (&mut world.business, &mut world.plant)
            } else {
                continue;
            };
            match trip.cargo {
                Cargo::Staff(employee) => business.admit(*employee),
                Cargo::Spares { stock, count } => {
                    for _ in 0..count {
                        plant.put_spare(stock.clone());
                    }
                }
            }
        }
    }

    /// A day of what the links from this site to later ones cost: each link
    /// is paid for by the site with the lower number.
    pub(crate) fn charge_links(&mut self) {
        let here = self.sites.current;
        let monthly = self
            .sites
            .links
            .iter()
            .filter(|l| l.a == here)
            .fold(Money::ZERO, |sum, l| sum.plus(l.monthly));
        let due = Money::from_cents(monthly.cents() * 12 / 365);
        self.company.cash = self.company.cash.minus(due);
        self.business.record_links(due);
    }

    /// Tax on the day's profit at this site, at the rate of the place.
    pub(crate) fn charge_tax(&mut self, registry: &Registry) {
        let rate = self
            .plant
            .place()
            .and_then(|p| registry.place.get(p))
            .map_or(0, |p| i64::from(p.spec.tax_percent));
        let profit = self.business.today().profit();
        if rate == 0 || profit <= Money::ZERO {
            return;
        }
        let tax = Money::from_cents(profit.cents() * rate / 100);
        self.company.cash = self.company.cash.minus(tax);
        self.business.record_tax(tax);
    }
}

/// Room for things without any shelves in a new building.
const FREE_STORE: u16 = 8;
