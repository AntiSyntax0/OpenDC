//! Selling to clients: pools of servers, the plans on offer, the clients who
//! take them, their support tickets and the money that comes and goes.

mod ads;
mod approval;
mod backups;
mod clients;
mod collections;
mod colo;
mod contracts;
mod drives;
mod earnings;
mod firewalls;
mod hardware;
mod hours;
mod loans;
mod lobby;
mod maintenance;
mod market;
mod money;
mod plans;
mod pools;
mod research;
mod rivals;
mod sales;
mod security;
mod staff;
mod standing;
mod storage;
mod support;
mod traffic;
mod vlans;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use crate::campus::Campus;
use crate::plant::{Network, Plant, PowerFlow};
use crate::server::Shop;
use crate::{Company, Complexity, Levels, Money, Rng, Skill, TICKS_PER_DAY, Terms};

pub use ads::{BIG_BUDGET, MOST_DAILY, extra_percent};
pub use approval::{Approval, ApprovalMode, WAIT_DAYS};
pub use backups::{BACKUP_CHANGE_PERCENT, BackupJob, REPLICA_KBPS_PER_GB};
pub use clients::FAILOVER_MINUTES;
pub use clients::{Client, ClientState, Leaving, Span, Waiting};
pub use collections::{
    AUTO_SUSPEND_FEE, AUTO_SUSPEND_MONTHLY, AUTO_SUSPEND_MOST_MONTHS, Arrears, LATE_FEE_PERCENT,
};
pub use colo::units_of;
pub use contracts::{
    Account, BID_RANGE, BID_STEP, Bid, Contract, ContractState, EARLY_BONUS, EXIT_FEE_DAYS, Job,
    LATE_HOURS, LATE_PERCENT_AN_HOUR, MAX_REGARD, Offer, Source, Unit, product_of,
};
pub use drives::{
    DriveAlert, DriveCare, MAX_LIMIT_HOURS, MAX_LIMIT_PERCENT, MIN_LIMIT_HOURS, MIN_LIMIT_PERCENT,
    Replacement,
};
pub use earnings::Earnings;
pub use firewalls::{FirewallTrouble, NO_FIREWALL_UPSET, UNPROTECTED_UPSET};
use hours::Hours;
pub use hours::{HOURS_SHOWN, HourSummary};
pub use loans::{BankLoan, DEFAULT_DAYS, LOCK_DAYS, open_offers};
pub use lobby::{FULL_SCORE, MOST_TOUR_POINTS, Tidiness};
pub use maintenance::{
    Equipment, MAX_MAINTENANCE_PLANS, MaintenancePlan, PLAN_DAYS, PLAN_WAIT_MINUTES, PlanReading,
    Rule, Target, last_done,
};
pub use market::{Lost, Unmet, buy_chance};
pub use money::{DEBT_DAYS, Ledger, MonthSummary, RECONNECT_FEE};
pub use plans::{
    GB_PER_MBPS, MAX_PLANS, Plan, PlanAddon, PlanTerms, Promo, commit_for, fit, going_rate,
    rate_of, terms_from_template,
};
pub use pools::{MAX_OVERSELL, MAX_POOLS, Member, Oversell, Pool, Resources};
pub use research::{
    LOG_KEPT, Lab, LogEntry, MOST_SERVER_PERCENT, POINTS_A_DAY, SERVER_PERCENT, Standing,
};
pub use rivals::{Departed, MOST_DISCOUNT, RivalNow, WIN_BACK_DAYS};
pub(crate) use security::dice;
pub use security::{
    ABUSE_DAYS, Attack, FILTER_FEE_CENTS_A_DAY, HOLE_DAYS, INTRUSION_MINUTES, Reach,
    SERVER_PATCH_MINUTES,
};
pub use staff::{
    Assignee, COURSE_DAYS, Candidate, Course, Employee, MAX_STAFF, PIN_WAIT_MINUTES, POOL_LARGE,
    POOL_SMALL, Shift, xp_for_next,
};
pub use standing::LEVEL_POINTS;
pub use storage::{DriveFault, Group, check_arrays, drive_kind, fewest, holds, layout};
pub use support::Case;
pub use support::{CARED_PER_DESK, Priority, SUPPORT_HOURS, Ticket};
pub use traffic::{HostLoad, LinkLoad, Traffic, everyday_kpps, hour_percent};
pub use vlans::LEAK_UPSET;

