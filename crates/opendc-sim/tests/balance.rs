//! The balance harness: scripted players run the base game headless, through
//! commands only, and report how their money went. It is not part of the usual
//! test run. Run it with
//!
//! ```sh
//! cargo test -q -p opendc-sim --test balance -- --ignored --nocapture
//! ```
//!
//! `BALANCE_MONTHS` sets how long each game runs (12 unless set),
//! `BALANCE_ONLY` keeps the runs whose name contains it (such as
//! `normal/expanding`), `BALANCE_THREADS` how many run at once (2 unless set)
//! and `BALANCE_SEEDS` how many seeds each run is played with (1 unless set).
//!
//! The players work at the Technician level for power, cooling, cabling and
//! the network, so that cables, circuits and lines are run for them, and at
//! the Engineer level for hardware and chores, as the usual game has them.

mod common;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

use common::{id, preset_design, registry, run_of};
use opendc_data::defs::RaidLevel;
use opendc_data::geom::{Axis, Edge, Rect, Tile};
use opendc_data::{Id, Registry};
use opendc_sim::business::{Event, Oversell, terms_from_template};
use opendc_sim::plant::{Facing, Kind, Place, Placement};
use opendc_sim::server::Design;
use opendc_sim::{
    Command, Complexity, Difficulty, GameState, Levels, Money, NewGame, Skill, TICKS_PER_DAY,
};

const DIFFICULTIES: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];
const STARTS: [&str; 2] = ["starter_room", "empty_land"];
/// Servers a rack is filled with, so that three power strips and one switch
/// serve them.
const SERVERS_A_RACK: usize = 10;
const STRIPS_A_RACK: usize = 3;

/// How a player goes about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    /// Starts small, sells virtual servers and web hosting, grows only from
    /// what it earns and never borrows.
    Cautious,
    /// Starts with a full first order, adds whole servers for rent, grows
    /// when pools fill and borrows from the credit line when it must.
    Expanding,
    /// Borrows all it can on day one, builds two racks, sells everything,
    /// hires and advertises at once and grows early.
    Reckless,
}

impl Strategy {
    const ALL: [Self; 3] = [Self::Cautious, Self::Expanding, Self::Reckless];

    fn name(self) -> &'static str {
        match self {
            Self::Cautious => "cautious",
            Self::Expanding => "expanding",
            Self::Reckless => "reckless",
        }
    }

    /// Servers of each pool in the first order: virtual, web, whole.
    fn opening(self) -> [u8; 3] {
        match self {
            Self::Cautious => [2, 1, 0],
            Self::Expanding => [3, 1, 2],
            Self::Reckless => [6, 2, 4],
        }
    }

    /// How full a pool may be, in percent, before more servers are bought.
    fn grow_at(self) -> u64 {
        match self {
            Self::Cautious => 80,
            Self::Expanding => 65,
            Self::Reckless => 45,
        }
    }

    /// Cash kept back, in whole units, when buying more.
    fn reserve(self) -> i64 {
        match self {
            Self::Cautious => 6_000,
            Self::Expanding => 3_000,
            Self::Reckless => 0,
        }
    }
}

fn difficulty_name(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Easy => "easy",
        Difficulty::Normal => "normal",
        Difficulty::Hard => "hard",
        Difficulty::Sandbox => "sandbox",
    }
}

/// Where things go on a start's site.
#[derive(Clone)]
struct Layout {
    /// The room to build first, if the start has none.
    build: Option<Rect>,
    /// Power and internet connections to order, if the start has none.
    hookups: Vec<(&'static str, Edge)>,
    door: Option<Edge>,
    panel: (Tile, Facing),
    shelving: Vec<Tile>,
    racks: Vec<(Tile, Facing)>,
    coolers: Vec<(Tile, Facing)>,
    power_trays: Vec<Tile>,
    /// Data trays, apart from the run from the internet line.
    data_trays: Vec<Tile>,
    /// Where the data trays meet the run from the internet line.
    data_hub: Tile,
}

/// The back room's layout moved by an offset.
fn room_layout(dx: i32, dy: i32) -> Layout {
    let at = |(x, y): Tile| (x + dx, y + dy);
    let row = |y: i32, from: i32, to: i32| (from..=to).map(move |x| at((x, y)));
    let mut power_trays: Vec<Tile> = row(29, 19, 28).collect();
    power_trays.extend((30..=36).map(|y| at((19, y))));
    power_trays.extend(row(31, 20, 26));
    power_trays.extend(row(34, 20, 26));
    let mut data_trays: Vec<Tile> = row(31, 21, 26).collect();
    data_trays.extend(row(34, 21, 26));
    data_trays.extend((32..=33).map(|y| at((21, y))));
    let mut racks: Vec<(Tile, Facing)> = (21..=26).map(|x| (at((x, 31)), Facing::PosY)).collect();
    racks.extend((21..=26).map(|x| (at((x, 34)), Facing::NegY)));
    Layout {
        build: None,
        hookups: Vec::new(),
        door: None,
        panel: (at((21, 29)), Facing::NegY),
        shelving: vec![at((27, 30)), at((27, 31)), at((27, 32))],
        racks,
        coolers: vec![
            (at((24, 29)), Facing::NegY),
            (at((26, 29)), Facing::NegY),
            (at((19, 32)), Facing::NegX),
            (at((19, 34)), Facing::NegX),
            (at((22, 29)), Facing::NegY),
            (at((28, 29)), Facing::NegY),
        ],
        power_trays,
        data_trays,
        data_hub: at((21, 34)),
    }
}

fn layout(start: &str) -> Layout {
    match start {
        "starter_room" => room_layout(0, 0),
        // The same room built on the plot, nearer the street.
        "empty_land" => {
            let (dx, dy) = (3, 17);
            let mut layout = room_layout(dx, dy);
            let room = Rect::new(19 + dx, 29 + dy, 10, 8);
            let front = room.y + room.height;
            layout.build = Some(room);
            layout.hookups = vec![
                ("brightwater_17", Edge::new(20 + dx, front, Axis::X)),
                ("hedgerow_1g", Edge::new(26 + dx, front, Axis::X)),
            ];
            layout.door = Some(Edge::new(23 + dx, front, Axis::X));
            layout
        }
        other => panic!("no layout for {other}"),
    }
}

/// One month as the harness saw it.
#[derive(Clone, Debug, Default)]
struct Month {
    label: String,
    net: i64,
    income: i64,
    costs: i64,
    /// Cash less everything borrowed, at the end of the month.
    equity: i64,
    cash: i64,
    clients: u32,
    servers: usize,
    reputation: u32,
    full: [u64; 3],
    tickets: usize,
    mood: u32,
}

#[derive(Clone, Debug, Default)]
struct Report {
    name: String,
    months: Vec<Month>,
    start_equity: i64,
    /// Utility outages, overheated machines and cut-offs.
    outages: u32,
    overheated: u32,
    cutoffs: u32,
    most_days_in_debt: u16,
    /// Loans taken: from the start's credit line (most drawn) and the bank.
    credit_drawn: i64,
    bank_loans: Vec<String>,
    defaults: u32,
    staff: usize,
    lost: BTreeMap<String, u32>,
    failed: BTreeMap<String, u32>,
    events: BTreeMap<String, u32>,
    notes: String,
}

impl Report {
    /// The first month from which every month made a profit.
    fn steady_profit(&self) -> Option<usize> {
        let last_loss = self.months.iter().rposition(|m| m.net <= 0);
        match last_loss {
            None => Some(1),
            Some(i) if i + 1 < self.months.len() => Some(i + 2),
            Some(_) => None,
        }
    }

