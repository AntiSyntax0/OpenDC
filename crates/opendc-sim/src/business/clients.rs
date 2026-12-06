//! The clients: signing them up, getting them going, keeping them content and
//! seeing them off.

use std::collections::BTreeSet;

use opendc_data::defs::{ProductKind, Sizing};
use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Arrears, Business, Event, Ground, PlanAddon, PlanTerms, at_percent, going_rate};
use crate::plant::{Network, PowerFlow};
use crate::{CommandError as E, Money};

/// Satisfaction runs from nothing to this.
const CONTENT: u16 = 1000;
const FIRST_SATISFACTION: u16 = 750;
/// How long the copy of a client's data takes to take over from a server that
/// has stopped, in minutes.
pub const FAILOVER_MINUTES: u16 = 10;
/// Of clients signing at a company with several sites, how many ask for a
/// redundancy contract, in percent.
const REDUNDANT_PERCENT: u32 = 15;
/// What a redundancy contract pays more, in percent.
pub const REDUNDANT_PREMIUM: u64 = 35;

/// Days a month of a term counts as.
pub(super) const DAYS_PER_MONTH: u32 = 30;
/// Days of waiting for service before it starts to grate, and before they give
/// up. Colocation clients allow more, as they have to ship their gear.
const SETUP_GRACE_DAYS: u32 = 3;
const SETUP_LIMIT_DAYS: u32 = 7;
const COLO_LIMIT_DAYS: u32 = 14;
/// How long a system that has gone without maintenance stays down.
pub(super) const UNPATCHED_MINUTES: u16 = 4 * 60;
/// Satisfaction, of 1000, gained each day by a managed client who is well
/// looked after, and lost by each one while there are more than the desks can
/// see to.
const WELL_CARED: i64 = 3;
const STRETCHED: i64 = 4;
/// Minutes from being ready to going into service.
const SETUP_MINUTES: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ClientState {
    /// Waiting for the player to accept their order.
    Requested,
    /// Accepted, and waiting for service to begin.
    Setup,
    Active,
    /// Cut off until they pay what they owe. Their room is kept.
    Suspended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leaving {
    /// Did not renew.
    Cancelled,
    /// Left in annoyance.
    Unhappy,
    /// Gave up waiting for service to begin.
    GaveUp,
    /// The player turned them down.
    Declined,
    /// The player ended their service.
    Dropped,
    /// Left without paying what they owed.
    Unpaid,
    /// Went to a rival.
    Rival,
}

/// Rack space kept for a colocation client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub rack: u32,
    /// The lowest unit, counted from 1.
    pub unit: u8,
    pub units: u8,
}

/// What stands between a colocation client and service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Waiting {
    /// No free outlet on a power strip in the rack.
    Outlet,
    /// No free port on a switch that a cable can reach.
    SwitchPort,
    /// Not enough cash for the cables.
    Funds,
}