/// Game minutes between looks at what is up and what is down.
pub const SAMPLE_MINUTES: u32 = 10;
/// Pieces of news kept.
const NEWS_KEPT: usize = 60;
/// Months of summaries kept.
const MONTHS_KEPT: usize = 24;

/// Something worth telling the player.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct News {
    pub date: Date,
    pub client: String,
    /// The name of the plan.
    pub plan: String,
    pub event: Event,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// Asked to buy a plan that needs approval.
    Asked,
    Signed,
    /// Service began.
    Started,
    Upgraded,
    Left(Leaving),
    /// Utilities were disconnected over unpaid bills.
    CutOff,
    Reconnected,
    /// A machine is taking in air hot enough that its fans run fast. For this
    /// and the next, the plan's name is the machine's.
    RunningHot,
    /// A machine has switched off because it is too hot.
    Overheated,
    /// Heat has come to the game, and a unit with it, named as the plan.
    CoolingArrives,
    /// For news about drives, the client's name is the server's.
    DriveFailed,
    /// A server's array is whole again.
    Rebuilt,
    /// A client's data was lost, and brought back from backups.
    Restored,
    /// A client's data was lost for good.
    DataLost,
    // What follows is about contracts, and names the job as the plan.
    BidWon,
    BidLost,
    /// Everything a contract needs is in service.
    JobStarted,
    /// Batch work was finished and paid for.
    JobDone,
    /// Batch work has passed its deadline.
    JobLate,
    /// A term ran its course.
    JobEnded,
    JobRenewed,
    /// Batch work was called off for being too late.
    JobFailed,
    /// Gave up waiting for service to begin.
    JobWithdrawn,
    /// Left after a long outage or lost data.
    JobLost,
    /// The player walked away from it.
    JobCancelled,
    /// A period's downtime was more than the agreement allows.
    SlaMissed,
    RenewalOffered,
    DirectOffer,
    // About clients who are behind.
    PaymentLate,
    Suspended,
    Resumed,
    PaidUp,
    // About utility lines and fuel. The client's name is the provider's.
    PowerFailed,
    PowerBack,
    LineFailed,
    LineBack,
    /// Diesel has been delivered. The plan's name is the litres.
    FuelArrived,
    /// An older company is told that lines can now fail.
    OutagesComing,
    /// A fault has shown in a piece of the power gear. The plan's name is its
    /// part.
    GearFault,
    /// A service contract's vendor has put a fault right.
    VendorFixed,
    /// A digger has cut one of a provider's lines.
    LineCut,
    /// A new level of reputation. The plan's name is its number.
    LevelUp,
    /// A drive has bad sectors.
    DriveFailing,
    /// A working drive was changed for a spare.
    DriveReplaced,
    // What follows is about servers, and names one as the client. For power
    // supplies, the plan's name is the supply's.
    /// It stopped answering, and the technician has to restart it.
    ServerHung,
    /// It stopped answering and was restarted through its management
    /// controller.
    RemoteRestart,
    SupplyFailing,
    FanFailing,
    SupplyFailed,
    FanFailed,
    /// A power supply or fan was changed.
    PartReplaced,
    /// An older company is told of management controllers, and of what can
    /// now go wrong with servers.
    HardwareArrives,
    /// A heat wave is on its way, in so many days and for so many.
    HeatWaveForecast,
    HeatWaveBegins,
    HeatWaveEnds,
    /// The same for a spell of extreme cold.
    ColdSnapForecast,
    ColdSnapBegins,
    ColdSnapEnds,
    /// A disaster is forecast: the first name is the kind, the second the
    /// days until it comes.
    DisasterForecast,
    /// A disaster has struck: the kind and how bad it is, from 1 to 3.
    DisasterStruck,
    /// A disaster is over: the kind.
    DisasterOver,
    /// What clearing up cost, and what insurance paid.
    DisasterBill,
    /// The water line is out, and back.
    WaterFailed,
    WaterBack,
    /// Machines sit in air that is too dry, or too damp.
    AirTooDry,
    AirTooDamp,
    CoolerBroke,
    UpkeepArrives,
    AirflowChanges,
    /// An older company learns that new equipment needs a router.
    RoutersArrive,
    /// A buyer collected what was sold, and paid what was offered,
    Sold,
    /// or less, having found something wrong.
    SoldForLess,
    /// A client's machines were in a VLAN with someone else's. The plan's
    /// name is the client's VLAN.
    VlanLeak,
    /// A flood is aimed at a client. The plan's name is its size in Mb/s.
    AttackBegan,
    AttackEnded,
    /// A hole was found in the software of switches and routers. The plan's
    /// name is the system, or nothing for the makers'.
    HoleFound,
    /// Devices were broken into through a hole that was not closed. The
    /// plan's name is how many.
    Breach,
    /// A client's machines send out abuse, or it was stopped.
    AbuseBegan,
    AbuseBlocked,
    /// Like [`Event::HoleFound`], in the makers' own system.
    HoleFoundMakers,
    /// A server has so much dust in it that it runs warmer.
    Dusty,
    /// A server's memory or its processor gives errors.
    MemoryErrors,
    CpuErrors,
    /// A power supply that sags and trips its server now and then.
    SupplySags,
    /// The lab finished a project. The plan's name is the project's.
    ResearchDone,
    /// A rival cut its prices. The client's name is the rival's, and the
    /// plan's the percent.
    RivalCut,
    RivalOutage,
    RivalLaunch,
    /// A lost client came back, or turned an offer down.
    WonBack,
    WinBackRefused,
    /// A loan payment was missed, or the loan went into default. The client's
    /// name is the loan's.
    LoanMissed,
    LoanDefault,
    /// One kind of part is on sale. The client's name is the kind, and the
    /// plan's the percent off.
    SaleBegins,
    /// Someone left: worn out, or unpaid. The client's name is their number.
    Quit,
    /// Someone reached a new level. The client's name is their number.
    Learned,
    /// A hole was found in a server's operating system. The plan's name is
    /// the system's.
    HoleFoundServers,
    /// Someone tried to break into a server or switch and was kept out, or
    /// got in. The plan's name is the equipment's.
    IntrusionBlocked,
    Intrusion,
    /// A suspended colocation client's own machines were switched off, or
    /// back on once their service was.
    MachinesOff,
    MachinesOn,
}