    /// The first month that ended with more than the company began with,
    /// after all it borrowed.
    fn payback(&self) -> Option<usize> {
        self.months
            .iter()
            .position(|m| m.equity >= self.start_equity)
            .map(|i| i + 1)
    }

    /// The lowest the company's worth fell, and the month it began to rise
    /// from there, if it did.
    fn low_point(&self) -> (i64, Option<usize>) {
        let Some((i, low)) = self
            .months
            .iter()
            .enumerate()
            .min_by_key(|(i, m)| (m.equity, *i))
            .map(|(i, m)| (i, m.equity))
        else {
            return (self.start_equity, None);
        };
        let low = low.min(self.start_equity);
        let rose = self.months.last().is_some_and(|m| m.equity > low);
        (low, rose.then_some(i + 2))
    }

    fn sunk(&self) -> bool {
        self.cutoffs > 0 || self.most_days_in_debt >= opendc_sim::business::DEBT_DAYS.0
    }
}

/// Rounds a positive sum up to whole thousands.
fn whole_thousands(n: i64) -> i64 {
    let thousands = n / 1000 + i64::from(n % 1000 > 0);
    thousands * 1000
}

fn units(m: Money) -> i64 {
    m.cents() / 100
}

fn month_text(m: Option<usize>) -> String {
    m.map_or_else(|| "-".into(), |m| m.to_string())
}

/// A scripted player.
struct Bot<'a> {
    registry: &'a Registry,
    strategy: Strategy,
    layout: Layout,
    /// What it is setting up, in order; the step it is at.
    stage: u8,
    pools: [u32; 3],
    designs: [Design; 3],
    /// Pools waiting for servers of each design, in order of arrival.
    waiting: [VecDeque<u32>; 3],
    /// Racks in place, in order, with the tile index they took.
    racks: Vec<u32>,
    racks_ordered: usize,
    coolers_ordered: usize,
    panels_ordered: usize,
    hired: BTreeMap<&'static str, u32>,
    last_hire_day: u32,
    offered: bool,
    automated: bool,
    colo_rack: Option<u32>,
    upgraded_power: bool,
    report: Report,
}

impl<'a> Bot<'a> {
    fn new(registry: &'a Registry, strategy: Strategy, start: &str) -> Self {
        let designs = ["used_host", "web", "entry"].map(|d| preset_design(registry, d));
        Self {
            registry,
            strategy,
            layout: layout(start),
            stage: 0,
            pools: [0; 3],
            designs,
            waiting: Default::default(),
            racks: Vec::new(),
            racks_ordered: 0,
            coolers_ordered: 0,
            panels_ordered: 0,
            hired: BTreeMap::new(),
            last_hire_day: 0,
            offered: false,
            automated: false,
            colo_rack: None,
            upgraded_power: false,
            report: Report::default(),
        }
    }

    /// Issues a command, noting why it failed if it did.
    fn try_do(&mut self, game: &mut GameState, command: Command) -> bool {
        match game.apply(self.registry, &command) {
            Ok(()) => true,
            Err(e) => {
                let what = format!("{e:?} on {}", short(&command));
                *self.report.failed.entry(what).or_default() += 1;
                false
            }
        }
    }

    fn cash(game: &GameState) -> i64 {
        units(game.company().cash)
    }

    fn quote(&self, game: &GameState, command: &Command) -> Option<i64> {
        let q = game.quote(self.registry, command);
        q.error.is_none().then(|| units(q.cost))
    }

    /// Whether it can spend this much and keep its reserve.
    fn can_spend(&self, game: &GameState, amount: i64) -> bool {
        Self::cash(game) - amount >= self.strategy.reserve()
    }

