//! What a way of beginning already has in place: trays up, equipment racked,
//! cabled and running, pools and plans selling, clients signed and faults on
//! their way. It is put in with ordinary commands, paid for by nobody, and
//! finished at once, as a plan shows things. It has a random stream of its
//! own, so it shifts nothing that happens during play.

use std::collections::BTreeMap;

use opendc_data::defs::{FaultKind, Fitted, Side, Start};
use opendc_data::{Id, Registry};

use crate::business::terms_from_template;
use crate::plant::{Component, End, Facing, Kind, MEMORY_ERRORS, Place, Placement};
use crate::server::{Design, Goods};
use crate::{Command, GameState, NewGameError, Rng};

/// The random stream that furnishing draws on.
const STREAM: u64 = 3;

/// What has been put in so far, in the order the start lists it.
#[derive(Default)]
struct Fitting {
    racks: Vec<u32>,
    servers: Vec<u32>,
    coolers: Vec<u32>,
    colo_racks: Vec<u32>,
}

fn facing(side: Side) -> Facing {
    match side {
        Side::PosX => Facing::PosX,
        Side::PosY => Facing::PosY,
        Side::NegX => Facing::NegX,
        Side::NegY => Facing::NegY,
    }
}

/// Every tile from one to another, along x and then along y.
fn run_of(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let mut tiles = vec![from];
    let mut at = from;
    while at.0 != to.0 {
        at.0 += (to.0 - at.0).signum();
        tiles.push(at);
    }
    while at.1 != to.1 {
        at.1 += (to.1 - at.1).signum();
        tiles.push(at);
    }
    tiles
}

/// Whether a part can be used on a kind of mains. Only parts that carry power
/// are tied to one.
fn on_mains(registry: &Registry, part: &Id, region: &Id) -> bool {
    let regions = registry
        .pdu
        .get(part)
        .map(|p| &p.spec.item.regions)
        .or_else(|| registry.panel.get(part).map(|p| &p.spec.item.regions))
        .or_else(|| registry.power_unit.get(part).map(|p| &p.spec.item.regions))
        .or_else(|| {
            registry
                .cooling_unit
                .get(part)
                .map(|p| &p.spec.item.regions)
        })
        .or_else(|| registry.breaker.get(part).map(|p| &p.spec.item.regions));
    regions.is_none_or(|r| r.contains(region))
}

fn trouble(what: &str) -> NewGameError {
    NewGameError::Setup(what.to_owned())
}

impl GameState {
    /// Puts in what a start has in place. Nothing is charged for it.
    pub(crate) fn furnish(
        &mut self,
        registry: &Registry,
        start: &Start,
        seed: u64,
    ) -> Result<(), NewGameError> {
        let nothing = start.trays.is_empty()
            && start.fitted.is_empty()
            && start.pools.is_empty()
            && start.colo_plans.is_empty();
        if nothing {
            return Ok(());
        }
        let (cash, unlimited) = (self.company.cash, self.company.unlimited);
        self.company.unlimited = true;
        let play_rng = std::mem::replace(&mut self.rng, Rng::new(seed, STREAM));
        let done = self.furnish_all(registry, start);
        self.rng = play_rng;
        (self.company.cash, self.company.unlimited) = (cash, unlimited);
        done
    }

    fn furnish_all(&mut self, registry: &Registry, start: &Start) -> Result<(), NewGameError> {
        for run in &start.trays {
            let tiles = run_of(run.from, run.to);
            self.do_command(
                registry,
                Command::LayTrays {
                    tiles,
                    kind: run.kind.clone(),
                },
            )?;
        }
        self.campus.finish_all();
        let mut fitting = Fitting::default();
        for fitted in &start.fitted {
            self.fit(registry, fitted, &mut fitting)?;
        }
        self.plant.finish_all();
        // Everything is cabled the way the technician level would cable it,
        // whatever the level, and then finished.
        self.plant.want_cables_for_all();
        self.auto_cable(registry);
        self.auto_lines(registry);
        self.plant.finish_all();
        let online = self.network(registry).online;
        if fitting.servers.iter().any(|s| !online.contains_key(s)) {
            return Err(trouble("a fitted server is not online"));
        }
        for &rack in &fitting.colo_racks {
            self.do_command(registry, Command::SetColoRack { rack, on: true })?;
        }
        let plans = self.open_for_business(registry, start, &fitting)?;
        self.sign_clients(registry, start, &plans)?;
        self.plant.age_at_start(registry, start.age_days);
        self.break_things(registry, start, &fitting);
        self.business.forget_news();
        Ok(())
    }

