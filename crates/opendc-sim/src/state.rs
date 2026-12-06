//! The complete game state and the passage of time.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use opendc_data::defs::Service;
use opendc_data::{Date, Id, Registry, fnv1a64};
use serde::{Deserialize, Serialize};

use crate::business::DayUsage;
use crate::business::{Business, Event, Ground, Ledger};
use crate::campus::{Campus, Street};
use crate::command::CommandError;
use crate::command::valid_name;
use crate::grid::{Grid, NEW_QUIET_DAYS};
use crate::moves::Moves;
use crate::planning::Planning;
use crate::plant::{
    COLDEST_MINUTE, Conditions, HeatNews, WARMEST_MINUTE, outside_temperature, temperature_in,
};
use crate::plant::{
    CareNews, Done, FUEL_LEAD_MINUTES, FUEL_RUSH_MINUTES, Job, Network, Plant, PowerFlow,
};
use crate::server::Shop;
use crate::sites::{SiteInfo, Sites, World};
use crate::weather::{Weather, WeatherNews};
use crate::{Complexity, Difficulty, Levels, Money, Rng, Skill, Terms};

/// One tick is one game minute.
pub const TICKS_PER_DAY: u32 = 24 * 60;
/// Tick rate at normal speed, which makes a game day last two minutes.
pub const TICKS_PER_SECOND: u32 = 12;
/// Days of history kept for reports.
const HISTORY_DAYS: usize = 90;
/// Interest accrues in parts of a cent: basis points per year.
const INTEREST_DIVISOR: i128 = 10_000 * 365;
const DAYS_PER_YEAR: i128 = 365;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Company {
    pub name: String,
    pub cash: Money,
    pub loan: Money,
    pub loan_limit: Money,
    pub loan_rate_bps: u32,
    /// Whether anything can be afforded, as in a sandbox.
    #[serde(default)]
    pub unlimited: bool,
    /// Interest owed that is still less than one cent.
    interest_remainder: u32,
    /// Utility fees owed that are still less than one cent.
    fee_remainder: u32,
    #[serde(default)]
    upkeep_remainder: u32,
    #[serde(default)]
    water_remainder: u32,
    /// Licence fees for routers' operating systems, likewise.
    #[serde(default)]
    licence_remainder: u32,
}

impl Company {
    /// Whether a payment can be made. Refunds always can.
    pub fn can_pay(&self, cost: Money) -> bool {
        self.unlimited || cost <= Money::ZERO || cost <= self.cash
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaySummary {
    pub date: Date,
    pub ledger: Ledger,
    pub closing_cash: Money,
    /// Clients in service as the day ended.
    pub clients: u32,
    /// What the day used. Days saved by older builds have none.
    #[serde(default)]
    pub usage: Option<DayUsage>,
}

/// What the player chose on the new game screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGame {
    pub start: Id,
    /// The part of the world whose mains the site is on.
    pub region: Id,
    /// The city the first site is in, if the player picked one on the map.
    /// Its region takes the place of `region`.
    #[serde(default)]
    pub place: Option<Id>,
    pub company_name: String,
    pub seed: u64,
    /// How often drives fail, in percent of what is true to life.
    #[serde(default = "true_to_life")]
    pub failure_percent: u16,
    /// How often clients fall behind with payment, in percent of usual. Zero
    /// for never.
    pub late_percent: u16,
    /// The difficulty, with the rates and switches that go with it.
    #[serde(default)]
    pub terms: Terms,
    #[serde(default)]
    pub complexity: Complexity,
    /// A level for each part of the game, in place of `complexity`.
    #[serde(default)]
    pub levels: Option<Levels>,
}

impl NewGame {
    pub fn starting_levels(&self) -> Levels {
        self.levels.unwrap_or(Levels::all(self.complexity))
    }
}

const fn true_to_life() -> u16 {
    100
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewGameError {
    UnknownStart(Id),
    UnknownSite(Id),
    UnknownRegion(Id),
    UnknownPlace(Id),
    InvalidName,
    /// What the start has in place could not be put in.
    Setup(String),
}

impl fmt::Display for NewGameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownStart(id) => write!(f, "there is no start called {id}"),
            Self::UnknownSite(id) => write!(f, "there is no site called {id}"),
            Self::UnknownRegion(id) => write!(f, "there is no region called {id}"),
            Self::UnknownPlace(id) => write!(f, "there is no place called {id}"),
            Self::InvalidName => f.write_str("that company name cannot be used"),
            Self::Setup(why) => write!(f, "the start cannot be set up: {why}"),
        }
    }
}

