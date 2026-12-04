//! Several data centers under one company. Each site is a whole world of its
//! own, with a campus, equipment, clients and staff, and every one of them runs
//! every minute. The company's money, loan and the clock are shared. The site
//! on view is kept in the game's own fields; the others are kept here, and
//! the game swaps one for another to run it or to show it.

use std::collections::{BTreeMap, VecDeque};

use opendc_data::{Date, Id};
use serde::{Deserialize, Serialize};

use crate::business::Business;
use crate::campus::{Campus, Street};
use crate::disaster::Disasters;
use crate::grid::Grid;
use crate::moves::Moves;
use crate::planning::Planning;
use crate::plant::Plant;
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
        let mut campus = CampusMap::new(registry, &template.spec, &mut Rng::new(self.seed_for(id), 1));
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
            grid: Grid::new(seed, outages, self.tick() + NEW_QUIET_DAYS * u64::from(TICKS_PER_DAY)),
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
        };
        self.give_old_save_disasters();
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
        Ok(())
    }
}

/// Room for things without any shelves in a new building.
const FREE_STORE: u16 = 8;