    /// Borrows from the start's credit line to cover a purchase, as the
    /// strategy allows.
    fn borrow_for(&mut self, game: &mut GameState, amount: i64) -> bool {
        if self.can_spend(game, amount) {
            return true;
        }
        let cap = match self.strategy {
            Strategy::Cautious => return false,
            Strategy::Expanding => units(game.company().loan_limit) / 2,
            Strategy::Reckless => units(game.company().loan_limit),
        };
        let short = amount + self.strategy.reserve() - Self::cash(game);
        let room = cap - units(game.company().loan);
        if short <= 0 || room < short {
            return false;
        }
        let take = whole_thousands(short);
        let take = take.min(room);
        let ok = self.try_do(
            game,
            Command::TakeLoan {
                amount: Money::from_units(take),
            },
        );
        self.report.credit_drawn = self.report.credit_drawn.max(units(game.company().loan));
        ok && self.can_spend(game, amount)
    }

    fn order_parts(&mut self, game: &mut GameState, part: &str, count: u16) -> bool {
        let command = Command::OrderParts {
            part: id(part),
            length_m: 0,
            count,
        };
        let Some(cost) = self.quote(game, &command) else {
            return self.try_do(game, command);
        };
        self.borrow_for(game, cost) && self.try_do(game, command)
    }

    fn order_servers(&mut self, game: &mut GameState, which: usize, count: u8) -> bool {
        if count == 0 {
            return true;
        }
        let command = Command::OrderServers {
            name: ["Virtual", "Web", "Metal"][which].into(),
            design: self.designs[which].clone(),
            count,
        };
        let Some(cost) = self.quote(game, &command) else {
            return self.try_do(game, command);
        };
        if !(self.borrow_for(game, cost) && self.try_do(game, command)) {
            return false;
        }
        for _ in 0..count {
            self.waiting[which].push_back(self.pools[which]);
        }
        true
    }

    /// A rack with its switch and power strips.
    fn order_rack(&mut self, game: &mut GameState) -> bool {
        if self.racks_ordered >= self.layout.racks.len() {
            return false;
        }
        let parts = [
            ("rack/open_42", 1),
            ("switch/gig_24", 1),
            ("pdu/na_120v_20a", STRIPS_A_RACK as u16),
        ];
        let cost: i64 = parts
            .iter()
            .filter_map(|(p, n)| {
                self.quote(
                    game,
                    &Command::OrderParts {
                        part: id(p),
                        length_m: 0,
                        count: *n,
                    },
                )
            })
            .sum();
        if !self.borrow_for(game, cost) {
            return false;
        }
        for (part, count) in parts {
            self.order_parts(game, part, count);
        }
        self.racks_ordered += 1;
        true
    }

    /// What the first day does, and what waits for building work.
    fn set_up(&mut self, game: &mut GameState) {
        let layout = self.layout.clone();
        match self.stage {
            0 => {
                if let Some(room) = layout.build {
                    self.try_do(
                        game,
                        Command::LayFloor {
                            area: room,
                            kind: id("flooring/concrete"),
                        },
                    );
                    self.try_do(
                        game,
                        Command::BuildWalls {
                            edges: room.perimeter().collect(),
                            kind: id("wall/block"),
                        },
                    );
                    if let Some(door) = layout.door {
                        self.try_do(
                            game,
                            Command::BuildWalls {
                                edges: vec![door],
                                kind: id("wall/door"),
                            },
                        );
                    }
                }
                if self.strategy == Strategy::Reckless {
                    let limit = game.company().loan_limit.minus(game.company().loan);
                    if limit > Money::ZERO {
                        self.try_do(game, Command::TakeLoan { amount: limit });
                        self.report.credit_drawn = units(game.company().loan);
                    }
                }
                self.stage = 1;
            }
            1 => {
                // Walls and floors first.
                if game.campus().queue().len() > 0 {
                    return;
                }
                for (plan, edge) in &layout.hookups {
                    self.try_do(
                        game,
                        Command::OrderHookup {
                            plan: id(&format!("utility_plan/{plan}")),
                            edge: *edge,
                            express: false,
                        },
                    );
                }
                self.try_do(
                    game,
                    Command::LayShelving {
                        along_y: false,
                        tiles: layout.shelving.clone(),
                        kind: id("shelving/steel"),
                    },
                );
                self.try_do(
                    game,
                    Command::LayTrays {
                        kind: id("tray/power_overhead"),
                        tiles: layout.power_trays.clone(),
                    },
                );
                let internet = internet_hookup(game, self.registry);
                let mut data = layout.data_trays.clone();
                if let Some(inside) = internet.and_then(|h| game.campus().indoor_end(h)) {
                    data.extend(run_of(inside, layout.data_hub));
                }
                self.try_do(
                    game,
                    Command::LayTrays {
                        kind: id("tray/data_overhead"),
                        tiles: data,
                    },
                );
                self.stage = 2;
            }
            2 => {
                // Shelves have to be up before anything is delivered.
                if game.campus().queue().len() > 0 {
                    return;
                }
                self.open_pools(game);
                self.order_parts(game, "panel/na_100", 1);
                self.panels_ordered = 1;
                self.order_parts(game, "switch/wren_r4", 1);
                let has_cooler = game
                    .plant()
                    .gear()
                    .any(|(_, g)| matches!(g.kind, Kind::Cooler(_)));
                if !has_cooler {
                    self.order_parts(game, "cooling_unit/wall_unit_5", 1);
                }
                self.coolers_ordered = 1;
                let racks = if self.strategy == Strategy::Reckless {
                    2
                } else {
                    1
                };
                for _ in 0..racks {
                    self.order_rack(game);
                }
                let [v, w, m] = self.strategy.opening();
                self.order_servers(game, 0, v);
                self.order_servers(game, 1, w);
                self.order_servers(game, 2, m);
                if self.strategy == Strategy::Reckless {
                    self.hire(game, "support");
                    self.hire(game, "sales");
                    self.automate(game);
                    for segment in ["hobbyists", "site_owners"] {
                        self.try_do(
                            game,
                            Command::SetAdBudget {
                                segment: id(&format!("segment/{segment}")),
                                daily: 20,
                            },
                        );
                    }
                }
                self.stage = 3;
            }
            _ => {}
        }
    }