/// Enough to find the 95th percentile of the longest month.
const PEAKS_KEPT: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    pub number: u32,
    pub name: String,
    pub segment: Id,
    /// The plan they bought.
    pub plan: u32,
    /// What they signed up for, which may differ from the plan as it is now.
    pub terms: PlanTerms,
    /// What they really need.
    pub need: Sizing,
    /// The add-ons they take.
    pub addons: Vec<Id>,
    /// The length of a term in months.
    pub months: u8,
    pub state: ClientState,
    /// The server that runs their service.
    pub host: Option<u32>,
    /// The server that holds their backups, the gigabytes, and whether they
    /// are on solid state drives.
    pub backup: Option<(u32, u32, bool)>,
    /// Colocation: the rack space that is theirs.
    pub spans: Vec<Span>,
    /// Colocation: how many pieces of gear they send.
    pub boxes: u8,
    pub waiting: Option<Waiting>,
    pub since: Date,
    /// The day number when they signed or went into service.
    pub(super) state_day: u32,
    /// The day number when their term is up.
    pub renews_day: u32,
    pub satisfaction: u16,
    /// How much traffic they send, in percent of what they said.
    pub(super) appetite: u8,
    pub(super) setup_wait: u16,
    /// Minutes out of service today, and this month.
    pub down_minutes: u16,
    pub month_down: u32,
    /// Hours of slow service today.
    pub slow_hours: u8,
    /// Whether they have been slow in the hour being measured.
    pub slow_now: bool,
    /// Minutes in a row the client has been without their own server, for
    /// telling when a copy has taken over.
    #[serde(default)]
    pub gap_minutes: u16,
    pub month_traffic_mb: u64,
    /// Burstable plans: how many hours of this month have been measured, and
    /// the busiest of them in kilobits a second, busiest first.
    pub(super) samples: u16,
    pub(super) peaks: Vec<u32>,
    pub(super) month_watt_minutes: u64,
    pub(super) month_minutes: u32,
    pub(super) pay_remainder: u32,
    /// Whether they have already had their chance today to complain of an
    /// outage, and of slowness.
    pub(super) complained: (bool, bool),
    /// Days of a sales promotion left, and its percent off.
    pub promo: Option<(u16, u8)>,
    /// Prices that take over at the next renewal.
    pub next_price: Option<(Money, Vec<PlanAddon>)>,
    /// What they owe, while they are behind with it.
    #[serde(default)]
    pub arrears: Option<Arrears>,
    /// Minutes their system stays down for want of maintenance.
    #[serde(default)]
    pub unpatched: u16,
    /// For a client who is kept apart: the VLAN they are in.
    #[serde(default)]
    pub vlan: Option<u16>,
    /// While equipment of theirs is being moved after notice: how much less
    /// they mind being down, in percent.
    #[serde(default)]
    pub excused: u8,
    /// Whether that ends once this day has been judged.
    #[serde(default)]
    pub(super) excuse_over: bool,
    /// Where on the map the client is, which decides how long their messages
    /// take to reach the site.
    #[serde(default)]
    pub home: Option<Id>,
    /// A client on a redundancy contract: they pay more, and are only kept
    /// content if another site of the company can take over.
    #[serde(default)]
    pub redundant: bool,
}

impl Client {
    /// What they pay a month, before any promotion.
    pub fn monthly_price(&self) -> Money {
        let full = self
            .terms
            .addons
            .iter()
            .filter(|a| self.addons.contains(&a.addon))
            .fold(self.terms.price, |sum, a| sum.plus(a.price));
        let off = i64::from(self.terms.discount(self.months));
        Money::from_cents(full.cents().saturating_mul(100 - off) / 100)
    }

    /// Takes note of an hour's traffic, for the 95th percentile.
    pub(super) fn sample(&mut self, kbps: u64) {
        let kbps = u32::try_from(kbps).unwrap_or(u32::MAX);
        self.samples = self.samples.saturating_add(1);
        let at = self.peaks.partition_point(|&p| p >= kbps);
        if at < PEAKS_KEPT {
            self.peaks.insert(at, kbps);
            self.peaks.truncate(PEAKS_KEPT);
        }
    }

    /// The 95th percentile of this month's hours so far, in kilobits a second:
    /// the busiest one hour in twenty is thrown away, and this is the busiest
    /// of the rest.
    pub fn percentile_95(&self) -> u32 {
        let thrown = usize::from(self.samples / 20);
        let at = thrown.min(self.peaks.len().saturating_sub(1));
        self.peaks.get(at).copied().unwrap_or(0)
    }

    /// What they pay a month today.
    pub fn price_today(&self) -> Money {
        let price = self.monthly_price();
        match self.promo {
            Some((_, percent)) => {
                Money::from_cents(price.cents() * (100 - i64::from(percent)) / 100)
            }
            None => price,
        }
    }

    pub(super) fn reprice(&mut self, registry: &Registry, plan: &PlanTerms, keep_old_prices: bool) {
        // What was sold stays as it was, and so do the prices of add-ons the
        // plan no longer offers.
        let addons: Vec<PlanAddon> = self
            .terms
            .addons
            .iter()
            .map(|old| plan.addon(&old.addon).unwrap_or(old).clone())
            .collect();
        // The price of the same size under the plan as it is now.
        let price = super::fit(registry, plan, &self.terms.size).map_or(plan.price, |s| s.price);
        let new = (price, addons);
        let same = new == (self.terms.price, self.terms.addons.clone());
        self.next_price = (!keep_old_prices && !same).then_some(new);
        self.terms.overage_tb = plan.overage_tb;
        self.terms.overage_mbps = plan.overage_mbps;
        self.terms.overage_kwh = plan.overage_kwh;
    }