    fn do_command(&mut self, registry: &Registry, command: Command) -> Result<(), NewGameError> {
        self.apply(registry, &command)
            .map_err(|e| NewGameError::Setup(format!("{command:?} was refused: {e:?}")))
    }

    /// Puts one line of a start's equipment in place.
    fn fit(
        &mut self,
        registry: &Registry,
        fitted: &Fitted,
        fitting: &mut Fitting,
    ) -> Result<(), NewGameError> {
        let region = self.plant.region().clone();
        let goods = match &fitted.design {
            Some(design) => {
                let preset = &registry
                    .server_design
                    .get(design)
                    .ok_or_else(|| trouble("no such server design"))?
                    .spec;
                let design = Design::from_preset(registry, preset)
                    .map_err(|_| trouble("a server design cannot be built"))?;
                Goods::Server(Box::new(design))
            }
            None => {
                let part = fitted
                    .parts
                    .iter()
                    .find(|p| on_mains(registry, p, &region))
                    .ok_or_else(|| trouble("no fitted part for these mains"))?;
                Goods::Part {
                    part: part.clone(),
                    length_m: 0,
                }
            }
        };
        let rng = &mut self.rng;
        let added = self
            .plant
            .fit_at_start(registry, rng, goods, (&fitted.name, fitted.count));
        let items = match (fitted.rack, fitted.at, fitted.facing) {
            (Some(index), _, _) => {
                let rack = *fitting
                    .racks
                    .get(usize::from(index))
                    .ok_or_else(|| trouble("no such fitted rack"))?;
                let items = self
                    .plant
                    .plan_mount(registry, &self.campus, rack, &added, &[]);
                if items.len() != added.len() {
                    return Err(trouble("no room in a fitted rack"));
                }
                items
            }
            (None, Some(tile), Some(side)) => added
                .iter()
                .enumerate()
                .map(|(i, &gear)| {
                    let facing = facing(side);
                    // More than one stand in a row across the way they face.
                    let step = facing.next().step();
                    let i = i as i32;
                    let tile = (tile.0 + step.0 * i, tile.1 + step.1 * i);
                    let place = if fitted.wall {
                        Place::Wall { tile, side: facing }
                    } else {
                        Place::Floor { tile, facing }
                    };
                    Placement { gear, place }
                })
                .collect(),
            _ => return Err(trouble("fitted equipment has nowhere to go")),
        };
        self.do_command(registry, Command::Install { items })?;
        for &gear in &added {
            match self.plant.item(gear).map(|g| &g.kind) {
                Some(Kind::Rack(_)) => {
                    fitting.racks.push(gear);
                    if fitted.colo {
                        fitting.colo_racks.push(gear);
                    }
                }
                Some(Kind::Server { .. }) => fitting.servers.push(gear),
                Some(Kind::Cooler(_)) => fitting.coolers.push(gear),
                _ => {}
            }
        }
        Ok(())
    }