    fn open_pools(&mut self, game: &mut GameState) {
        let systems = ["os/trestle", "os/porchlight", "os/larkspur"];
        let names = ["Virtual", "Web", "Metal"];
        for i in 0..3 {
            self.try_do(
                game,
                Command::CreatePool {
                    name: names[i].into(),
                    system: id(systems[i]),
                },
            );
            self.pools[i] = game.business().pools().last().map_or(0, |p| p.number);
            // Drives are kept in arrays, so that one dying loses nothing.
            let raid = [RaidLevel::Raid5, RaidLevel::Raid1, RaidLevel::Raid1][i];
            self.try_do(
                game,
                Command::SetPoolStorage {
                    pool: self.pools[i],
                    raid: Some(raid),
                    hot_spare: false,
                },
            );
        }
        // And spares are kept of every drive in use.
        let least = if self.strategy == Strategy::Cautious {
            1
        } else {
            2
        };
        for part in ["drive/m2_480", "drive/hdd_ent_4t_used", "drive/m2_ent_480"] {
            self.try_do(
                game,
                Command::SetSpareFloor {
                    part: id(part),
                    least,
                },
            );
        }
        self.try_do(
            game,
            Command::SetOversell {
                pool: self.pools[0],
                oversell: Oversell {
                    cpu: 300,
                    memory: 100,
                    disk: 150,
                },
            },
        );
    }

    /// Puts plans on sale once there is something to sell on.
    fn offer(&mut self, game: &mut GameState) {
        let mut plans: Vec<(&str, Option<u32>)> = vec![
            ("vps_small", Some(self.pools[0])),
            ("vps_medium", Some(self.pools[0])),
            ("web_10", Some(self.pools[1])),
            ("web_25", Some(self.pools[1])),
        ];
        if self.strategy != Strategy::Cautious {
            plans.push(("dedicated_starter", Some(self.pools[2])));
        }
        if self.strategy == Strategy::Reckless {
            plans.push(("vps_large", Some(self.pools[0])));
            plans.push(("colo_1u", None));
            plans.push(("colo_2u", None));
        }
        for (template, pool) in plans {
            let Some(mut terms) =
                terms_from_template(self.registry, &id(&format!("plan_template/{template}")))
            else {
                continue;
            };
            terms.pool = pool;
            self.try_do(
                game,
                Command::SavePlan {
                    number: None,
                    terms: Box::new(terms),
                    keep_old_prices: false,
                },
            );
        }
        self.offered = true;
    }

    fn hire(&mut self, game: &mut GameState, role: &'static str) {
        let day = game.business().day();
        if self.try_do(
            game,
            Command::Hire {
                role: id(&format!("staff/{role}")),
            },
        ) {
            *self.hired.entry(role).or_default() += 1;
            self.last_hire_day = day;
        }
    }