impl std::error::Error for NewGameError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    tick: u64,
    date: Date,
    pub(crate) company: Company,
    pub(crate) campus: Campus,
    pub(crate) shop: Shop,
    pub(crate) plant: Plant,
    pub(crate) business: Business,
    street: Street,
    pub(crate) rng: Rng,
    pub(crate) history: VecDeque<DaySummary>,
    #[serde(default)]
    difficulty: Difficulty,
    /// What each mod's script has asked to be remembered, by the mod's ID.
    #[serde(default)]
    pub(crate) script_state: BTreeMap<String, String>,
    /// The utility lines' failures.
    #[serde(default)]
    pub(crate) grid: Grid,
    /// Heat waves.
    #[serde(default)]
    pub(crate) weather: Weather,
    /// Plans of the site, and what of them is being carried out.
    #[serde(default)]
    pub(crate) planning: Planning,
    /// Areas being moved.
    #[serde(default)]
    pub(crate) moves: Moves,
    /// Names, colors, tags and notes.
    #[serde(default)]
    pub(crate) style: crate::style::Style,
    /// The company's other sites, and which one is on view.
    #[serde(default)]
    pub(crate) sites: Sites,
    /// What may strike the site on view, and what guards it.
    #[serde(default)]
    pub(crate) disasters: crate::disaster::Disasters,
}

