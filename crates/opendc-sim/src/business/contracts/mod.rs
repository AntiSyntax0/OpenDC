//! Contracts: work that clients post on a job board or bring straight to a
//! company they know. Hosting and storage keep room set aside and pay by the
//! day under an agreement about uptime. Batch work runs on whatever a pool is
//! not using, and pays once it is done.

mod board;
mod run;

use std::collections::BTreeMap;

use opendc_data::defs::{ContractKind, ProductKind, Role, Sizing};
use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::Business;
use super::pools::{Resources, demand_for, mounted};
use crate::plant::{Network, Plant};
use crate::{Money, Rng};

pub use board::{BID_RANGE, BID_STEP};
pub use run::{EARLY_BONUS, EXIT_FEE_DAYS, LATE_HOURS, LATE_PERCENT_AN_HOUR};

/// A client's regard for the company runs from nothing to this.
pub const MAX_REGARD: u16 = 1000;
const FIRST_REGARD: u16 = 500;

/// What is asked and what is paid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// The kind of job, from the content.
    pub template: Id,
    /// Who posted it.
    pub client: String,
    pub kind: ContractKind,
    /// Hosting and storage: how many units, and the size of each.
    pub units: u16,
    pub size: Sizing,
    /// Hosting and storage: the length of the term.
    pub months: u8,
    pub sla: Option<Id>,
    /// Batch: the work, in compute score hours, and the hours there are for it.
    pub work: u64,
    pub hours: u16,
    /// A month's pay, or for batch work the whole of it.
    pub pay: Money,
}

/// Where an offer came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Posted for anyone to take.
    Board,
    /// Brought to the company by a client who has worked with it.
    Direct,
    /// More of a contract that is about to end, by its number.
    Renewal(u32),
}

/// A price that has been put forward and not yet answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bid {
    /// In percent of the guide price.
    pub percent: u16,
    pub answers_at: u64,
    pub pool: u32,
    pub backup: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub number: u32,
    pub job: Job,
    pub source: Source,
    /// Whether a price is bid for. Otherwise it is taken as posted.
    pub biddable: bool,
    /// The day number on which it is withdrawn.
    pub expires_day: u32,
    pub bid: Option<Bid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ContractState {
    /// Waiting for everything to be in service.
    Setup,
    Active,
}

/// Where one unit of a hosting or storage contract lives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub host: Option<u32>,
    /// The server that holds its backups, the gigabytes, and whether they are
    /// on solid state drives.
    pub backup: Option<(u32, u32, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub number: u32,
    pub job: Job,
    pub state: ContractState,
    pub pool: u32,
    /// Whether a copy of everything is kept in another pool.
    pub backup: bool,
    pub places: Vec<Unit>,
    pub since: Date,
    /// The day number when it was taken on.
    pub accepted_day: u32,
    /// Hosting and storage, once in service: the day number it ends.
    pub ends_day: u32,
    /// Batch: the tick by which it is due.
    pub due: u64,
    /// Batch: the tick it was taken on.
    pub taken: u64,
    /// Batch: the work done, and what was done in the last hour.
    pub done: u64,
    pub last_hour: u64,
    pub overdue: bool,
    /// The day number the current period of the agreement began.
    pub period_day: u32,
    /// Minutes of downtime this period, added up over the units.
    pub down_unit_minutes: u64,
    /// Units that are out of service now.
    pub down_now: u16,
    /// Minutes for which something has been down without a break.
    pub down_streak: u32,
    /// Hours of slow service this period.
    pub slow_hours: u16,
    pub(super) slow_now: bool,
    /// Minutes of this day spent out of service, added up over the units.
    pub(super) day_down: u64,
    pub(super) pay_remainder: u32,
    /// Minutes from being ready to going into service.
    pub(super) setup_wait: u16,
    /// Whether its client has been asked about carrying on.
    pub(super) asked: bool,
}

impl Contract {
    /// Units that have been given a server.
    pub fn placed(&self) -> usize {
        self.places.iter().filter(|u| u.host.is_some()).count()
    }

    /// Downtime this period, in minutes, shared over the units: half of them
    /// down for an hour counts as half an hour.
    pub fn downtime(&self) -> u64 {
        self.down_unit_minutes / u64::from(self.job.units.max(1))
    }
}

/// How a client who has had dealings with the company thinks of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub regard: u16,
    /// Contracts seen through, and those that ended badly.
    pub completed: u16,
    pub failed: u16,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            regard: FIRST_REGARD,
            completed: 0,
            failed: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Jobs {
    pub offers: Vec<Offer>,
    pub contracts: BTreeMap<u32, Contract>,
    pub accounts: BTreeMap<String, Account>,
    /// The board has its own chance, so that it does not shift what else
    /// happens.
    rng: Rng,
    /// Offers and contracts are numbered apart from everything else.
    numbered: u32,
    opened: bool,
}

impl Jobs {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            offers: Vec::new(),
            contracts: BTreeMap::new(),
            accounts: BTreeMap::new(),
            rng: Rng::new(seed, 2),
            numbered: 0,
            opened: false,
        }
    }

    fn next_number(&mut self) -> u32 {
        self.numbered += 1;
        self.numbered
    }
}