    fn automate(&mut self, game: &mut GameState) {
        let kinds: Vec<Id> = self
            .registry
            .ticket
            .iter()
            .filter(|(_, t)| t.spec.automate_fee.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        for kind in kinds {
            self.try_do(game, Command::SetAutomation { kind, on: true });
        }
        self.automated = true;
    }

    /// Puts what was delivered where it goes.
    fn put_away(&mut self, game: &mut GameState) {
        let stored: Vec<(u32, Kind)> = game
            .plant()
            .stored()
            .map(|(n, g)| (n, g.kind.clone()))
            .collect();
        let mut items = Vec::new();
        for (gear, kind) in &stored {
            match kind {
                Kind::Rack(_) => {
                    let used: BTreeSet<Tile> = game
                        .plant()
                        .gear()
                        .filter_map(|(_, g)| match g.place {
                            Place::Floor { tile, .. } => Some(tile),
                            _ => None,
                        })
                        .collect();
                    if let Some(&(tile, facing)) =
                        self.layout.racks.iter().find(|(t, _)| !used.contains(t))
                    {
                        let place = Place::Floor { tile, facing };
                        if self.try_do(
                            game,
                            Command::Install {
                                items: vec![Placement { gear: *gear, place }],
                            },
                        ) {
                            self.racks.push(*gear);
                        }
                    }
                }
                Kind::Panel(_) => {
                    let (tile, side) = self.layout.panel;
                    self.try_do(
                        game,
                        Command::Install {
                            items: vec![Placement {
                                gear: *gear,
                                place: Place::Wall { tile, side },
                            }],
                        },
                    );
                }
                Kind::Cooler(_) => {
                    let used: BTreeSet<(Tile, Facing)> = game
                        .plant()
                        .gear()
                        .filter_map(|(_, g)| match g.place {
                            Place::Wall { tile, side } => Some((tile, side)),
                            _ => None,
                        })
                        .collect();
                    let spots = self.layout.coolers.clone();
                    for (tile, side) in spots {
                        if used.contains(&(tile, side)) {
                            continue;
                        }
                        let place = Place::Wall { tile, side };
                        if self.try_do(
                            game,
                            Command::Install {
                                items: vec![Placement { gear: *gear, place }],
                            },
                        ) {
                            break;
                        }
                    }
                }
                _ => items.push((*gear, kind.clone())),
            }
        }
        // Into the racks: strips and switches where they are missing, the
        // router into the first, servers where there is room.
        for (gear, kind) in items {
            let rack = match &kind {
                Kind::Pdu(_) => {
                    self.rack_lacking(game, |k| matches!(k, Kind::Pdu(_)), STRIPS_A_RACK)
                }
                Kind::Switch(part) if part.name() == "wren_r4" => self.racks.first().copied(),
                Kind::Switch(_) => self.rack_lacking(
                    game,
                    |k| matches!(k, Kind::Switch(p) if p.name() != "wren_r4"),
                    1,
                ),
                // Servers wait for the rack's switch, so that they never take
                // the router's few ports.
                Kind::Server { .. } => self
                    .rack_lacking(game, |k| matches!(k, Kind::Server { .. }), SERVERS_A_RACK)
                    .filter(|&rack| self.switched(game, rack)),
                _ => None,
            };
            // Keep the colocation rack's space for clients.
            let Some(rack) = rack else { continue };
            let placements =
                game.plant()
                    .plan_mount(self.registry, game.campus(), rack, &[gear], &[]);
            if !placements.is_empty() {
                self.try_do(game, Command::Install { items: placements });
            }
        }
    }

    /// Whether a rack's switch is in and cabled, and the router too.
    fn switched(&self, game: &GameState, rack: u32) -> bool {
        let plant = game.plant();
        let cabled = |n: u32| {
            plant.links().any(|(_, l)| {
                l.installed
                    && (l.a.gear() == Some(n) || l.b.gear() == Some(n))
                    && matches!(
                        (l.a, l.b),
                        (
                            opendc_sim::plant::End::Net { .. }
                                | opendc_sim::plant::End::Uplink { .. },
                            opendc_sim::plant::End::Net { .. }
                                | opendc_sim::plant::End::Uplink { .. }
                        )
                    )
            })
        };
        let mut switch = false;
        let mut router = false;
        for (n, g) in plant.gear() {
            let Kind::Switch(part) = &g.kind else {
                continue;
            };
            if !g.installed || !cabled(n) {
                continue;
            }
            if part.name() == "wren_r4" {
                router = true;
            } else if matches!(g.place, Place::Rack { rack: r, .. } if r == rack) {
                switch = true;
            }
        }
        switch && router
    }

    /// The first rack with fewer than so many of a kind of equipment in it.
    fn rack_lacking(
        &self,
        game: &GameState,
        kind: impl Fn(&Kind) -> bool,
        most: usize,
    ) -> Option<u32> {
        self.racks.iter().copied().find(|&rack| {
            if Some(rack) == self.colo_rack {
                return false;
            }
            let count = game
                .plant()
                .gear()
                .filter(|(_, g)| matches!(g.place, Place::Rack { rack: r, .. } | Place::Side { rack: r, .. } if r == rack))
                .filter(|(_, g)| kind(&g.kind))
                .count();
            count < most
        })
    }

    /// Puts servers that are in place into the pools they were bought for.
    fn assign(&mut self, game: &mut GameState) {
        let servers: Vec<(u32, Design)> = game
            .plant()
            .gear()
            .filter(|(_, g)| g.installed && !matches!(g.place, Place::Store))
            .filter_map(|(n, g)| match &g.kind {
                Kind::Server { design, .. } => Some((n, design.clone())),
                _ => None,
            })
            .filter(|(n, _)| game.business().member(*n).is_none())
            .collect();
        for (gear, design) in servers {
            let Some(which) = self.designs.iter().position(|d| *d == design) else {
                continue;
            };
            let pool = self.waiting[which].pop_front().unwrap_or(self.pools[which]);
            self.try_do(
                game,
                Command::AssignServer {
                    gear,
                    pool: Some(pool),
                },
            );
        }
    }

    /// How full each pool is, in percent of its busiest resource; for whole
    /// servers, of the servers.
    fn fullness(&self, game: &GameState) -> [u64; 3] {
        let business = game.business();
        let mut out = [0; 3];
        for (i, &pool) in self.pools.iter().enumerate().take(2) {
            let (room, taken) = business.pool_figures(self.registry, game.plant(), pool);
            let share = |t: u64, r: u64| (t * 100).checked_div(r).unwrap_or(100);
            out[i] = share(taken.memory_mb, room.memory_mb)
                .max(share(taken.cpu_milli, room.cpu_milli))
                .max(share(taken.ssd_gb, room.ssd_gb))
                .max(share(taken.hdd_gb, room.hdd_gb).min(if taken.hdd_gb == 0 { 0 } else { 100 }));
        }
        let members: Vec<u32> = business
            .members()
            .filter(|(_, m)| m.pool == self.pools[2])
            .map(|(n, _)| n)
            .collect();
        let busy = members
            .iter()
            .filter(|&&n| business.hosted(n).next().is_some())
            .count();
        out[2] = if members.is_empty() {
            100
        } else {
            busy as u64 * 100 / members.len() as u64
        };
        out
    }

    fn servers(game: &GameState) -> usize {
        game.plant()
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Server { .. }))
            .count()
    }

    /// Buys more when the pools fill.
    fn grow(&mut self, game: &mut GameState) {
        // Nothing more until what was ordered is in.
        let pending: usize = self.waiting.iter().map(VecDeque::len).sum();
        if pending > 0 || !game.shop().orders().is_empty() {
            return;
        }
        let full = self.fullness(game);
        let servers = Self::servers(game);
        let room = self
            .racks
            .len()
            .saturating_sub(usize::from(self.colo_rack.is_some()))
            * SERVERS_A_RACK;
        let wanted: Vec<usize> = (0..3)
            .filter(|&i| self.strategy != Strategy::Cautious || i < 2)
            .filter(|&i| full[i] >= self.strategy.grow_at())
            .collect();
        if wanted.is_empty() {
            return;
        }
        if servers + wanted.len() * 2 > room && !self.order_rack(game) {
            return;
        }
        // Heat: a wall unit for every eight servers or so.
        let coolers_needed = (servers + 2 * wanted.len()).div_ceil(8);
        if coolers_needed > self.coolers_ordered
            && self.coolers_ordered < self.layout.coolers.len()
            && self.order_parts(game, "cooling_unit/wall_unit_5", 1)
        {
            self.coolers_ordered += 1;
        }
        // A bigger power line once the small one fills.
        let power = game.power_flow(self.registry);
        let capacity_w = game.campus().capacity(opendc_data::defs::Service::Power) * 1000;
        if !self.upgraded_power && u64::from(power.utility_watts) * 100 > capacity_w * 70 {
            let hookup = game
                .campus()
                .hookups()
                .find(|(_, h)| {
                    h.active
                        .as_ref()
                        .is_some_and(|s| s.service == opendc_data::defs::Service::Power)
                })
                .map(|(n, _)| n);
            if let Some(hookup) = hookup {
                let command = Command::ChangeHookup {
                    hookup,
                    plan: id("utility_plan/brightwater_60"),
                    express: false,
                };
                if let Some(cost) = self.quote(game, &command)
                    && self.borrow_for(game, cost)
                {
                    self.upgraded_power = self.try_do(game, command);
                }
            }
        }
        for which in wanted {
            let count = if self.strategy == Strategy::Reckless {
                3
            } else {
                2
            };
            self.order_servers(game, which, count);
        }
    }

    /// Hires and buys tools as the work grows.
    fn staff(&mut self, game: &mut GameState) {
        let business = game.business();
        let day = business.day();
        let clients = business.in_service();
        let open = business.tickets().len();
        if !self.automated && clients >= 8 {
            self.automate(game);
        }
        if day < self.last_hire_day + 21 {
            return;
        }
        let support = self.hired.get("support").copied().unwrap_or(0);
        let (cared, room) = game.business().care_load(self.registry);
        if open > 6 + 6 * support as usize || cared > room {
            self.hire(game, "support");
            return;
        }
        let tech = self.hired.get("technician").copied().unwrap_or(0);
        if Self::servers(game) > 20 * (tech as usize + 1) && self.strategy != Strategy::Cautious {
            self.hire(game, "technician");
        }
    }

    /// Bank loans, ads and the colocation rack, by strategy.
    fn money(&mut self, game: &mut GameState) {
        let level = game.business().level();
        if self.strategy == Strategy::Reckless {
            let taken: Vec<Id> = game
                .business()
                .bank_loans()
                .iter()
                .map(|l| l.offer.clone())
                .collect();
            let offers: Vec<Id> = opendc_sim::business::open_offers(self.registry, level)
                .filter(|o| !taken.contains(o))
                .cloned()
                .collect();
            for offer in offers {
                if game.business().loans_locked_days() == 0
                    && self.try_do(
                        game,
                        Command::TakeBankLoan {
                            offer: offer.clone(),
                        },
                    )
                {
                    self.report.bank_loans.push(offer.name().to_owned());
                }
            }
            if self.colo_rack.is_none() && self.racks.len() >= 2 {
                let rack = self.racks[1];
                if self.try_do(game, Command::SetColoRack { rack, on: true }) {
                    self.colo_rack = Some(rack);
                }
            }
        }
        if self.strategy == Strategy::Expanding
            && Self::cash(game) < 0
            && game.business().bank_loans().is_empty()
            && game.business().loans_locked_days() == 0
        {
            let offer = opendc_sim::business::open_offers(self.registry, level)
                .next()
                .cloned();
            if let Some(offer) = offer
                && self.try_do(
                    game,
                    Command::TakeBankLoan {
                        offer: offer.clone(),
                    },
                )
            {
                self.report.bank_loans.push(offer.name().to_owned());
            }
        }
        // Anyone careful draws on the credit line rather than run into debt
        // and have the power cut off.
        let cash = Self::cash(game);
        let room = units(game.company().loan_limit) - units(game.company().loan);
        if cash < 0 && room > 0 {
            let take = whole_thousands(-cash).min(room);
            self.try_do(
                game,
                Command::TakeLoan {
                    amount: Money::from_units(take),
                },
            );
            self.report.credit_drawn = self.report.credit_drawn.max(units(game.company().loan));
        }
        // Pays the credit line back once well ahead.
        let loan = units(game.company().loan);
        let spare = Self::cash(game) - 4 * self.strategy.reserve().max(5_000);
        if self.strategy != Strategy::Reckless && loan > 0 && spare > 1_000 {
            let amount = spare.min(loan);
            self.try_do(
                game,
                Command::RepayLoan {
                    amount: Money::from_units(amount),
                },
            );
        }
    }

    /// Once a day.
    fn day(&mut self, game: &mut GameState) {
        if self.stage < 3 {
            self.set_up(game);
            return;
        }
        if !self.offered && !self.racks.is_empty() {
            self.offer(game);
        }
        self.grow(game);
        self.staff(game);
        self.money(game);
    }

    /// Once an hour.
    fn hour(&mut self, game: &mut GameState) {
        if self.stage >= 2 {
            self.put_away(game);
            self.assign(game);
        }
    }
}