    /// Makes the start's pools and plans. Returns the plan made from each
    /// ready-made one.
    fn open_for_business(
        &mut self,
        registry: &Registry,
        start: &Start,
        fitting: &Fitting,
    ) -> Result<BTreeMap<Id, u32>, NewGameError> {
        let mut plans = BTreeMap::new();
        let mut offer = |game: &mut Self, template: &Id, pool: Option<u32>| {
            let mut terms =
                terms_from_template(registry, template).ok_or_else(|| trouble("no such plan"))?;
            terms.pool = pool;
            game.do_command(
                registry,
                Command::SavePlan {
                    number: None,
                    terms: Box::new(terms),
                    keep_old_prices: false,
                },
            )?;
            let made = game.business.plans().last().map(|p| p.number);
            plans.insert(template.clone(), made.unwrap_or(0));
            Ok::<(), NewGameError>(())
        };
        for pool in &start.pools {
            self.do_command(
                registry,
                Command::CreatePool {
                    name: pool.name.clone(),
                    system: pool.system.clone(),
                },
            )?;
            let number = self.business.pools().last().map(|p| p.number);
            let servers: Vec<u32> = fitting
                .servers
                .iter()
                .copied()
                .filter(|&s| self.plant.item(s).is_some_and(|g| g.name == pool.servers))
                .collect();
            for gear in servers {
                self.do_command(registry, Command::AssignServer { gear, pool: number })?;
            }
            for template in &pool.plans {
                offer(self, template, number)?;
            }
        }
        for template in &start.colo_plans {
            offer(self, template, None)?;
        }
        Ok(plans)
    }

    /// Signs the start's clients and has them served from the first minute.
    /// Colocation clients' own hardware comes at once and is racked.
    fn sign_clients(
        &mut self,
        registry: &Registry,
        start: &Start,
        plans: &BTreeMap<Id, u32>,
    ) -> Result<(), NewGameError> {
        let mut signed = Vec::new();
        for client in &start.clients {
            let plan = plans
                .get(&client.plan)
                .copied()
                .ok_or_else(|| trouble("a client's plan is not offered"))?;
            for _ in 0..client.count {
                let (business, mut ground) = self.ground(registry);
                let number = business
                    .sign_at_start(&mut ground, &client.segment, plan)
                    .ok_or_else(|| trouble("a client cannot be signed"))?;
                signed.push(number);
            }
        }
        // What colocation clients send arrives at once.
        for order in self.shop.take_orders_but(&Default::default()) {
            self.plant.receive(registry, &mut self.rng, &order);
        }
        self.plant.claim();
        for _ in 0..2 {
            let (business, mut ground) = self.ground(registry);
            business.arrange_colo(&mut ground);
            self.plant.finish_all();
        }
        let online = self.network(registry).online;
        for number in signed {
            let gear: Vec<u32> = self.plant.client_gear(number).map(|(id, _)| id).collect();
            if let Some(&off) = gear.iter().find(|g| !online.contains_key(g)) {
                let waiting = self.business.client(number).and_then(|c| c.waiting);
                let place = self.plant.item(off).map(|g| g.place);
                return Err(NewGameError::Setup(format!(
                    "a client's own hardware is not online ({place:?}, waiting for {waiting:?})"
                )));
            }
            if !self.business.serve_from_start(number) {
                return Err(trouble("a client cannot be served"));
            }
        }
        Ok(())
    }

    /// Starts the faults that a start has on their way.
    fn break_things(&mut self, registry: &Registry, start: &Start, fitting: &Fitting) {
        for fault in &start.faults {
            let index = usize::from(fault.index);
            if fault.kind == FaultKind::WornCooling {
                if let Some(&gear) = fitting.coolers.get(index) {
                    self.plant.wear_out_cooling(gear);
                }
                continue;
            }
            let Some(&gear) = fitting.servers.get(index) else {
                continue;
            };
            match fault.kind {
                FaultKind::FailingSupply => self.plant.start_failing(gear, Component::Psu(0)),
                FaultKind::FailingFan => self.plant.start_failing(gear, Component::Fan),
                FaultKind::FailingDrive => {
                    self.plant.start_drive_failing(registry, gear);
                }
                FaultKind::MemoryErrors => self.plant.give_errors(gear, MEMORY_ERRORS),
                FaultKind::FlappingCable => {
                    let link = self.plant.links().find_map(|(id, l)| {
                        let ends = [l.a, l.b];
                        ends.iter()
                            .any(|e| matches!(e, End::Net { gear: g, .. } if *g == gear))
                            .then_some(id)
                    });
                    if let Some(link) = link {
                        self.plant.break_cable(link, true, 0);
                    }
                }
                FaultKind::WornCooling => {}
            }
        }
    }
}