fn at_percent(money: Money, percent: u16) -> Money {
    Money::from_cents(money.cents().saturating_mul(percent.into()) / 100)
}

/// A rate of 100 percent, for a save from before there was one to set.
const fn usual() -> u16 {
    100
}

/// How much of its utilities the company used in a day, and how well its
/// clients were served.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayUsage {
    /// The most power drawn at once.
    pub watts: u32,
    /// The most of what the electricity supply can carry that was in use, in
    /// percent, going by its busiest phase.
    pub power_percent: u32,
    /// The busiest hour on all internet lines together, in kilobits a second.
    pub internet_kbps: u64,
    /// That hour as a share of what the lines could carry, in percent.
    pub internet_percent: u32,
    /// Minutes that clients were owed service, added over all clients.
    pub service_minutes: u64,
    /// How many of those minutes they were without it.
    pub down_minutes: u64,
}

impl DayUsage {
    fn meter_power(&mut self, power: &PowerFlow) {
        self.watts = self.watts.max(power.panel_watts());
        self.power_percent = self.power_percent.max(power.panel_percent());
    }

    fn meter_internet(&mut self, line: traffic::LinkLoad) {
        if line.kbps >= self.internet_kbps {
            self.internet_kbps = line.kbps;
            self.internet_percent = line.percent();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Business {
    /// What the day under way has used so far.
    #[serde(default)]
    usage: DayUsage,
    /// The last days hour by hour.
    #[serde(default)]
    hours: Hours,
    /// Days since the game began.
    day: u32,
    standing: i64,
    pools: Vec<Pool>,
    members: BTreeMap<u32, Member>,
    plans: Vec<Plan>,
    clients: BTreeMap<u32, Client>,
    tickets: Vec<Ticket>,
    automated: BTreeSet<Id>,
    priorities: BTreeMap<Id, Priority>,
    /// Racks whose free space is for sale.
    colo_racks: BTreeSet<u32>,
    traffic: Traffic,
    /// The hour at which each night's backup jobs start.
    #[serde(default = "backups::usual_hour")]
    backup_hour: u8,
    #[serde(default)]
    backup_jobs: Vec<BackupJob>,
    /// The clients who have seen another's traffic since the day's verdict.
    #[serde(default)]
    leaking: BTreeSet<u32>,
    /// The attack under way, if any.
    #[serde(default)]
    attack: Option<security::Attack>,
    /// Holes found in the software of switches and routers, and how many have
    /// been found in all.
    #[serde(default)]
    holes: Vec<crate::plant::Hole>,
    #[serde(default)]
    hole_numbers: u32,
    /// What the dice of attacks, holes and abuse start from.
    #[serde(default)]
    security_seed: u64,
    /// Servers whose arrays were rebuilding in the hour, and whether all by a
    /// controller card.
    #[serde(default)]
    rebuilt: BTreeMap<u32, bool>,
    /// What the lab has done and is doing.
    #[serde(default)]
    research: research::Projects,
    /// The rivals, and the clients who left.
    #[serde(default)]
    rivals: rivals::Rivals,
    /// Bank loans being repaid.
    #[serde(default)]
    loans: loans::Loans,
    /// Days left of the sale of parts that is on.
    #[serde(default)]
    sale_days: u8,
    /// How orders are answered.
    #[serde(default)]
    approval: Approval,
    /// A tile of the room marked as the lobby.
    #[serde(default)]
    lobby: Option<opendc_data::geom::Tile>,
    /// Daily advertising budgets by kind of client, in whole units.
    #[serde(default)]
    ads: BTreeMap<Id, u32>,
    /// Parts of a cent still owed for the lab's desks and benches.
    #[serde(default)]
    lab_owed: u64,
    /// Clients who pay to have attacks filtered out.
    #[serde(default)]
    filtered: BTreeSet<u32>,
    /// Clients whose machines send abuse, and for how many days.
    #[serde(default)]
    abuse: BTreeMap<u32, u8>,
    books: money::Books,
    lost: BTreeMap<Lost, u32>,
    no_backup: u32,
    unmet: VecDeque<Unmet>,
    news: VecDeque<News>,
    /// The last number given to a pool, plan, client or ticket.
    numbered: u32,
    /// Dead drives, by server and slot.
    failed: BTreeMap<(u32, crate::server::Slot), DriveFault>,
    /// Working drives being changed, by server and slot.
    #[serde(default)]
    replacing: BTreeMap<(u32, crate::server::Slot), Replacement>,
    #[serde(default)]
    drive_care: DriveCare,
    /// The spare power supplies that the technician has been given to fit,
    /// by server and power socket.
    #[serde(default)]
    supplies_out: BTreeMap<(u32, u8), Id>,
    /// The day each pooled server's drives were first in service.
    born: BTreeMap<u32, u32>,
    /// How often drives fail, in percent of what is true to life.
    failure_percent: u16,
    staff: Vec<Employee>,
    /// The least of each part to keep in the store, by ordering more.
    #[serde(default)]
    spare_floor: BTreeMap<Id, u16>,
    /// Who each kind of ticket is pinned to.
    #[serde(default)]
    pins: BTreeMap<Id, Assignee>,
    /// The maintenance plans, and the jobs they gave out.
    #[serde(default)]
    maintenance: maintenance::Maintenance,
    /// Whether the company desk leaves tickets to be answered by hand.
    desk_by_hand: bool,
    /// The job board and the contracts.
    jobs: contracts::Jobs,
    /// How often clients fall behind, in percent of usual.
    #[serde(default = "usual")]
    late_percent: u16,
    /// Months overdue after which clients are cut off by themselves.
    #[serde(default)]
    auto_suspend: Option<u8>,
    /// How many times each client name has been given out.
    #[serde(default)]
    names_used: BTreeMap<String, u32>,
    #[serde(default)]
    /// The level chosen for everything, as saves before version 18 had it.
    complexity: Complexity,
    /// The level of each part of the game.
    #[serde(default)]
    levels: Levels,
    /// What clients think things are worth, in percent of the base rates.
    #[serde(default = "usual")]
    market_percent: u16,
    #[serde(default)]
    all_unlocked: bool,
    #[serde(default = "standing::first_level")]
    level: u32,
    /// How fast reputation comes in, in thousandths of a percent.
    #[serde(default = "standing::full_trust")]
    trust: u32,
    /// Standing gained but not yet added, the room there is for adding it,
    /// and what today has lost.
    #[serde(default)]
    waiting: i64,
    #[serde(default)]
    room: i64,
    #[serde(default)]
    lost_today: i64,
    /// Whether the site is serving anyone, or has no one to serve.
    #[serde(default = "yes")]
    pub(crate) serving: bool,
    /// How many people answer for a job each week, in percent of usual.
    #[serde(default = "usual")]
    candidate_percent: u16,
    /// How many would-be clients come by, in percent of usual.
    #[serde(default = "usual")]
    leads_percent: u16,
}

const fn yes() -> bool {
    true
}

/// The rest of the game, as the business sees and changes it.
pub(crate) struct Ground<'a> {
    pub registry: &'a Registry,
    pub plant: &'a mut Plant,
    pub shop: &'a mut Shop,
    pub campus: &'a mut Campus,
    pub company: &'a mut Company,
    pub rng: &'a mut Rng,
    pub date: Date,
    pub now: u64,
    /// The city the site is in.
    pub place: Option<Id>,
    /// How many sites the company has.
    pub sites: usize,
    /// Whether another site, linked to this one and far enough away, is
    /// serving.
    pub partner_up: bool,
    /// What staff are paid here, in percent of the usual.
    pub wage_percent: u16,
}

impl Business {
    /// A company that has sold nothing yet. The seed is for the job board.
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            usage: DayUsage::default(),
            hours: Hours::default(),
            day: 0,
            standing: i64::from(standing::START_REPUTATION) * 1000,
            level: standing::first_level(),
            trust: standing::full_trust(),
            waiting: 0,
            room: 0,
            lost_today: 0,
            pools: Vec::new(),
            members: BTreeMap::new(),
            plans: Vec::new(),
            clients: BTreeMap::new(),
            tickets: Vec::new(),
            automated: BTreeSet::new(),
            priorities: BTreeMap::new(),
            colo_racks: BTreeSet::new(),
            traffic: Traffic::default(),
            backup_hour: backups::usual_hour(),
            backup_jobs: Vec::new(),
            leaking: BTreeSet::new(),
            attack: None,
            holes: Vec::new(),
            hole_numbers: 0,
            security_seed: seed ^ 0x5EC0_0D1E,
            rebuilt: BTreeMap::new(),
            research: research::Projects::default(),
            rivals: rivals::Rivals::default(),
            loans: loans::Loans::default(),
            sale_days: 0,
            lobby: None,
            approval: Approval::default(),
            ads: BTreeMap::new(),
            lab_owed: 0,
            filtered: BTreeSet::new(),
            abuse: BTreeMap::new(),
            books: money::Books::default(),
            lost: BTreeMap::new(),
            no_backup: 0,
            unmet: VecDeque::new(),
            news: VecDeque::new(),
            numbered: 0,
            failed: BTreeMap::new(),
            replacing: BTreeMap::new(),
            drive_care: DriveCare::default(),
            supplies_out: BTreeMap::new(),
            born: BTreeMap::new(),
            failure_percent: 100,
            staff: Vec::new(),
            spare_floor: BTreeMap::new(),
            pins: BTreeMap::new(),
            maintenance: maintenance::Maintenance::default(),
            desk_by_hand: false,
            jobs: contracts::Jobs::new(seed),
            late_percent: 100,
            auto_suspend: None,
            names_used: BTreeMap::new(),
            complexity: Complexity::Engineer,
            levels: Levels::default(),
            market_percent: 100,
            all_unlocked: false,
            serving: true,
            candidate_percent: 100,
            leads_percent: 100,
        }
    }
}