    /// How much their custom counts towards a good name.
    pub(super) fn weight(&self) -> i64 {
        match self.terms.product {
            ProductKind::Vps | ProductKind::Service => 1,
            ProductKind::Dedicated => 3,
            ProductKind::Colo => match (self.terms.size.cage_racks, self.terms.size.units) {
                (1.., _) => 10,
                (_, 42..) => 6,
                (_, 21..) => 4,
                (_, 10..) => 3,
                _ => 2,
            },
        }
    }

    fn feel(&mut self, change: i64) {
        let new = i64::from(self.satisfaction) + change;
        self.satisfaction = new.clamp(0, i64::from(CONTENT)) as u16;
    }

    pub(super) fn upset(&mut self, by: i64) {
        self.feel(-by);
    }

    pub(super) fn please(&mut self, by: i64) {
        self.feel(by);
    }
}

/// An order that is about to become a client.
pub(super) struct Signing {
    pub segment: Id,
    pub plan: u32,
    pub terms: PlanTerms,
    pub need: Sizing,
    pub addons: Vec<Id>,
    pub months: u8,
}

/// How a client's price strikes them, in percent of the going rate.
fn strikes(market: u16, registry: &Registry, client: &Client) -> i64 {
    let taken: Vec<PlanAddon> = client
        .terms
        .addons
        .iter()
        .filter(|a| client.addons.contains(&a.addon))
        .cloned()
        .collect();
    let rate = going_rate(registry, &client.terms).plus(Business::addon_worth(registry, &taken));
    let worth = at_percent(rate, market).cents();
    let ratio = client.monthly_price().cents().saturating_mul(100) / worth.max(1);
    let sensitivity = registry
        .segment
        .get(&client.segment)
        .map_or(100, |s| i64::from(s.spec.price_percent));
    100 + (ratio - 100) * sensitivity / 100
}

/// The days between rounds of maintenance for a client whose system the
/// company looks after.
pub(super) fn care_days(registry: &Registry, client: &Client) -> Option<u16> {
    client
        .addons
        .iter()
        .filter_map(|a| registry.addon.get(a))
        .map(|a| a.spec.care_days)
        .filter(|&days| days > 0)
        .min()
}

/// The chance in percent that a client does not renew.
fn churn_percent(satisfaction: u16, strikes: i64) -> u32 {
    let base = match satisfaction {
        700.. => 1,
        500..700 => 10,
        300..500 => 40,
        _ => 90,
    };
    base + u32::try_from((strikes - 120).max(0) / 2).unwrap_or(100)
}

impl Business {
    /// Takes note that a client's downtime is for a move they were told of.
    pub(crate) fn excuse_client(&mut self, number: u32, relief: u8) {
        if let Some(client) = self.clients.get_mut(&number) {
            (client.excused, client.excuse_over) = (relief, false);
        }
    }

    pub(crate) fn end_excuse(&mut self, number: u32) {
        if let Some(client) = self.clients.get_mut(&number) {
            client.excuse_over = true;
        }
    }

    pub(crate) fn upset_client(&mut self, number: u32, by: i64) {
        if let Some(client) = self.clients.get_mut(&number) {
            client.upset(by);
        }
    }

    pub fn clients(&self) -> impl Iterator<Item = &Client> {
        self.clients.values()
    }

    pub fn client(&self, number: u32) -> Option<&Client> {
        self.clients.get(&number)
    }

    /// What the clients in service pay a month between them.
    pub fn monthly_sales(&self) -> Money {
        self.clients
            .values()
            .filter(|c| c.state == ClientState::Active)
            .fold(Money::ZERO, |sum, c| sum.plus(c.price_today()))
    }