/// What kind of sale a unit of a job is most like.
pub fn product_of(role: Role, service: Option<&Id>) -> ProductKind {
    match (service, role) {
        (Some(_), _) => ProductKind::Service,
        (None, Role::BareMetal) => ProductKind::Dedicated,
        (None, _) => ProductKind::Vps,
    }
}

/// Whether a hosting unit takes a whole server to itself.
pub(super) fn whole_server(registry: &Registry, job: &Job) -> bool {
    registry
        .contract
        .get(&job.template)
        .is_some_and(|t| t.spec.role == Role::BareMetal && job.kind != ContractKind::Batch)
}

/// What one unit of a job takes up on a shared server.
pub(super) fn unit_demand(registry: &Registry, job: &Job) -> Resources {
    let service = registry
        .contract
        .get(&job.template)
        .and_then(|t| t.spec.service.as_ref());
    demand_for(registry, service, &job.size)
}

impl Business {
    /// Jobs on offer, oldest first.
    pub fn offers(&self) -> &[Offer] {
        &self.jobs.offers
    }

    pub fn offer(&self, number: u32) -> Option<&Offer> {
        self.jobs.offers.iter().find(|o| o.number == number)
    }

    pub fn contracts(&self) -> impl Iterator<Item = &Contract> {
        self.jobs.contracts.values()
    }

    pub fn contract(&self, number: u32) -> Option<&Contract> {
        self.jobs.contracts.get(&number)
    }

    /// What a client who has had dealings with the company thinks of it.
    pub fn account(&self, client: &str) -> Option<&Account> {
        self.jobs.accounts.get(client)
    }

    /// Everything the hosting and storage contracts in service pay a month.
    pub fn contract_sales(&self) -> Money {
        self.contracts()
            .filter(|c| c.state == ContractState::Active && c.job.kind != ContractKind::Batch)
            .fold(Money::ZERO, |sum, c| sum.plus(c.job.pay))
    }

    /// The units of contracts that run on a server.
    pub(super) fn units_on(&self, gear: u32) -> impl Iterator<Item = &Contract> {
        self.jobs.contracts.values().flat_map(move |c| {
            c.places
                .iter()
                .filter(move |u| u.host == Some(gear))
                .map(move |_| c)
        })
    }

    /// How many contract units run on a server.
    pub fn contract_units_on(&self, gear: u32) -> usize {
        self.units_on(gear).count()
    }

    /// What contracts have set aside on a server, backups included.
    pub(super) fn reserved_on(&self, registry: &Registry, gear: u32) -> Resources {
        let mut taken = Resources::default();
        for contract in self.jobs.contracts.values() {
            for unit in &contract.places {
                if unit.host == Some(gear) && !whole_server(registry, &contract.job) {
                    taken.add(unit_demand(registry, &contract.job));
                }
                if let Some((at, gb, solid)) = unit.backup
                    && at == gear
                    && !self.keeps_backups_apart(gear)
                {
                    taken.add(Resources::disk(gb.into(), solid));
                }
            }
        }
        taken
    }

    /// Where the backups of contract units are, as their clients' are told.
    pub(super) fn contract_backups(&self) -> impl Iterator<Item = (u32, u32, bool)> {
        self.jobs
            .contracts
            .values()
            .flat_map(|c| c.places.iter().filter_map(|u| u.backup))
    }

    /// Whether contract units or their backups are on a server.
    pub(super) fn holds_contract(&self, gear: u32) -> bool {
        self.jobs.contracts.values().any(|c| {
            c.places
                .iter()
                .any(|u| u.host == Some(gear) || u.backup.is_some_and(|(g, ..)| g == gear))
        })
    }

    /// Whether a contract or a bid counts on a pool.
    pub(super) fn contracted_pool(&self, pool: u32) -> bool {
        self.jobs.contracts.values().any(|c| c.pool == pool)
            || self
                .jobs
                .offers
                .iter()
                .any(|o| o.bid.is_some_and(|b| b.pool == pool))
    }

    /// The work a pool's idle capacity would get through in an hour, as busy
    /// as things are now, for batch work that needs this much free memory on
    /// a server.
    pub fn idle_compute(
        &self,
        registry: &Registry,
        plant: &Plant,
        network: &Network,
        pool: u32,
        memory_gb: u32,
    ) -> u64 {
        self.idle_power(registry, plant, network, (pool, memory_gb, false))
    }

    /// The same, for training: the AI score hours an hour that the pool's
    /// cards could put to work, or with `ai` false, the compute score.
    pub fn idle_power(
        &self,
        registry: &Registry,
        plant: &Plant,
        network: &Network,
        (pool, memory_gb, ai): (u32, u32, bool),
    ) -> u64 {
        self.members
            .iter()
            .filter(|&(&gear, m)| {
                m.pool == pool
                    && m.install_left == 0
                    && mounted(plant, gear)
                    && network.online.contains_key(&gear)
                    && !self.broken(gear)
            })
            .map(|(&gear, _)| {
                let (compute, free_gb) = self.spare_power(registry, gear, ai);
                if free_gb >= memory_gb { compute } else { 0 }
            })
            .sum()
    }
}