impl GameState {
    pub fn new(registry: &Registry, options: &NewGame) -> Result<Self, NewGameError> {
        let start = &registry
            .start
            .get(&options.start)
            .ok_or_else(|| NewGameError::UnknownStart(options.start.clone()))?
            .spec;
        if !valid_name(&options.company_name) {
            return Err(NewGameError::InvalidName);
        }
        let site = &registry
            .site
            .get(&start.site)
            .ok_or_else(|| NewGameError::UnknownSite(start.site.clone()))?
            .spec;
        if !registry.region.contains_key(&options.region) {
            return Err(NewGameError::UnknownRegion(options.region.clone()));
        }
        // A start in a city of its own is there, on the mains the player
        // chose if it can be.
        let start_place = start
            .places
            .iter()
            .find(|p| {
                registry
                    .place
                    .get(*p)
                    .is_some_and(|e| e.spec.standard == options.region)
            })
            .or_else(|| start.places.first());
        let place = start_place.cloned().or_else(|| options.place.clone());
        // A city on the map decides whose mains the site is on.
        let region = match &place {
            Some(place) => registry
                .place
                .get(place)
                .ok_or_else(|| NewGameError::UnknownPlace(place.clone()))?
                .spec
                .standard
                .clone(),
            None => options.region.clone(),
        };
        // The countryside has its own stream, so planting it cannot shift
        // anything that happens during play.
        let mut campus = Campus::new(registry, site, &mut Rng::new(options.seed, 1));
        // A start's own city sets its prices.
        if let Some(spot) = start_place.and_then(|p| registry.place.get(p)) {
            let spot = &spot.spec;
            campus.set_prices((spot.land_percent, spot.power_percent, spot.network_percent));
        }
        let terms = options.terms;
        let mut business = Business::new(options.seed);
        business.set_terms(&terms);
        business.set_failure_percent(options.failure_percent);
        business.set_late_percent(options.late_percent);
        let levels = options.starting_levels();
        business.set_starting_levels(levels);
        business.set_start_percents(start.candidate_percent, start.leads_percent);
        let mut shop = Shop::default();
        shop.set_parts_percent(terms.parts_percent);
        shop.set_delivery_percent(start.delivery_percent);
        let mut game = Self {
            tick: 0,
            date: start.date,
            company: Company {
                name: options.company_name.clone(),
                // A starting loan is on top of the starting cash.
                cash: Money::from_units(start.cash).plus(Money::from_units(start.loan)),
                loan: Money::from_units(start.loan),
                loan_limit: Money::from_units(start.loan_limit),
                loan_rate_bps: start.loan_rate_bps,
                unlimited: terms.unlimited_money,
                interest_remainder: 0,
                fee_remainder: 0,
                upkeep_remainder: 0,
                water_remainder: 0,
                licence_remainder: 0,
            },
            campus,
            shop,
            plant: {
                let mut plant = Plant::new(region, start.free_store_units);
                plant.set_place(place.clone());
                plant.feeders_on_trays = levels.power == Complexity::Expert;
                plant.lines_on_trays = levels.cooling != Complexity::Technician;
                plant.no_router_rule = !terms.router_rule;
                plant.net_level = levels.network;
                plant
            },
            business,
            street: Street::default(),
            rng: Rng::new(options.seed, 0),
            history: VecDeque::new(),
            planning: Planning::default(),
            moves: Moves::default(),
            style: crate::style::Style::default(),
            disasters: crate::disaster::Disasters::new(options.seed),
            sites: Sites {
                active: 0,
                next: 1,
                list: vec![SiteInfo {
                    id: 0,
                    place: place.clone(),
                    since: start.date,
                }],
                stored: BTreeMap::new(),
                current: 0,
                links: Vec::new(),
                serving: BTreeMap::new(),
                transit: Vec::new(),
            },
            difficulty: terms.difficulty,
            script_state: BTreeMap::new(),
            weather: Weather::new(options.seed),
            grid: Grid::new(
                options.seed,
                terms.outage_percent,
                NEW_QUIET_DAYS * u64::from(TICKS_PER_DAY),
            ),
        };
        // What the start gives to keep the room cool, going by the level.
        let gifts = match levels.cooling {
            Complexity::Technician => start.technician_cooling.as_slice(),
            Complexity::Engineer => start.engineer_cooling.as_slice(),
            Complexity::Expert => &[],
        };
        for gift in gifts {
            // Gifts of their own stream, so they shift nothing else.
            let mut rng = Rng::new(options.seed, 2);
            game.plant
                .gift_at_start(registry, &mut rng, &gift.part, gift.length_m, gift.count);
        }
        game.furnish(registry, start, options.seed)?;
        Ok(game)
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn date(&self) -> Date {
        self.date
    }

    /// Minutes since midnight.
    pub fn minute_of_day(&self) -> u32 {
        (self.tick % u64::from(TICKS_PER_DAY)) as u32
    }

    pub fn difficulty(&self) -> Difficulty {
        self.difficulty
    }

    /// The level of each part of the game.
    pub fn levels(&self) -> Levels {
        self.business.levels()
    }

    pub fn level_of(&self, skill: Skill) -> Complexity {
        self.business.level_of(skill)
    }

    pub fn company(&self) -> &Company {
        &self.company
    }

    /// Names, colors, tags and notes.
    pub fn style(&self) -> &crate::style::Style {
        &self.style
    }

    pub fn campus(&self) -> &Campus {
        &self.campus
    }

    /// Server designs and orders.
    pub fn shop(&self) -> &Shop {
        &self.shop
    }

    /// The company's equipment and cables.
    /// For tests, which bring about faults when they want them.
    #[doc(hidden)]
    pub fn plant_mut(&mut self) -> &mut Plant {
        &mut self.plant
    }

    pub fn plant(&self) -> &Plant {
        &self.plant
    }

    /// For tests, which start things that would happen by chance.
    #[doc(hidden)]
    pub fn business_mut(&mut self) -> &mut Business {
        &mut self.business
    }

    /// Pools, plans, clients and the books.
    pub fn business(&self) -> &Business {
        &self.business
    }

    /// Where the electricity is going at the moment.
    pub fn power_flow(&self, registry: &Registry) -> PowerFlow {
        self.plant.power_flow(registry, &self.campus)
    }

    /// What can reach the internet at the moment.
    pub fn network(&self, registry: &Registry) -> Network {
        let power = self.power_flow(registry);
        self.plant.network(registry, &self.campus, &power)
    }

    /// The utility lines' outages.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// For tests: the outages, to bring one about.
    #[doc(hidden)]
    pub fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    /// The game with nothing excused from needing a router. Refused if that
    /// would take anything offline.
    pub(crate) fn adopt_network_rules(&self, registry: &Registry) -> Result<Self, CommandError> {
        if !self.plant.has_exempt() {
            return Err(CommandError::NothingToDo);
        }
        let before = self.network(registry);
        let mut state = self.clone();
        state.plant.exempt_all(false);
        state.plant.set_before_trees(false);
        state.shop.end_exemptions();
        let after = state.network(registry);
        if before
            .online
            .keys()
            .any(|id| !after.online.contains_key(id))
        {
            return Err(CommandError::WouldGoOffline);
        }
        Ok(state)
    }

    /// For a game saved before routers: all that it owns or has ordered goes
    /// on working without one.
    pub(crate) fn give_old_save_network(&mut self) {
        self.business.split_off_network_level();
        self.plant.exempt_all(true);
        self.shop.exempt_pending();
        self.business.tell(self.date, "", "", Event::RoutersArrive);
    }

    /// For a game saved before spare cables followed spanning tree: what it
    /// owns or has ordered goes on as it did.
    pub(crate) fn give_old_save_trees(&mut self) {
        self.plant.net_level = self.level_of(Skill::Network);
        self.plant.set_before_trees(true);
        self.shop.pend_before_trees();
    }

    /// For a game saved before VLANs: where the network level has them, each
    /// client who is kept apart is moved into a VLAN of their own.
    pub(crate) fn give_old_save_vlans(&mut self, registry: &Registry) {
        self.plant.net_level = self.level_of(Skill::Network);
        if self.plant.vlans_matter() {
            let (business, ground) = self.ground(registry);
            business.separate_clients(registry, ground.plant);
        }
    }

    /// Sets up the outages of a game saved before there were any.
    pub(crate) fn prepare_for_outages(&mut self) {
        let percent = self.difficulty.terms().outage_percent;
        let seed = self.tick ^ self.company.cash.cents() as u64;
        self.grid = Grid::for_old_save(seed, percent, self.tick);
        self.plant.feeders_on_trays = self.level_of(Skill::Power) == Complexity::Expert;
    }

    /// For a game saved before anything warmed up: a unit that cools about a
    /// rack waits in the store, and the news says so.
    pub(crate) fn give_old_save_cooling(&mut self, registry: &Registry) {
        self.plant.lines_on_trays = self.level_of(Skill::Cooling) != Complexity::Technician;
        let unit = registry.cooling_unit.iter().find(|(_, c)| {
            c.spec.item.starter && c.spec.item.regions.contains(self.plant.region())
        });
        let name = match unit {
            Some((id, entry)) => {
                self.plant.gift(registry, &mut self.rng, id, 0, 1);
                entry.name.clone()
            }
            None => String::new(),
        };
        self.business
            .tell(self.date, "", &name, Event::CoolingArrives);
    }

    /// When fuel ordered now would be delivered.
    pub fn fuel_arrives(&self) -> u64 {
        let lead = if self.grid.wide_outage(self.tick) {
            FUEL_RUSH_MINUTES
        } else {
            FUEL_LEAD_MINUTES
        };
        self.tick + lead
    }

    /// One minute of the utility lines and the fuel for the generators.
    fn step_supplies(&mut self, registry: &Registry) {
        if self.grid.take_warning() {
            self.business.tell(self.date, "", "", Event::OutagesComing);
        }
        for news in self.grid.step(registry, &mut self.campus, self.tick) {
            if news.cut {
                let name = registry
                    .provider
                    .get(&news.provider)
                    .map_or("", |p| p.name.as_str());
                self.business.tell(self.date, name, "", Event::LineCut);
                continue;
            }
            let name = registry
                .provider
                .get(&news.provider)
                .map_or("", |p| p.name.as_str());
            let event = match (news.service, news.down) {
                (Service::Power, true) => Event::PowerFailed,
                (Service::Power, false) => Event::PowerBack,
                (Service::Internet, true) => Event::LineFailed,
                (Service::Internet, false) => Event::LineBack,
                (Service::Water, true) => Event::WaterFailed,
                (Service::Water, false) => Event::WaterBack,
            };
            self.business.tell(self.date, name, "", event);
        }
        self.plant.spill_over(registry);
        if let Some(litres) = self.plant.receive_fuel(registry, self.tick) {
            let litres = litres.to_string();
            self.business
                .tell(self.date, "", &litres, Event::FuelArrived);
        }
        if self.tick.is_multiple_of(60)
            && let Some(litres) = self.plant.top_up_due(registry)
            && self
                .company
                .can_pay(self.plant.fuel_price(registry, litres))
        {
            let arrives = self.fuel_arrives();
            if let Ok(cost) = self.plant.order_fuel(registry, arrives, litres) {
                self.company.cash = self.company.cash.minus(cost);
                self.business.record_fuel(cost);
            }
        }
    }

    /// What the service contracts cost a month.
    pub fn contract_fees(&self, registry: &Registry) -> Money {
        let fees = self
            .plant
            .contract_fees(registry, |part| list_price(registry, part));
        Money::from_units(fees)
    }

    /// What a job of upkeep on a piece of gear costs in materials.
    /// Whether a piece of gear is more than a week behind with its upkeep:
    /// by the maintenance plans that cover it, or else by its own schedule.
    pub fn upkeep_behind(&self, registry: &Registry, gear: u32) -> bool {
        let at = (gear, self.tick);
        self.business
            .plans_behind(registry, &self.plant, &self.campus, at)
            .unwrap_or_else(|| self.plant.upkeep_overdue(registry, gear, self.tick))
    }

    pub fn upkeep_cost(&self, registry: &Registry, gear: u32, job: Job) -> Money {
        let item = self.plant.item(gear);
        let sort = item.and_then(|g| Plant::care_sort(registry, g));
        let part = item.and_then(|g| g.kind.part());
        match (sort, part) {
            (Some(sort), Some(part)) => {
                // A unit that has stopped costs twice as much to put right.
                let broken = job == Job::Repair && item.is_some_and(|g| g.care.broken);
                let times = if broken { 2 } else { 1 };
                Money::from_units(
                    Plant::upkeep_price(sort, job, list_price(registry, part)) * times,
                )
            }
            _ => Money::ZERO,
        }
    }

    /// A day's wear on the cables and the power gear, and where diggers will
    /// be at work.
    fn age_equipment(&mut self, registry: &Registry) {
        let now = self.tick;
        let percent = self.grid.wear_percent(now);
        let grid = &mut self.grid;
        let news = self
            .plant
            .age_gear(registry, (now, percent), |bound| grid.roll(bound));
        self.plant
            .wear_cables(registry, (now, percent), |bound| grid.roll(bound));
        self.grid.dig(&self.campus, now);
        self.tell_care(registry, news);
    }

    /// The humidity indoors catches up with the last hour.
    fn step_humidity(&mut self, registry: &Registry) {
        let month = usize::from(self.date.month().clamp(1, 12)) - 1;
        let weather = self
            .plant
            .climate(registry)
            .map_or(45, |c| c.month_humidity[month]);
        let level = self.level_of(Skill::Cooling);
        let found = self
            .plant
            .step_humidity(registry, &self.campus, weather, level);
        let day = self.day_number();
        let news = self.plant.damp_news(found, day);
        for (bad, event) in [(news.dry, Event::AirTooDry), (news.damp, Event::AirTooDamp)] {
            if bad {
                self.business.tell(self.date, "", "", event);
            }
        }
    }

    /// News of machines that are too hot, once an hour at most of each sort.
    fn tell_heat(&mut self, news: HeatNews) {
        let (gear, event) = match news {
            HeatNews::Hot(gear) => (gear, Event::RunningHot),
            HeatNews::Off(gear) => (gear, Event::Overheated),
        };
        let name = self
            .plant
            .item(gear)
            .map_or_else(String::new, |g| g.name.clone());
        let lately = self
            .business
            .news()
            .rev()
            .take(8)
            .any(|n| n.event == event && n.date == self.date);
        if !lately {
            self.business.tell(self.date, "", &name, event);
        }
    }

    /// How cold and how warm it gets outdoors on a day so many from today,
    /// in thousandths of a degree Celsius. The next few days are as good as
    /// certain: heat waves are forecast before that.
    pub fn outlook(&self, registry: &Registry, days_ahead: u16) -> (i32, i32) {
        let date = (0..days_ahead).fold(self.date, |date, _| date.next());
        let day = self.day_number() + u64::from(days_ahead);
        let at = |minute| {
            let usual = self.usual_temperature(registry, date, minute);
            usual + self.weather.above_usual(day, minute)
        };
        (at(COLDEST_MINUTE), at(WARMEST_MINUTE))
    }

    /// The temperature outdoors now, in thousandths of a degree Celsius.
    pub fn outside_temperature(&self, registry: &Registry) -> i32 {
        let minute = self.minute_of_day();
        let usual = self.usual_temperature(registry, self.date, minute);
        usual + self.weather.above_usual(self.day_number(), minute)
    }

    /// What is usual outdoors at the site on a date and time of day.
    fn usual_temperature(&self, registry: &Registry, date: Date, minute: u32) -> i32 {
        match self.plant.climate(registry) {
            Some(climate) => temperature_in(climate, date, minute),
            None => outside_temperature(registry, self.plant.region(), date, minute),
        }
    }

    fn tell_care(&mut self, registry: &Registry, news: Vec<CareNews>) {
        for news in news {
            let (part, event) = match news {
                CareNews::Found(part) => (part, Event::GearFault),
                CareNews::Broke(part) => (part, Event::CoolerBroke),
                CareNews::VendorFixed(part) => (part, Event::VendorFixed),
            };
            let unit = registry.power_unit.get(&part).map(|e| e.name.as_str());
            let strip = || registry.pdu.get(&part).map(|e| e.name.as_str());
            let cooler = || registry.cooling_unit.get(&part).map(|e| e.name.as_str());
            let name = unit.or_else(strip).or_else(cooler).unwrap_or("");
            self.business.tell(self.date, "", name, event);
        }
    }

    /// Orders the upkeep that is due, and at the technician level new cables
    /// for those that have failed.
    fn order_upkeep_due(&mut self, registry: &Registry) {
        let chores = self.level_of(Skill::Chores);
        let planned = self
            .business
            .planned_jobs(registry, &self.plant, &self.campus);
        let mut due: Vec<(u32, Job, Option<u32>)> = self
            .plant
            .upkeep_due_but(registry, self.tick, chores, &planned)
            .into_iter()
            .map(|(gear, job)| (gear, job, None))
            .collect();
        let by_plans =
            self.business
                .maintenance_due(registry, &self.plant, &self.campus, self.tick);
        due.extend(by_plans.into_iter().map(|(g, j, p)| (g, j, Some(p))));
        for (gear, job, plan) in due {
            let cost = self.upkeep_cost(registry, gear, job);
            if self.company.can_pay(cost) && self.plant.order_upkeep(registry, gear, job).is_ok() {
                self.company.cash = self.company.cash.minus(cost);
                self.business.record_upkeep(cost);
                if let Some(plan) = plan {
                    self.business.note_given(gear, job, plan, self.tick);
                }
            }
        }
        if self.level_of(Skill::Cabling) != Complexity::Technician {
            return;
        }
        let failed: Vec<u32> = self
            .plant
            .failed_cables()
            .map(|(id, _)| id)
            .filter(|&id| !self.plant.replacing_cable(id))
            .collect();
        for id in failed {
            let (mut plant, mut shop) = (self.plant.clone(), self.shop.clone());
            let when = (self.date, self.tick);
            if let Ok(cost) = plant.replace_cable(registry, &self.campus, &mut shop, when, id)
                && self.company.can_pay(cost)
            {
                (self.plant, self.shop) = (plant, shop);
                self.company.cash = self.company.cash.minus(cost);
            }
        }
    }

    /// The trucks calling at the site.
    pub fn street(&self) -> &Street {
        &self.street
    }

    /// Past days, oldest first.
    /// Minutes of service owed to clients over the last 30 days, today among
    /// them, and how many of those they went without.
    pub fn service_record(&self) -> (u64, u64) {
        let past = self.history.iter().rev().take(29).filter_map(|d| d.usage);
        past.chain([self.business.usage()])
            .fold((0, 0), |(owed, down), day| {
                (owed + day.service_minutes, down + day.down_minutes)
            })
    }

    pub fn history(&self) -> impl Iterator<Item = &DaySummary> {
        self.history.iter()
    }

    /// Advances one game minute. `registry` must be the content the game was
    /// started with.
    pub fn step(&mut self, registry: &Registry) {
        self.tick += 1;
        if self.minute_of_day() == 0 {
            self.end_day(registry, true);
            self.for_each_stored(|game| game.end_day(registry, false));
            self.date = self.date.next();
            self.new_weather(registry);
            self.for_each_stored(|game| game.new_weather(registry));
        }
        self.step_minute(registry);
        self.for_each_stored(|game| game.step_minute(registry));
        self.deliver_transit();
        // Which sites are serving, for the next minute's failover.
        let here = self.sites.current;
        self.sites.serving.insert(here, self.business.serving);
        let stored: Vec<(u32, bool)> = self
            .sites
            .stored
            .iter()
            .map(|(&id, world)| (id, world.business.serving))
            .collect();
        self.sites.serving.extend(stored);
    }

    /// Runs something for each site that is not on view, as if it were.
    fn for_each_stored(&mut self, mut each: impl FnMut(&mut Self)) {
        let ids: Vec<u32> = self.sites.stored.keys().copied().collect();
        for id in ids {
            if let Some(mut world) = self.sites.stored.remove(&id) {
                let on_view = self.sites.current;
                self.swap_world(&mut world);
                self.sites.current = id;
                each(self);
                self.sites.current = on_view;
                self.swap_world(&mut world);
                self.sites.stored.insert(id, world);
            }
        }
    }

    /// Trades the site on view for another.
    pub(crate) fn swap_world(&mut self, other: &mut World) {
        use std::mem::swap;
        swap(&mut self.campus, &mut other.campus);
        swap(&mut self.shop, &mut other.shop);
        swap(&mut self.plant, &mut other.plant);
        swap(&mut self.business, &mut other.business);
        swap(&mut self.street, &mut other.street);
        swap(&mut self.history, &mut other.history);
        swap(&mut self.grid, &mut other.grid);
        swap(&mut self.weather, &mut other.weather);
        swap(&mut self.planning, &mut other.planning);
        swap(&mut self.moves, &mut other.moves);
        swap(&mut self.style, &mut other.style);
        swap(&mut self.disasters, &mut other.disasters);
    }

    /// One minute of one site.
    fn step_minute(&mut self, registry: &Registry) {
        let now = self.tick;
        self.step_disasters(registry);
        self.campus.call_trucks(now, &mut self.street);
        self.shop.call_trucks(now, &mut self.street);
        // Work kept for some of the staff, for this minute.
        let held = self.business.work_holds(registry, &self.plant, now);
        self.plant.hold_work(held);
        self.plant.call_truck(&self.campus, now, &mut self.street);
        self.street.step(now);
        self.campus.step(now, &mut self.street);
        self.step_supplies(registry);
        let vendors = self.plant.step_vendors(registry, now);
        self.tell_care(registry, vendors);
        self.plant.step_cables(now);
        let delivered = self.shop.step(now, &mut self.street);
        for order in &delivered {
            self.plant.receive(registry, &mut self.rng, order);
        }
        if !delivered.is_empty() {
            self.plant.claim();
        }
        for sale in self.shop.step_sales(now, &mut self.street) {
            let paid = sale.price();
            self.company.cash = self.company.cash.plus(paid);
            self.business.record_resale(paid);
            let event = if paid < sale.quoted() {
                Event::SoldForLess
            } else {
                Event::Sold
            };
            let count = sale.count().to_string();
            self.business.tell(self.date, "", &count, event);
        }
        self.step_plans(registry, !delivered.is_empty());
        self.step_moves(registry);
        let minute = self.minute_of_day();
        let hands = self.business.hands(registry, minute);
        let (mut finished, worked) =
            self.plant
                .step_tech(registry, &self.campus, (now, &hands), &mut self.street);
        self.plant.release_work();
        let rest_bonus = self.style.rest_bonus(registry, &self.campus);
        self.business
            .after_minute(registry, self.date, &worked, minute, rest_bonus);
        let power = self.level_of(Skill::Power);
        let mut failed = self.plant.step_switches(registry, &self.campus);
        failed.extend(self.plant.step_power(registry, &self.campus, power));
        self.plant.step_trees(registry, &self.campus);
        self.tell_care(registry, failed);
        let weather = Conditions {
            outside: self.outside_temperature(registry),
            water_line_ml: self.campus.capacity(Service::Water) * 1000,
        };
        let cooling = self.level_of(Skill::Cooling);
        for news in self
            .plant
            .step_climate(registry, &self.campus, weather, cooling)
        {
            self.tell_heat(news);
        }
        if self.tick.is_multiple_of(60) {
            self.step_humidity(registry);
            if self.level_of(Skill::Cooling) == Complexity::Technician {
                self.auto_lines(registry);
                self.auto_pipes(registry);
                self.auto_ducts(registry);
            }
            if self.level_of(Skill::Cabling) == Complexity::Technician {
                self.auto_cable(registry);
            }
            self.order_upkeep_due(registry);
        }
        let mut finished_here = Vec::new();
        for one in finished.drain(..) {
            match one {
                Done::Upkeep { gear, job } => {
                    let news = self.plant.upkeep_done(registry, gear, job, (now, power));
                    self.tell_care(registry, news.into_iter().collect());
                }
                Done::Tested(link) => self.plant.cable_tested(link, now),
                other => finished_here.push(other),
            }
        }
        let (business, mut ground) = self.ground(registry);
        for one in finished_here {
            match one {
                Done::Ticket(number) => business.resolve(&mut ground, number),
                Done::Swap { gear, slot } => business.swap_done(&mut ground, gear, slot),
                Done::Repair { gear, part } => business.repair_done(&mut ground, gear, part),
                Done::Upkeep { .. } | Done::Tested(_) => {}
            }
        }
        business.step(&mut ground);
    }

    /// For a game saved before servers had management controllers. Where
    /// cables run by themselves, the controllers get theirs.
    pub(crate) fn give_old_save_hardware(&mut self, registry: &Registry) {
        if self.level_of(Skill::Cabling) == Complexity::Technician {
            let servers: Vec<u32> = self
                .plant
                .gear()
                .filter(|(_, g)| crate::plant::management_port(registry, &g.kind).is_some())
                .map(|(id, _)| id)
                .collect();
            self.plant.want_cables(servers);
        }
        self.business
            .tell(self.date, "", "", Event::HardwareArrives);
    }

    /// For a game saved before cooling equipment wore or tanks wanted
    /// checks.
    pub(crate) fn give_old_save_upkeep(&mut self) {
        self.plant.freshen_gear(self.tick);
        self.business.tell(self.date, "", "", Event::UpkeepArrives);
    }

    /// For a game saved before computer room units cooled whole rooms, ducts
    /// came and open frames let hot air by.
    pub(crate) fn give_old_save_airflow(&mut self) {
        self.business.tell(self.date, "", "", Event::AirflowChanges);
    }

    /// For a game saved before drives had any wear.
    pub(crate) fn guess_drive_wear(&mut self, registry: &Registry) {
        self.business
            .guess_wear(registry, &mut self.plant, &mut self.rng);
    }

    /// Someone tries to break into a server or switch, for tests.
    #[doc(hidden)]
    pub fn pretend_intrusion(&mut self, registry: &Registry, target: u32) {
        let network = self.network(registry);
        let (business, mut ground) = self.ground(registry);
        business.intrude(&mut ground, &network, target);
    }

    /// The business, and the rest of the game as it sees it.
    pub(crate) fn ground<'a>(
        &'a mut self,
        registry: &'a Registry,
    ) -> (&'a mut Business, Ground<'a>) {
        let place = self.plant.place().cloned();
        let partner_up = self.partner_up(registry);
        let wage_percent = place
            .as_ref()
            .and_then(|p| registry.place.get(p))
            .map_or(100, |p| p.spec.wage_percent);
        let ground = Ground {
            registry,
            plant: &mut self.plant,
            shop: &mut self.shop,
            campus: &mut self.campus,
            company: &mut self.company,
            rng: &mut self.rng,
            date: self.date,
            now: self.tick,
            place,
            sites: self.sites.count(),
            partner_up,
            wage_percent,
        };
        (&mut self.business, ground)
    }