    /// A name for a new client. Every name of their kind is given out once
    /// before any is given out again.
    fn new_name(&mut self, ground: &mut Ground<'_>, segment: &Id) -> String {
        let names = ground
            .registry
            .segment
            .get(segment)
            .map(|s| s.spec.names.as_slice())
            .unwrap_or_default();
        let used = |name: &String| self.names_used.get(name).copied().unwrap_or(0);
        let Some(fewest) = names.iter().map(used).min() else {
            return "Client".to_owned();
        };
        let taken = |name: &str| self.clients.values().any(|c| c.name == name);
        let due: Vec<&String> = names.iter().filter(|n| used(n) == fewest).collect();
        // Rather one that nobody goes by now.
        let free: Vec<&String> = due.iter().copied().filter(|n| !taken(n)).collect();
        let from = if free.is_empty() { &due } else { &free };
        let base = from[ground.rng.below(from.len() as u32) as usize];
        let name = if taken(base) {
            (2..)
                .map(|n| format!("{base} {n}"))
                .find(|name| !taken(name))
                .unwrap_or_default()
        } else {
            base.clone()
        };
        *self.names_used.entry(base.clone()).or_default() += 1;
        name
    }

    /// Counts the names that clients go by as given out, for a game saved
    /// before count was kept.
    pub(crate) fn count_names_in_use(&mut self, registry: &Registry) {
        for client in self.clients.values() {
            let Some(segment) = registry.segment.get(&client.segment) else {
                continue;
            };
            let names = &segment.spec.names;
            // A second client of a name has a number after it.
            let base = client
                .name
                .rsplit_once(' ')
                .filter(|(_, number)| number.parse::<u32>().is_ok())
                .map(|(base, _)| base)
                .filter(|base| names.iter().any(|n| n == base))
                .unwrap_or(&client.name);
            *self.names_used.entry(base.to_owned()).or_default() += 1;
        }
    }

    /// Takes an order, if there is room for it.
    pub(super) fn sign(&mut self, ground: &mut Ground<'_>, signing: Signing) -> bool {
        let room = if signing.terms.product == ProductKind::Colo {
            self.find_space(ground.registry, ground.plant, ground.campus, &signing.terms)
                .is_some()
        } else {
            self.lodging(
                ground.registry,
                ground.plant,
                &signing.terms,
                &signing.addons,
            )
            .is_some()
        };
        if !room {
            return false;
        }
        let name = self.new_name(ground, &signing.segment);
        let number = self.next_number();
        let promo = signing
            .terms
            .promo
            .map(|p| (u16::from(p.months) * DAYS_PER_MONTH as u16, p.percent));
        let client = Client {
            number,
            name,
            segment: signing.segment,
            plan: signing.plan,
            terms: signing.terms,
            need: signing.need,
            addons: signing.addons,
            months: signing.months,
            state: ClientState::Requested,
            host: None,
            backup: None,
            spans: Vec::new(),
            boxes: 0,
            waiting: None,
            since: ground.date,
            state_day: self.day,
            renews_day: 0,
            satisfaction: FIRST_SATISFACTION,
            appetite: 40 + ground.rng.below(81) as u8,
            setup_wait: SETUP_MINUTES,
            down_minutes: 0,
            month_down: 0,
            slow_hours: 0,
            slow_now: false,
            gap_minutes: 0,
            month_traffic_mb: 0,
            samples: 0,
            peaks: Vec::new(),
            month_watt_minutes: 0,
            month_minutes: 0,
            pay_remainder: 0,
            complained: (false, false),
            promo,
            next_price: None,
            arrears: None,
            unpatched: 0,
            vlan: None,
            excused: 0,
            excuse_over: false,
            home: crate::geo::roll_home(ground.registry, ground.place.as_ref(), ground.rng),
            // Only a company with a second site is asked.
            redundant: ground.sites > 1 && ground.rng.below(100) < REDUNDANT_PERCENT,
        };
        let (who, plan) = (client.name.clone(), client.terms.name.clone());
        let approval = client.terms.approval
            || self
                .approval
                .holds(client.terms.product, client.monthly_price());
        self.clients.insert(number, client);
        if approval {
            self.tell(ground.date, &who, &plan, Event::Asked);
        } else if self.begin_setup(ground, number).is_err() {
            self.clients.remove(&number);
            return false;
        }
        true
    }