fn internet_hookup(game: &GameState, registry: &Registry) -> Option<u32> {
    let _ = registry;
    game.campus()
        .hookups()
        .find(|(_, h)| {
            let sub = h.active.as_ref().map(|s| s.service);
            let order = h.pending.as_ref().map(|o| o.subscription.service);
            sub.or(order) == Some(opendc_data::defs::Service::Internet)
        })
        .map(|(n, _)| n)
}

/// A command's name, for the list of failures.
fn short(command: &Command) -> String {
    let text = format!("{command:?}");
    text.split([' ', '(', '{']).next().unwrap_or("").to_owned()
}

fn new_game(start: &str, difficulty: Difficulty, seed: u64) -> NewGame {
    let mut levels = Levels::all(Complexity::Technician);
    levels = levels
        .with(Skill::Hardware, Complexity::Engineer)
        .with(Skill::Chores, Complexity::Engineer);
    NewGame {
        start: id(&format!("start/{start}")),
        region: id("region/na"),
        place: None,
        company_name: "Balance".into(),
        seed,
        failure_percent: difficulty.failure_percent(),
        late_percent: difficulty.late_percent(),
        terms: difficulty.terms(),
        complexity: Complexity::Engineer,
        levels: Some(levels),
    }
}

fn play(
    registry: &Registry,
    start: &str,
    difficulty: Difficulty,
    strategy: Strategy,
    months: usize,
    seed: u64,
) -> Report {
    let mut game = GameState::new(registry, &new_game(start, difficulty, seed)).unwrap();
    let mut bot = Bot::new(registry, strategy, start);
    bot.report.name = format!(
        "{}/{}/{}",
        start,
        difficulty_name(difficulty),
        strategy.name()
    );
    let company = game.company();
    bot.report.start_equity = units(company.cash.minus(company.loan));
    let mut last_news = game.business().news().last().cloned();
    let mut filed = 0;
    let tracing = std::env::var("BALANCE_TRACE").is_ok();
    let mut worst_gap = (0, 0);
    let mut lost_before: Vec<(String, u32)> = Vec::new();
    let day_ticks = u64::from(TICKS_PER_DAY);
    let mut tick: u64 = 0;
    while filed < months {
        if tick.is_multiple_of(60) {
            bot.hour(&mut game);
            if tracing {
                let gap = game
                    .business()
                    .clients()
                    .filter(|c| {
                        c.state == opendc_sim::business::ClientState::Active && c.gap_minutes > 0
                    })
                    .count();
                if gap > worst_gap.0 {
                    worst_gap = (gap, game.minute_of_day() / 60);
                }
            }
        }
        if tick.is_multiple_of(day_ticks) {
            bot.day(&mut game);
            // News since yesterday.
            let news: Vec<_> = game.business().news().cloned().collect();
            let new_from = match &last_news {
                Some(last) => news.iter().rposition(|n| n == last).map_or(0, |i| i + 1),
                None => 0,
            };
            for n in &news[new_from..] {
                match n.event {
                    Event::PowerFailed | Event::LineFailed | Event::LineCut => {
                        bot.report.outages += 1;
                    }
                    Event::Overheated => bot.report.overheated += 1,
                    Event::CutOff => bot.report.cutoffs += 1,
                    Event::LoanDefault => bot.report.defaults += 1,
                    _ => {}
                }
                if std::env::var("BALANCE_TRACE").is_ok()
                    && !matches!(n.event, Event::Signed | Event::Started)
                {
                    println!(
                        "{} {} {:?} {} {}",
                        bot.report.name, n.date, n.event, n.client, n.plan
                    );
                }
                let key = format!("{:?}", n.event);
                *bot.report.events.entry(key).or_default() += 1;
            }
            last_news = news.last().cloned();
            if std::env::var("BALANCE_TRACE").is_ok() {
                let business = game.business();
                let active: Vec<_> = business
                    .clients()
                    .filter(|c| c.state == opendc_sim::business::ClientState::Active)
                    .collect();
                let down = active.iter().filter(|c| c.month_down > 0).count();
                let slow = active.iter().filter(|c| c.slow_now).count();
                let mood = active
                    .iter()
                    .map(|c| u32::from(c.satisfaction))
                    .sum::<u32>()
                    / (active.len() as u32).max(1);
                let hottest = game
                    .plant()
                    .gear()
                    .filter(|(_, g)| matches!(g.kind, Kind::Server { .. }))
                    .map(|(_, g)| g.climate.inlet)
                    .max()
                    .unwrap_or(0);
                let flow = game.power_flow(registry);
                let net = game.network(registry);
                let gap = active.iter().filter(|c| c.gap_minutes > 0).count();
                let online = game
                    .plant()
                    .gear()
                    .filter(|(n, g)| {
                        matches!(g.kind, Kind::Server { .. }) && net.online.contains_key(n)
                    })
                    .count();
                let hung = game
                    .plant()
                    .gear()
                    .filter(|(n, g)| matches!(g.kind, Kind::Server { .. }) && !flow.running(*n))
                    .count();
                let mut kinds: BTreeMap<String, u32> = BTreeMap::new();
                for t in business.tickets() {
                    *kinds
                        .entry(format!(
                            "{}{}",
                            t.kind.name(),
                            if t.late { "!" } else { "" }
                        ))
                        .or_default() += 1;
                }
                println!(
                    "{} {} gap {gap} worst-gap {worst_gap:?} online {online} not-running {hung} {kinds:?}",
                    bot.report.name,
                    game.date()
                );
                worst_gap = (0, 0);
                println!(
                    "{} {} day: active {} down-this-month {} slow {} mood {} rep {} hottest {} watts {} tickets {}",
                    bot.report.name,
                    game.date(),
                    active.len(),
                    down,
                    slow,
                    mood,
                    business.reputation(),
                    hottest,
                    flow.utility_watts,
                    business.tickets().len()
                );
            }
            bot.report.most_days_in_debt = bot
                .report
                .most_days_in_debt
                .max(game.business().days_in_debt());
            let business = game.business();
            let count = business.months().count();
            if count == filed {
                lost_before = business
                    .lost()
                    .map(|(w, n)| (format!("{w:?}"), n))
                    .collect();
            }
            if count > filed {
                let m = business.months().last().unwrap();
                let company = game.company();
                let borrowed: i64 = units(company.loan)
                    + business
                        .bank_loans()
                        .iter()
                        .map(|l| units(l.owed))
                        .sum::<i64>();
                bot.report.months.push(Month {
                    label: format!("{}-{:02}", m.year, m.month),
                    net: units(m.ledger.net()),
                    income: units(m.ledger.income()),
                    costs: units(m.ledger.costs()),
                    equity: units(company.cash) - borrowed,
                    cash: units(company.cash),
                    clients: m.clients,
                    servers: Bot::servers(&game),
                    reputation: m.reputation,
                    full: bot.fullness(&game),
                    tickets: business.tickets().len(),
                    mood: {
                        let active: Vec<u32> = business
                            .clients()
                            .filter(|c| c.state == opendc_sim::business::ClientState::Active)
                            .map(|c| u32::from(c.satisfaction))
                            .collect();
                        active.iter().sum::<u32>() / (active.len() as u32).max(1)
                    },
                });
                filed = bot.report.months.len();
                for (why, n) in std::mem::take(&mut lost_before) {
                    *bot.report.lost.entry(why).or_default() += n;
                }
            }
        }
        game.step(registry);
        tick += 1;
    }
    bot.report.staff = game.business().staff().len();
    let network = game.network(registry);
    let power = game.power_flow(registry);
    let mut servers = Vec::new();
    for (n, g) in game.plant().gear() {
        if !matches!(g.kind, Kind::Server { .. }) {
            continue;
        }
        let member = game.business().member(n);
        servers.push(format!(
            "{n}:{}{}{}{}",
            if network.online.contains_key(&n) {
                ""
            } else {
                " offline"
            },
            if power.running(n) { "" } else { " off" },
            match member {
                None => " unpooled".to_owned(),
                Some(m) if m.install_left > 0 => format!(" installing {}", m.install_left),
                Some(_) => String::new(),
            },
            if g.installed { "" } else { " not-installed" },
        ));
        if !network.online.contains_key(&n) {
            let links: Vec<String> = game
                .plant()
                .links()
                .filter(|(_, l)| l.a.gear() == Some(n) || l.b.gear() == Some(n))
                .map(|(_, l)| {
                    format!(
                        "{:?}-{:?}{}",
                        l.a,
                        l.b,
                        if l.installed { "" } else { "(pending)" }
                    )
                })
                .collect();
            servers.push(format!("{:?} links {links:?}", g.place));
        }
    }
    let setup = game
        .business()
        .clients()
        .filter(|c| c.state == opendc_sim::business::ClientState::Setup)
        .map(|c| format!("{:?}@{:?}", c.terms.product, c.host))
        .collect::<Vec<_>>();
    bot.report.notes = format!("servers [{}] setup {:?}", servers.join(", "), setup);
    bot.report
}

fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn loans_text(loans: &[String]) -> String {
    let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
    for l in loans {
        *counts.entry(l).or_default() += 1;
    }
    if counts.is_empty() {
        return "-".into();
    }
    counts
        .iter()
        .map(|(l, n)| format!("{l} x{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn table(reports: &[Report]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| run | profit from | worth rising from | payback | lowest worth | worth m3 | worth m6 | worth m12 | clients | servers | credit used | bank loans | outages | overheated | debt days | cut off |"
    );
    let _ = writeln!(out, "|{}", "---|".repeat(16));
    for r in reports {
        let at = |i: usize| r.months.get(i - 1).map_or(0, |m| m.equity);
        let last = r.months.last().cloned().unwrap_or_default();
        let (low, rising) = r.low_point();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            r.name,
            month_text(r.steady_profit()),
            month_text(rising),
            month_text(r.payback()),
            low,
            at(3),
            at(6),
            at(12),
            last.clients,
            last.servers,
            r.credit_drawn,
            loans_text(&r.bank_loans),
            r.outages,
            r.overheated,
            r.most_days_in_debt,
            r.cutoffs,
        );
    }
    out
}

fn details(r: &Report) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}: start equity {}, staff {}, sunk {}",
        r.name,
        r.start_equity,
        r.staff,
        r.sunk()
    );
    for m in &r.months {
        let _ = writeln!(
            out,
            "  {} net {:>7} in {:>7} out {:>7} cash {:>8} equity {:>8} clients {:>4} servers {:>3} rep {:>5} full {:?} tickets {} mood {}",
            m.label,
            m.net,
            m.income,
            m.costs,
            m.cash,
            m.equity,
            m.clients,
            m.servers,
            m.reputation,
            m.full,
            m.tickets,
            m.mood
        );
    }
    let _ = writeln!(out, "  lost shoppers: {:?}", r.lost);
    let _ = writeln!(out, "  news: {:?}", r.events);
    let _ = writeln!(out, "  {}", r.notes);
    if !r.failed.is_empty() {
        let _ = writeln!(out, "  refused commands: {:?}", r.failed);
    }
    out
}