impl Business {
    /// How many people answer for a job each week, in percent of usual.
    pub fn candidate_percent(&self) -> u16 {
        self.candidate_percent
    }

    /// How many would-be clients come by, in percent of usual.
    pub fn leads_percent(&self) -> u16 {
        self.leads_percent
    }

    /// Forgets the news, as of a business that was taken over.
    pub(crate) fn forget_news(&mut self) {
        self.news.clear();
    }

    /// What a way of beginning says about the first site's people and trade.
    pub(crate) fn set_start_percents(&mut self, candidates: u16, leads: u16) {
        (self.candidate_percent, self.leads_percent) = (candidates, leads);
    }
}

impl Business {
    /// The business of a new site: no clients, staff or news of its own, but
    /// the company's terms, standing, research and rivals.
    pub(crate) fn branch(&self, seed: u64) -> Self {
        let mut branch = Self::new(seed);
        branch.failure_percent = self.failure_percent;
        branch.late_percent = self.late_percent;
        branch.auto_suspend = self.auto_suspend;
        branch.complexity = self.complexity;
        branch.levels = self.levels;
        branch.market_percent = self.market_percent;
        branch.all_unlocked = self.all_unlocked;
        branch.level = self.level;
        branch.trust = self.trust;
        branch.standing = self.standing;
        branch.research = self.research.clone();
        branch.rivals = self.rivals.clone();
        branch.approval = self.approval;
        branch.desk_by_hand = self.desk_by_hand;
        branch
    }