    /// The end of a day at the site on view. Only one site pays the interest on
    /// the company's loan.
    fn end_day(&mut self, registry: &Registry, pays_interest: bool) {
        self.plant.end_hot_day();
        if self.day_number().is_multiple_of(crate::plant::ROTATE_DAYS)
            && self.level_of(Skill::Cooling) == Complexity::Expert
        {
            self.plant.take_turns(registry, &self.campus);
        }
        let company = &mut self.company;
        let interest = if pays_interest {
            let accrued = i128::from(company.loan.cents()) * i128::from(company.loan_rate_bps)
                + i128::from(company.interest_remainder);
            let interest =
                Money::from_cents(i64::try_from(accrued / INTEREST_DIVISOR).unwrap_or(i64::MAX));
            company.interest_remainder = (accrued % INTEREST_DIVISOR) as u32;
            company.cash = company.cash.minus(interest);
            interest
        } else {
            Money::ZERO
        };

        // A twelfth of a year's fees each month, charged by the day.
        let accrued =
            i128::from(self.campus.monthly_fees().cents()) * 12 + i128::from(company.fee_remainder);
        let utilities =
            Money::from_cents(i64::try_from(accrued / DAYS_PER_YEAR).unwrap_or(i64::MAX));
        company.fee_remainder = (accrued % DAYS_PER_YEAR) as u32;
        company.cash = company.cash.minus(utilities);

        self.business.record_charges(interest, utilities);
        let contracts = self.contract_fees(registry);
        let company = &mut self.company;
        let accrued = i128::from(contracts.cents()) * 12 + i128::from(company.upkeep_remainder);
        let due = Money::from_cents(i64::try_from(accrued / DAYS_PER_YEAR).unwrap_or(i64::MAX));
        company.upkeep_remainder = (accrued % DAYS_PER_YEAR) as u32;
        company.cash = company.cash.minus(due);
        self.business.record_upkeep(due);
        self.charge_disaster_fees(registry);
        self.charge_links();
        let drawn = self.plant.take_water_drawn();
        let price = water_price(registry, &self.campus);
        let owed = u128::from(drawn) * u128::from(price) + u128::from(self.company.water_remainder);
        // Millilitres at cents for a thousand litres make cents a million
        // times over.
        let water = Money::from_cents(i64::try_from(owed / 1_000_000).unwrap_or(i64::MAX));
        self.company.water_remainder = (owed % 1_000_000) as u32;
        self.company.cash = self.company.cash.minus(water);
        self.business.record_water(water);
        // The licences of routers' operating systems, likewise.
        let monthly = self.plant.net_licence_cents(registry);
        let company = &mut self.company;
        let accrued = i128::from(monthly) * 12 + i128::from(company.licence_remainder);
        let due = Money::from_cents(i64::try_from(accrued / DAYS_PER_YEAR).unwrap_or(i64::MAX));
        company.licence_remainder = (accrued % DAYS_PER_YEAR) as u32;
        company.cash = company.cash.minus(due);
        self.business.record_licences(due);
        let (business, mut ground) = self.ground(registry);
        business.end_day(&mut ground);
        self.charge_tax(registry);
        let ledger = self.business.close_day();

        if self.history.len() == HISTORY_DAYS {
            self.history.pop_front();
        }
        self.history.push_back(DaySummary {
            date: self.date,
            ledger,
            closing_cash: self.company.cash,
            clients: self.business.in_service(),
            usage: Some(self.business.close_usage()),
        });
        let roll = self.grid.roll(7);
        self.plant.fuel.drift(roll);
        self.age_equipment(registry);
    }