    /// Sets room aside for a client, and has colocation clients ship their
    /// gear.
    fn begin_setup(&mut self, ground: &mut Ground<'_>, number: u32) -> Result<(), E> {
        let client = self.clients.get(&number).ok_or(E::UnknownClient)?;
        let (terms, addons) = (client.terms.clone(), client.addons.clone());
        if terms.product == ProductKind::Colo {
            let spans = self
                .find_space(ground.registry, ground.plant, ground.campus, &terms)
                .ok_or(E::NoRoom)?;
            self.ship(ground, number, spans);
        } else {
            let lodging = self
                .lodging(ground.registry, ground.plant, &terms, &addons)
                .ok_or(E::NoRoom)?;
            if let Some(client) = self.clients.get_mut(&number) {
                client.host = Some(lodging.host);
                client.backup = lodging.backup;
            }
        }
        let day = self.day;
        let Some(client) = self.clients.get_mut(&number) else {
            return Ok(());
        };
        client.state = ClientState::Setup;
        client.state_day = day;
        client.since = ground.date;
        let (who, plan) = (client.name.clone(), client.terms.name.clone());
        self.tell(ground.date, &who, &plan, Event::Signed);
        Ok(())
    }

    /// The orders that wait but that the rules would now accept.
    pub(super) fn waiting_orders(&self) -> Vec<u32> {
        let approval = &self.approval;
        let mut ready = Vec::new();
        for client in self.clients.values() {
            let held = client.terms.approval
                || approval.holds(client.terms.product, client.monthly_price());
            if client.state == ClientState::Requested && !held {
                ready.push(client.number);
            }
        }
        ready
    }

    pub(crate) fn answer_request(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        accept: bool,
    ) -> Result<(), E> {
        let client = self.clients.get(&number).ok_or(E::UnknownClient)?;
        if client.state != ClientState::Requested {
            return Err(E::NothingToDo);
        }
        if accept {
            self.begin_setup(ground, number)
        } else {
            self.leave(ground, number, Leaving::Declined);
            Ok(())
        }
    }

    pub(crate) fn drop_client(&mut self, ground: &mut Ground<'_>, number: u32) -> Result<(), E> {
        if !self.clients.contains_key(&number) {
            return Err(E::UnknownClient);
        }
        self.leave(ground, number, Leaving::Dropped);
        Ok(())
    }

    pub(super) fn leave(&mut self, ground: &mut Ground<'_>, number: u32, why: Leaving) {
        let Some(client) = self.clients.remove(&number) else {
            return;
        };
        self.close_tickets(ground.plant, number);
        if client.terms.product == ProductKind::Colo {
            ground.shop.recall_client(number);
            ground.plant.hand_back(number);
        } else if client.terms.product == ProductKind::Dedicated
            && let Some(host) = client.host
            && matches!(client.state, ClientState::Active | ClientState::Suspended)
            && self.hosted(host).next().is_none()
        {
            // The next one gets a clean machine.
            self.wipe(ground.registry, host);
        }
        self.note_departed(number, why, &client);
        let points = match why {
            Leaving::Cancelled | Leaving::Declined | Leaving::Unpaid | Leaving::Rival => 0,
            Leaving::Unhappy | Leaving::GaveUp => 2,
            Leaving::Dropped => 3,
        };
        self.credit(-points * client.weight() * 1000);
        self.tell(
            ground.date,
            &client.name,
            &client.terms.name,
            Event::Left(why),
        );
    }