    /// How many clients are being served.
    pub fn in_service(&self) -> u32 {
        self.clients()
            .filter(|c| c.state == ClientState::Active)
            .count() as u32
    }

    /// What something with this base rate is worth in this game's market.
    pub fn market_worth(&self, rate: Money) -> Money {
        at_percent(rate, self.market_percent)
    }

    /// The level of each part of the game.
    pub fn levels(&self) -> Levels {
        self.levels
    }

    pub fn level_of(&self, skill: Skill) -> Complexity {
        self.levels.of(skill)
    }

    /// An older save had one level for everything.
    pub(crate) fn spread_complexity(&mut self) {
        self.levels = Levels::all(self.complexity);
    }

    /// The network took the level that cabling had, which used to cover it.
    pub(crate) fn split_off_network_level(&mut self) {
        self.levels.network = self.levels.cabling;
    }

    pub(crate) fn set_starting_levels(&mut self, levels: Levels) {
        self.levels = levels;
        self.complexity = levels.overall().unwrap_or_default();
    }

    pub(crate) fn set_terms(&mut self, terms: &Terms) {
        self.market_percent = terms.market_percent;
        self.all_unlocked = terms.all_unlocked;
    }

    /// Lets anything be bought, as a plan does.
    pub(crate) fn unlock_all(&mut self) {
        self.all_unlocked = true;
    }