    /// The heat waves, and the news of them. A game where nothing goes wrong
    /// has none.
    fn new_weather(&mut self, registry: &Registry) {
        self.plan_disasters(registry);
        let region = self.plant.climate(registry);
        let day = self.tick / u64::from(TICKS_PER_DAY);
        let wanted = self.difficulty.terms().outage_percent > 0;
        for news in self.weather.new_day(region, day, self.date, wanted) {
            let (days, lasting, event) = match news {
                WeatherNews::Forecast {
                    in_days,
                    days,
                    cold,
                } => (
                    in_days.to_string(),
                    days.to_string(),
                    if cold {
                        Event::ColdSnapForecast
                    } else {
                        Event::HeatWaveForecast
                    },
                ),
                WeatherNews::Begins { cold } => (
                    String::new(),
                    String::new(),
                    if cold {
                        Event::ColdSnapBegins
                    } else {
                        Event::HeatWaveBegins
                    },
                ),
                WeatherNews::Ends { cold } => (
                    String::new(),
                    String::new(),
                    if cold {
                        Event::ColdSnapEnds
                    } else {
                        Event::HeatWaveEnds
                    },
                ),
            };
            self.business.tell(self.date, &days, &lasting, event);
        }
    }

    /// The heat waves, those forecast among them.
    pub fn weather(&self) -> &Weather {
        &self.weather
    }