    /// Starts those who are ready, and notes who is out of service.
    pub(super) fn watch_clients(
        &mut self,
        ground: &mut Ground<'_>,
        power: &PowerFlow,
        network: &Network,
    ) {
        let step = super::SAMPLE_MINUTES as u16;
        let mut ready = Vec::new();
        let (mut active, mut active_up) = (0u32, 0u32);
        let broken = self.out_of_service();
        let reach = self.reach(ground.plant, ground.registry, network);
        for client in self.clients.values_mut() {
            if client.state == ClientState::Requested {
                continue;
            }
            let (up, watts) = if client.terms.product == ProductKind::Colo {
                let mut count = 0;
                let mut online = 0;
                let mut watts = 0;
                for (id, _) in ground.plant.client_gear(client.number) {
                    count += 1;
                    online += u8::from(network.online.contains_key(&id));
                    watts += power.devices.get(&id).map_or(0, |d| d.watts);
                }
                (count == client.boxes && online == count, watts)
            } else {
                let up = client.host.is_some_and(|host| {
                    network.online.contains_key(&host)
                        && !broken.contains(&host)
                        && self.members.get(&host).is_some_and(|m| m.install_left == 0)
                });
                (up, 0)
            };
            match client.state {
                ClientState::Setup if up => {
                    client.setup_wait = client.setup_wait.saturating_sub(step);
                    if client.setup_wait == 0 {
                        ready.push(client.number);
                    }
                }
                ClientState::Active => {
                    active += 1;
                    active_up += u32::from(up);
                    self.usage.service_minutes += u64::from(step);
                    // With a live copy, a stopped server is covered by the
                    // copy's after a short gap.
                    let copy = client.backup.is_some_and(|(server, ..)| {
                        network.online.contains_key(&server) && !broken.contains(&server)
                    }) && client
                        .addons
                        .iter()
                        .any(|a| ground.registry.addon.get(a).is_some_and(|a| a.spec.replica));
                    client.gap_minutes = if up {
                        0
                    } else {
                        client.gap_minutes.saturating_add(step)
                    };
                    // Another site, over a link, takes a redundant client over.
                    let abroad = client.redundant && ground.partner_up;
                    let covered = (copy || abroad) && client.gap_minutes > FAILOVER_MINUTES;
                    let up = up || covered;
                    // A machine slowed by heat gives half the service.
                    let slowed = client.host.is_some_and(|host| {
                        ground
                            .plant
                            .item(host)
                            .is_some_and(|g| g.climate.stage == crate::plant::HeatStage::Throttled)
                    });
                    let sample = ground.now / u64::from(super::SAMPLE_MINUTES);
                    let flooded = reach.down == Some(client.number)
                        || (reach.slows_all && sample.is_multiple_of(2));
                    if !up
                        || flooded
                        || client.unpatched > 0
                        || (slowed && sample.is_multiple_of(2))
                    {
                        self.usage.down_minutes += u64::from(step);
                        client.down_minutes = (client.down_minutes + step).min(24 * 60);
                    }
                    client.unpatched = client.unpatched.saturating_sub(step);
                    client.month_watt_minutes += u64::from(watts) * u64::from(step);
                    client.month_minutes += u32::from(step);
                }
                _ => {}
            }
        }
        // The site serves if anyone it hosts is being served, or no one is.
        self.serving = active == 0 || active_up > 0;
        for number in ready {
            self.start_service(ground, number);
        }
    }

    /// Puts a client that a way of beginning has signed straight into
    /// service: their setup was paid for long ago.
    pub(crate) fn serve_from_start(&mut self, number: u32) -> bool {
        let day = self.day;
        let Some(client) = self.clients.get_mut(&number) else {
            return false;
        };
        if client.state != ClientState::Setup {
            return false;
        }
        client.state = ClientState::Active;
        client.state_day = day;
        client.waiting = None;
        client.renews_day = day + u32::from(client.months) * DAYS_PER_MONTH;
        true
    }

    fn start_service(&mut self, ground: &mut Ground<'_>, number: u32) {
        let day = self.day;
        let Some(client) = self.clients.get_mut(&number) else {
            return;
        };
        client.state = ClientState::Active;
        client.state_day = day;
        client.since = ground.date;
        client.waiting = None;
        client.renews_day = day + u32::from(client.months) * DAYS_PER_MONTH;
        let (who, plan, setup) = (
            client.name.clone(),
            client.terms.name.clone(),
            client.terms.setup,
        );
        self.books.today.setup = self.books.today.setup.plus(setup);
        ground.company.cash = ground.company.cash.plus(setup);
        self.tell(ground.date, &who, &plan, Event::Started);
    }