#[test]
#[ignore = "a long run for balancing; run it on purpose"]
fn balance() {
    let registry = registry();
    let months = env_number("BALANCE_MONTHS", 12);
    let threads = env_number("BALANCE_THREADS", 2).max(1);
    let seeds = env_number("BALANCE_SEEDS", 1).max(1) as u64;
    let only = std::env::var("BALANCE_ONLY").unwrap_or_default();
    let mut runs = Vec::new();
    for start in STARTS {
        for difficulty in DIFFICULTIES {
            for strategy in Strategy::ALL {
                for seed in 1..=seeds {
                    let name = format!(
                        "{start}/{}/{}",
                        difficulty_name(difficulty),
                        strategy.name()
                    );
                    if name.contains(&only) {
                        runs.push((start, difficulty, strategy, seed));
                    }
                }
            }
        }
    }
    let next = std::sync::Mutex::new(runs.iter().enumerate());
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some((i, &(start, difficulty, strategy, seed))) =
                        next.lock().unwrap().next()
                    else {
                        break;
                    };
                    let mut report = play(&registry, start, difficulty, strategy, months, seed);
                    if seeds > 1 {
                        report.name = format!("{} #{seed}", report.name);
                    }
                    results.lock().unwrap().push((i, report));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(i, _)| *i);
    let reports: Vec<Report> = results.into_iter().map(|(_, r)| r).collect();
    for r in &reports {
        println!("{}", details(r));
    }
    println!("{}", table(&reports));
}