    /// Days since the game began.
    pub fn day(&self) -> u32 {
        self.day
    }

    /// News, oldest first.
    pub fn news(&self) -> impl DoubleEndedIterator<Item = &News> {
        self.news.iter()
    }

    fn next_number(&mut self) -> u32 {
        self.numbered += 1;
        self.numbered
    }

    pub(crate) fn tell(&mut self, date: Date, client: &str, plan: &str, event: Event) {
        if self.news.len() == NEWS_KEPT {
            self.news.pop_front();
        }
        self.news.push_back(News {
            date,
            client: client.to_owned(),
            plan: plan.to_owned(),
            event,
        });
    }

    /// One game minute, after the equipment has had its turn.
    pub(crate) fn step(&mut self, ground: &mut Ground<'_>) {
        let minute = (ground.now % u64::from(TICKS_PER_DAY)) as u32;
        if minute.is_multiple_of(SAMPLE_MINUTES) {
            self.sync_tenants(ground.plant);
            self.sync_colo_power(ground.plant);
            self.sync_services(ground.registry, ground.plant);
            let power = ground.plant.power_flow(ground.registry, ground.campus);
            let network = ground.plant.network(ground.registry, ground.campus, &power);
            self.note_leaks(ground.plant, &network.leaks);
            self.reach_controllers(ground, &network.managed);
            self.sample(ground, &power, &network);
            if minute.is_multiple_of(60) {
                self.hang_servers(ground, &power);
                self.hour(ground, &network, minute / 60);
                self.usage.meter_internet(self.traffic.internet);
                let today = self.books.today.net();
                let internet = self.traffic.internet;
                self.hours.close(ground.company.cash, today, internet);
            }
        }
        self.work_support(ground, minute);
    }