    /// The day's verdict from every client: how they feel, and whether they
    /// stay.
    pub(super) fn judge_clients(&mut self, ground: &mut Ground<'_>) {
        let numbers: Vec<u32> = self.clients.keys().copied().collect();
        let wait_days = u32::from(self.approval.wait_days);
        let progress = i64::from(self.level_progress());
        let mut praise = 0;
        let mut leaving = Vec::new();
        let mut moving_up = Vec::new();
        let market = self.market_percent;
        let rivals = self.competitors(ground.registry);
        let (looked_after, room) = self.care_load(ground.registry);
        let stretched = looked_after > room;
        let late: BTreeSet<u32> = self
            .tickets
            .iter()
            .filter(|t| t.late)
            .map(|t| t.client)
            .collect();
        let mut care_due = Vec::new();
        let mut leaked = Vec::new();
        for number in numbers {
            let Some(client) = self.clients.get_mut(&number) else {
                continue;
            };
            let Some(entry) = ground.registry.segment.get(&client.segment) else {
                continue;
            };
            let segment = &entry.spec;
            let waited = self.day.saturating_sub(client.state_day);
            match client.state {
                // Nothing to judge while they are cut off.
                ClientState::Suspended => {}
                ClientState::Requested => {
                    if waited >= wait_days {
                        leaving.push((number, Leaving::Declined));
                    }
                }
                ClientState::Setup => {
                    let limit = if client.terms.product == ProductKind::Colo {
                        COLO_LIMIT_DAYS
                    } else {
                        SETUP_LIMIT_DAYS
                    };
                    if waited >= limit {
                        leaving.push((number, Leaving::GaveUp));
                    } else if waited >= SETUP_GRACE_DAYS {
                        client.upset(40);
                    }
                }
                ClientState::Active => {
                    if self.leaking.contains(&number) {
                        client.upset(super::LEAK_UPSET);
                        leaked.push(number);
                    }
                    let outage = i64::from(client.down_minutes) * i64::from(segment.uptime_percent)
                        / 100
                        / 4
                        * i64::from(100 - client.excused.min(100))
                        / 100;
                    let slow =
                        i64::from(client.slow_hours) * i64::from(segment.speed_percent) * 4 / 100;
                    client.upset(outage + slow);
                    // The further away they are, the slower everything feels.
                    if let (Some(home), Some(here)) = (&client.home, &ground.place)
                        && let Some(km) = crate::geo::between(ground.registry, home, here)
                    {
                        let ms = i64::from(crate::geo::latency_ms(km));
                        if ms > 90 {
                            client.upset(((ms - 90) / 40).min(6));
                        } else if ms <= 30 && client.down_minutes == 0 {
                            client.please(1);
                        }
                    }
                    // A redundancy contract is judged on whether anything
                    // stood behind the site on a bad day.
                    if client.redundant && client.down_minutes > 0 {
                        client.upset(outage);
                    }
                    let strikes = strikes(market, ground.registry, client);
                    if client.down_minutes == 0 && client.slow_hours == 0 {
                        // Good days settle them where the price leaves them.
                        let settle = 750 + ((100 - strikes) * 3).clamp(-150, 150);
                        let gap = settle - i64::from(client.satisfaction);
                        client.please(gap.clamp(-6, 6));
                    }
                    let care = care_days(ground.registry, client);
                    if let Some(every) = care {
                        if stretched {
                            client.upset(STRETCHED);
                        } else if !late.contains(&number) && client.down_minutes == 0 {
                            client.please(WELL_CARED);
                        }
                        // Spread over the days by the client's number.
                        if (self.day + number).is_multiple_of(u32::from(every)) {
                            care_due.push(number);
                        }
                    }
                    // A client who is well looked after thinks twice.
                    let loyal = care.is_some() && !stretched && !late.contains(&number);
                    if client.excuse_over {
                        (client.excused, client.excuse_over) = (0, false);
                    }
                    client.month_down += u32::from(client.down_minutes);
                    client.down_minutes = 0;
                    client.slow_hours = 0;
                    if let Some((days, percent)) = client.promo {
                        client.promo = (days > 1).then(|| (days - 1, percent));
                    }
                    let gain = client.weight() * (i64::from(client.satisfaction) - 650);
                    praise += if gain > 0 {
                        // A good name gets harder to better.
                        gain * 200 / (200 + progress)
                    } else {
                        // Word of a bad day gets around more slowly than the day
                        // is long.
                        gain / 3
                    };
                    let fed_up = if client.months >= 12 {
                        client.satisfaction < 250
                    } else {
                        client.satisfaction < segment.patience
                    };
                    if fed_up && ground.rng.below(100) < 5 {
                        leaving.push((number, Leaving::Unhappy));
                    } else if self.day + 1 >= client.renews_day {
                        let mut chance = churn_percent(client.satisfaction, strikes);
                        if loyal {
                            chance /= 2;
                        }
                        let pull = super::rivals::pull(
                            &rivals,
                            &client.segment,
                            client.satisfaction,
                            strikes,
                        );
                        let roll = ground.rng.below(100);
                        if roll >= chance
                            && i64::from(roll)
                                < i64::from(chance) + pull.as_ref().map_or(0, |p| p.0)
                            && let Some((_, rival)) = pull
                        {
                            self.rivals.taken.insert(number, rival);
                            leaving.push((number, Leaving::Rival));
                        } else if roll < chance {
                            let why = if client.satisfaction < 500 {
                                Leaving::Unhappy
                            } else {
                                Leaving::Cancelled
                            };
                            leaving.push((number, why));
                        } else {
                            client.renews_day += u32::from(client.months) * DAYS_PER_MONTH;
                            if let Some((price, addons)) = client.next_price.take() {
                                let before = client.monthly_price().cents().max(1);
                                (client.terms.price, client.terms.addons) = (price, addons);
                                let rise = (client.monthly_price().cents() - before) * 100 / before;
                                client.upset((rise * 4).max(0));
                            }
                        }
                    } else if client.satisfaction > 800 && ground.rng.below(3000) == 0 {
                        moving_up.push(number);
                    }
                }
            }
        }
        self.credit(praise);
        self.leaking.clear();
        for number in leaked {
            if let Some(client) = self.clients.get(&number) {
                let (who, vlan) = (client.name.clone(), client.vlan.unwrap_or(1));
                self.tell(ground.date, &who, &vlan.to_string(), Event::VlanLeak);
            }
        }
        for (number, why) in leaving {
            self.leave(ground, number, why);
        }
        for number in moving_up {
            self.ask_for_upgrade(ground, number);
        }
        for number in care_due {
            self.care_for(ground, number);
        }
        self.complaints_reset();
    }