    /// For tests: the weather, to bring a heat wave.
    #[doc(hidden)]
    pub fn weather_mut(&mut self) -> &mut Weather {
        &mut self.weather
    }

    /// Today, counted from the start of the game.
    pub fn day_number(&self) -> u64 {
        self.tick / u64::from(TICKS_PER_DAY)
    }

    /// Gives a game saved before there were heat waves its own.
    pub(crate) fn prepare_weather(&mut self) {
        let seed = self.tick ^ self.company.cash.cents() as u64;
        self.weather = Weather::new(seed);
    }

    /// A fingerprint of the whole state, for detecting divergence.
    pub fn hash(&self) -> u64 {
        let bytes = postcard::to_stdvec(self).expect("game state is always serializable");
        fnv1a64(&bytes)
    }
}

/// The price of a thousand litres in hundredths, across the water connections
/// in service by how much each can carry.
pub(crate) fn water_price(registry: &Registry, campus: &Campus) -> u64 {
    let (mut sum, mut capacity) = (0u64, 0u64);
    for (_, hookup) in campus.hookups() {
        let Some(line) = &hookup.active else {
            continue;
        };
        if line.service != Service::Water {
            continue;
        }
        if let Some(plan) = registry.utility_plan.get(&line.plan) {
            sum += u64::from(plan.spec.m3_price_cents) * u64::from(line.capacity);
            capacity += u64::from(line.capacity);
        }
    }
    sum.checked_div(capacity).unwrap_or(0)
}

/// What a part of the power gear or a pump lists at, in whole units.
fn list_price(registry: &Registry, part: &Id) -> i64 {
    let unit = registry.power_unit.get(part).map(|e| e.spec.listing.price);
    let strip = || registry.pdu.get(part).map(|e| e.spec.listing.price);
    let cooler = || {
        registry
            .cooling_unit
            .get(part)
            .map(|e| e.spec.listing.price)
    };
    unit.or_else(strip).or_else(cooler).unwrap_or(0)
}