    /// The hours gone by, oldest first. Games saved by older builds start
    /// with none.
    pub fn hours(&self) -> impl DoubleEndedIterator<Item = &HourSummary> + ExactSizeIterator {
        self.hours.past()
    }

    /// What the day under way has used so far.
    pub fn usage(&self) -> DayUsage {
        self.usage
    }

    /// Hands over the day's usage and starts the next day's.
    pub(crate) fn close_usage(&mut self) -> DayUsage {
        std::mem::take(&mut self.usage)
    }

    fn sample(&mut self, ground: &mut Ground<'_>, power: &PowerFlow, network: &Network) {
        self.meter(power);
        self.usage.meter_power(power);
        self.hours.meter(power);
        self.install_systems(ground.registry, ground.plant, network);
        self.rebuild(ground, network);
        self.note_rebuilds(ground.registry, ground.plant);
        self.copy_drives(ground);
        self.watch_clients(ground, power, network);
        self.watch_contracts(ground, network);
    }

    fn hour(&mut self, ground: &mut Ground<'_>, network: &Network, hour: u32) {
        self.settle_debt(ground);
        self.check_swaps(ground.plant);
        self.fit_spares(ground);
        self.auto_replace(ground);
        self.morning_round(ground, hour);
        self.queue_repairs(ground);
        self.restock(ground);
        self.arrange_colo(ground);
        self.measure_traffic(ground, network, hour);
        self.run_batch(ground, network);
        self.run_board(ground, hour);
        self.place_units(ground.registry, ground.plant);
        self.raise_tickets(ground);
        self.shoppers(ground);
    }

    /// Settles the day that is ending. Called at midnight, before the date
    /// moves on.
    pub(crate) fn end_day(&mut self, ground: &mut Ground<'_>) {
        self.age_drives(ground);
        self.research_day(ground);
        self.rivals_day(ground);
        self.loans_day(ground);
        self.sales_day(ground);
        self.ads_day(ground);
        self.security_day(ground);
        self.age_hardware(ground);
        self.age_tickets(ground);
        self.bill_clients(ground);
        self.collect(ground);
        self.judge_clients(ground);
        self.end_contract_day(ground);
        self.settle_reputation(ground.date);
        self.pay_costs(ground);
        self.staff_day(ground);
        self.count_debt(ground);
        if ground.date.next().month() != ground.date.month() {
            self.close_month(ground);
        }
        self.age_plans();
        self.day += 1;
    }
}