    /// The next plan up that a client could move to.
    pub(super) fn better_plan(&self, number: u32) -> Option<u32> {
        let client = self.client(number)?;
        self.plans
            .iter()
            .filter(|p| {
                let t = &p.terms;
                t.on_sale
                    && t.product == client.terms.product
                    && t.product != ProductKind::Colo
                    && t.service == client.terms.service
                    && t.price > client.terms.price
                    && super::market::covers(t, &client.terms.size)
                    && (t.limit == 0 || self.subscribers(p.number) < usize::from(t.limit))
            })
            .min_by_key(|p| (p.terms.price, p.number))
            .map(|p| p.number)
    }

    /// Moves a client to another plan, if there is room for them on it.
    pub(super) fn move_to(&mut self, ground: &mut Ground<'_>, number: u32, plan: u32) {
        let Some(mut terms) = self.plan(plan).map(|p| p.terms.clone()) else {
            return;
        };
        // What they insist on does not change with the plan.
        terms.needs_management = self
            .client(number)
            .is_some_and(|c| c.terms.needs_management);
        terms.needs_firewall = self.client(number).is_some_and(|c| c.terms.needs_firewall);
        let Some(client) = self.clients.get_mut(&number) else {
            return;
        };
        let addons: Vec<Id> = client
            .addons
            .iter()
            .filter(|a| terms.addon(a).is_some())
            .cloned()
            .collect();
        // Their present room does not count against them.
        let old = (client.host.take(), client.backup.take());
        let Some(lodging) = self.lodging(ground.registry, ground.plant, &terms, &addons) else {
            if let Some(client) = self.clients.get_mut(&number) {
                (client.host, client.backup) = old;
            }
            return;
        };
        let dedicated = terms.product == ProductKind::Dedicated;
        if let Some(client) = self.clients.get_mut(&number) {
            client.host = Some(lodging.host);
            client.backup = lodging.backup;
            client.plan = plan;
            client.need = terms.size;
            client.terms = terms;
            client.addons = addons;
            client.next_price = None;
            let (who, name) = (client.name.clone(), client.terms.name.clone());
            self.tell(ground.date, &who, &name, Event::Upgraded);
        }
        if dedicated
            && let Some(from) = old.0
            && from != lodging.host
            && self.hosted(from).next().is_none()
        {
            self.wipe(ground.registry, from);
        }
    }
}
