//! Working a move out, confirming it, and carrying it on as time passes.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::geom::Tile;
use opendc_data::{Id, Registry};

use super::{
    AreaMove, LABOR_A_PIECE, LABOR_A_UNIT, MAX_MOVES, MOST_DAYS_AHEAD, MoveRequest, MoveStep,
    NEWS_UPSET, NOTICE_DAYS, Shift, notice_relief,
};
use crate::blueprint::{Blueprint, BlueprintCable, BlueprintTile, BlueprintWall, LeftOut, Piece};
use crate::campus::TraySlot;
use crate::command::valid_name;
use crate::plant::{End, Link, LinkSpec, Place, Placement};
use crate::server::{Goods, Line};
use crate::{Command, CommandError as E, GameState, Money};

/// How often, in game minutes, moves are looked at.
const LOOK_EVERY: u64 = 10;

/// A cable that crosses the edge of what is moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveEdge {
    /// Its number.
    pub link: u32,
    /// The end that stays behind, as it is now.
    pub outer: End,
    /// What it could lead to afterwards, with the metres of cable that takes.
    pub options: Vec<(End, u16)>,
    pub suggested: Option<End>,
    pub chosen: Option<End>,
}

/// What a move comes to.
#[derive(Clone, Debug, Default)]
pub struct MoveLook {
    /// What is moved, in order, with where it goes.
    pub steps: Vec<MoveStep>,
    /// What stays where it is, and why.
    pub stays: Vec<(u32, E)>,
    /// Structure that cannot be built, and why.
    pub unbuilt: Vec<(Piece, E)>,
    pub edges: Vec<MoveEdge>,
    /// Cables that would not be run again, and why.
    pub lost: Vec<(LinkSpec, E)>,
    /// What it costs: structure, cables and the work.
    pub cost: Money,
    pub labor: Money,
    /// What has to be ordered.
    pub orders: Vec<Line>,
    /// The clients it takes down for a while.
    pub affected: BTreeSet<u32>,
    /// Whether it takes down clients who have to be told ahead.
    pub needs_notice: bool,
    /// How much less clients would mind, as asked, in percent.
    pub relief: u8,
    /// Why it cannot be confirmed.
    pub error: Option<E>,
}

/// A move worked out: the record to keep, and the commands that start it.
struct Worked {
    look: MoveLook,
    record: AreaMove,
    /// The commands that build the new place.
    building: Vec<Command>,
}

fn joins(link: &Link, spec: &LinkSpec) -> bool {
    ((link.a, link.b) == (spec.a, spec.b) || (link.a, link.b) == (spec.b, spec.a))
        && link.cable == spec.cable
}

fn spec_of(link: &Link) -> LinkSpec {
    LinkSpec {
        a: link.a,
        b: link.b,
        cable: link.cable.clone(),
        modules: link.modules.clone(),
        breaker: link.breaker.clone(),
        via: Vec::new(),
    }
}

impl GameState {
    /// A piece of equipment and what is mounted in it.
    fn with_mounted(&self, gear: u32) -> impl Iterator<Item = u32> {
        std::iter::once(gear).chain(self.plant.mounted(gear).map(|(id, _)| id))
    }

    /// The pieces a move moves that something is on, if on any of them.
    fn piece_of(&self, pieces: &[u32], gear: u32) -> Option<u32> {
        if pieces.contains(&gear) {
            return Some(gear);
        }
        match self.plant.item(gear)?.place {
            Place::Rack { rack, .. } | Place::Side { rack, .. } => {
                pieces.contains(&rack).then_some(rack)
            }
            _ => None,
        }
    }

    /// Whether the client's service is there to be had at the moment.
    fn serving(&self, registry: &Registry) -> BTreeSet<u32> {
        let network = self.network(registry);
        self.business
            .clients()
            .filter(|c| {
                if c.spans.is_empty() {
                    c.host.is_some_and(|h| network.online.contains_key(&h))
                } else {
                    let mut gear = self.plant.client_gear(c.number).peekable();
                    gear.peek().is_some() && gear.all(|(id, _)| network.online.contains_key(&id))
                }
            })
            .map(|c| c.number)
            .collect()
    }

    /// The clients who lose their service while these pieces are unplugged,
    /// and whether any of them have equipment of their own in them.
    fn taken_down(&self, registry: &Registry, pieces: &[u32]) -> (BTreeSet<u32>, bool) {
        let moved: BTreeSet<u32> = pieces.iter().flat_map(|&p| self.with_mounted(p)).collect();
        let before = self.serving(registry);
        let mut unplugged = self.clone();
        let links: Vec<u32> = unplugged
            .plant
            .links()
            .filter(|(_, l)| {
                [l.a, l.b]
                    .iter()
                    .any(|e| e.gear().is_some_and(|g| moved.contains(&g)))
            })
            .map(|(id, _)| id)
            .collect();
        for link in links {
            unplugged.plant.unplug(link);
        }
        let after = unplugged.serving(registry);
        let mut down: BTreeSet<u32> = before.difference(&after).copied().collect();
        let mut theirs = false;
        for client in self.business.clients() {
            let lodged = client.spans.iter().any(|s| moved.contains(&s.rack));
            let hosted = [client.host, client.backup.map(|b| b.0)]
                .into_iter()
                .flatten()
                .any(|g| moved.contains(&g));
            if lodged {
                theirs = true;
            }
            if lodged || hosted {
                down.insert(client.number);
            }
        }
        (down, theirs)
    }

    /// Whether the structure a move waits for is finished.
    fn is_finished(&self, piece: Piece) -> bool {
        match piece {
            Piece::Floor(tile) => self.campus.floor(tile).is_none_or(|f| f.todo == 0),
            Piece::Wall(edge) => self.campus.wall(edge).is_none_or(|w| w.todo == 0),
            Piece::Tray(slot) => self.campus.tray(slot).is_none_or(|t| t.todo == 0),
            Piece::Shelf(tile) => self.campus.shelf(tile).is_none_or(|s| s.todo == 0),
        }
    }

    /// Runs whichever of a move's cables are not there and can be, once what
    /// they are on has had its turn.
    fn connect_wanted(&mut self, registry: &Registry, record: &AreaMove) {
        let pieces: Vec<u32> = record.steps.iter().map(|s| s.gear).collect();
        for spec in &record.wanted {
            // There already, or a port it needs has something else in it.
            let taken = [spec.a, spec.b]
                .iter()
                .any(|&end| self.plant.link_at(end).is_some());
            if taken {
                continue;
            }
            // A cable into the area waits for its end in the area to arrive.
            // One between two of the pieces can be run once either has.
            let ends: Vec<bool> = [spec.a, spec.b]
                .into_iter()
                .filter_map(|e| self.piece_of(&pieces, e.gear()?))
                .map(|p| record.steps.iter().any(|s| s.gear == p && s.done))
                .collect();
            if ends.is_empty() || !ends.contains(&true) {
                continue;
            }
            let command = Command::Connect {
                links: vec![spec.clone()],
            };
            // What cannot be run yet is tried again at the next step.
            let _ = self.carry(registry, &command);
        }
    }

    /// Moves one piece: takes out the cables that are to lead elsewhere, puts
    /// the piece in its new place with what cables can follow, and runs the
    /// others.
    fn perform_step(
        &mut self,
        registry: &Registry,
        record: &mut AreaMove,
        index: usize,
    ) -> Result<(), E> {
        let step = *record.steps.get(index).ok_or(E::NothingToDo)?;
        let here: BTreeSet<u32> = self.with_mounted(step.gear).collect();
        let old: Vec<u32> = record
            .replaced
            .iter()
            .copied()
            .filter(|&l| {
                self.plant.link(l).is_some_and(|l| {
                    [l.a, l.b]
                        .iter()
                        .any(|e| e.gear().is_some_and(|g| here.contains(&g)))
                })
            })
            .collect();
        let there = self.plant.item(step.gear).ok_or(E::NoSuchGear)?.place;
        let mut after = self.clone();
        if !old.is_empty() {
            after.plant.disconnect(&old)?;
        }
        if there != step.to {
            let placement = Placement {
                gear: step.gear,
                place: step.to,
            };
            let when = (after.date(), after.tick());
            let (cost, _) =
                after
                    .plant
                    .relocate(registry, &after.campus, &mut after.shop, when, placement)?;
            after.company.cash = after.company.cash.minus(cost);
            after.business.check_tickets(&after.plant);
        }
        for link in &old {
            record.replaced.remove(link);
        }
        if record.offered.remove(&step.gear) {
            after.business.set_offered(step.gear, true);
        }
        record.steps[index].done = true;
        after.connect_wanted(registry, record);
        *self = after;
        Ok(())
    }

    /// Whether the technician is through with a piece that has been moved.
    fn step_is_through(&self, gear: u32) -> bool {
        let Some(item) = self.plant.item(gear) else {
            return true;
        };
        let here: BTreeSet<u32> = self.with_mounted(gear).collect();
        item.installed
            && self.plant.links().all(|(_, l)| {
                l.installed
                    || ![l.a, l.b]
                        .iter()
                        .any(|e| e.gear().is_some_and(|g| here.contains(&g)))
            })
    }

    /// On a copy that is only for working things out: delivers everything on
    /// order and finishes all the work. Returns what was ordered since `had`.
    fn hurry(&mut self, registry: &Registry, had: &BTreeSet<u32>) -> Vec<Line> {
        let mut ordered = Vec::new();
        for order in self.shop.take_orders_but(had) {
            ordered.extend(order.lines.iter().cloned());
            self.plant.receive(registry, &mut self.rng, &order);
        }
        self.plant.claim();
        self.campus.finish_all();
        self.plant.finish_all();
        ordered
    }

    /// The structure of an area, where a move would build it, as a blueprint
    /// measured from the site's own corner.
    fn moved_structure(&self, request: &MoveRequest, shift: &Shift) -> Blueprint {
        let tiles: BTreeSet<Tile> = request.tiles.iter().copied().collect();
        let mut structure = Blueprint::default();
        let piece = |tile: Tile, kind: &Id| {
            let (x, y) = shift.tile(tile);
            BlueprintTile {
                x,
                y,
                kind: kind.clone(),
                along_y: false,
            }
        };
        for &tile in &tiles {
            if request.parts.floor
                && let Some(floor) = self.campus.floor(tile)
            {
                structure.floors.push(piece(tile, &floor.kind));
            }
            if request.parts.shelves
                && let Some(shelf) = self.campus.shelf(tile)
            {
                // A turned move swaps the two ways it can run.
                structure.shelves.push(BlueprintTile {
                    along_y: shelf.along_y != (shift.turns % 2 == 1),
                    ..piece(tile, &shelf.kind)
                });
            }
        }
        if request.parts.trays {
            for (slot, tray) in self.campus.trays() {
                if tiles.contains(&slot.tile) {
                    structure.trays.push(piece(slot.tile, &tray.kind));
                }
            }
        }
        if request.parts.walls {
            for (edge, wall) in self.campus.walls() {
                if edge.tiles().iter().any(|t| tiles.contains(t)) {
                    let edge = shift.edge(edge);
                    structure.walls.push(BlueprintWall {
                        x: edge.x,
                        y: edge.y,
                        axis: edge.axis,
                        kind: wall.kind.clone(),
                    });
                }
            }
        }
        structure
    }

    /// The old structure that is to go once a move is over: what was taken
    /// along, except where the new place has the same.
    fn old_structure(&self, request: &MoveRequest, structure: &Blueprint) -> Vec<Piece> {
        let tiles: BTreeSet<Tile> = request.tiles.iter().copied().collect();
        let mut old = Vec::new();
        // Trays and shelving stand on floors, so go first.
        if request.parts.trays {
            for (slot, _) in self.campus.trays() {
                let kept = structure.trays.iter().any(|t| (t.x, t.y) == slot.tile);
                if tiles.contains(&slot.tile) && !kept {
                    old.push(Piece::Tray(slot));
                }
            }
        }
        if request.parts.shelves {
            for (tile, _) in self.campus.shelves() {
                let kept = structure.shelves.iter().any(|t| (t.x, t.y) == tile);
                if tiles.contains(&tile) && !kept {
                    old.push(Piece::Shelf(tile));
                }
            }
        }
        if request.parts.walls {
            for (edge, _) in self.campus.walls() {
                let kept = structure
                    .walls
                    .iter()
                    .any(|w| (w.x, w.y, w.axis) == (edge.x, edge.y, edge.axis));
                // A wall that still closes off floor that stays is left.
                let shared = edge
                    .tiles()
                    .iter()
                    .any(|t| !tiles.contains(t) && self.campus.floor(*t).is_some());
                if edge.tiles().iter().any(|t| tiles.contains(t)) && !kept && !shared {
                    old.push(Piece::Wall(edge));
                }
            }
        }
        if request.parts.floor {
            for &tile in &tiles {
                let kept = structure.floors.iter().any(|t| (t.x, t.y) == tile);
                if self.campus.floor(tile).is_some() && !kept {
                    old.push(Piece::Floor(tile));
                }
            }
        }
        old
    }

    /// Takes away old structure, as far as it can be.
    fn remove_old(&mut self, registry: &Registry, pieces: &[Piece]) {
        for &piece in pieces {
            let command = match piece {
                Piece::Floor((x, y)) => Command::RemoveFloor {
                    area: opendc_data::geom::Rect::new(x, y, 1, 1),
                },
                Piece::Wall(edge) => Command::RemoveWalls { edges: vec![edge] },
                Piece::Tray(slot) => Command::RemoveTrays {
                    tiles: vec![slot.tile],
                    mount: slot.mount,
                    carries: slot.carries,
                },
                Piece::Shelf(tile) => Command::RemoveShelving { tiles: vec![tile] },
            };
            // What is still needed stays.
            let _ = self.carry(registry, &command);
        }
    }

    fn work_move(&self, registry: &Registry, request: &MoveRequest) -> Result<Worked, E> {
        if !valid_name(&request.name) {
            return Err(E::InvalidName);
        }
        let shift = Shift::new(request).ok_or(E::NothingToDo)?;
        let map = |t: Tile| self.campus.contains(t);
        if !request.tiles.iter().all(|&t| map(t)) {
            return Err(E::OutsideSite);
        }
        if request.days_ahead(self.tick()) > MOST_DAYS_AHEAD {
            return Err(E::MoveTooFarOff);
        }
        let tiles: BTreeSet<Tile> = request.tiles.iter().copied().collect();
        let captured = self
            .capture_area_with(&tiles, request.parts)
            .ok_or(E::NothingToDo)?;
        // Panels and backup power first, as the racks lean on them, then
        // racks with switches, then the rest.
        let mut suggested: Vec<u32> = captured.fixtures.clone();
        let mut racks = captured.racks.clone();
        racks.sort_by_key(|&r| !self.plant.mounted(r).any(|(_, g)| g.kind.is_switch()));
        suggested.extend(racks);
        if suggested.is_empty() {
            return Err(E::NothingToDo);
        }
        let named: Vec<u32> = request
            .order
            .iter()
            .copied()
            .filter(|g| suggested.contains(g))
            .collect();
        let mut order = named.clone();
        order.extend(suggested.iter().copied().filter(|g| !named.contains(g)));
        order.dedup();
        let busy = order.iter().any(|&g| self.moves().any(|(_, m)| m.takes(g)));
        if busy {
            return Err(E::AlreadyMoving);
        }

        let mut look = MoveLook::default();
        // A copy on which everything is paid for and done at once.
        let mut sim = self.clone();
        sim.company.unlimited = true;
        let had: BTreeSet<u32> = sim.shop.orders().iter().map(|o| o.number).collect();
        let cash = sim.company.cash;

        let structure = self.moved_structure(request, &shift);
        let (building, unbuilt) = sim.build_structure(registry, &structure);
        look.unbuilt = unbuilt
            .into_iter()
            .filter_map(|(what, why)| match what {
                LeftOut::Piece(piece) => Some((piece, why.unwrap_or(E::NothingToDo))),
                _ => None,
            })
            .collect();
        sim.hurry(registry, &had);

        // What can go: the new spot has to be free now, and not that of
        // something that has yet to leave it.
        let mut steps = Vec::new();
        let mut taken: BTreeSet<Tile> = BTreeSet::new();
        for &gear in &order {
            let from = self.plant.item(gear).ok_or(E::NoSuchGear)?.place;
            let to = shift.place(from);
            let onto = match (from, to) {
                (Place::Wall { .. }, _) => None,
                (_, Place::Floor { tile, .. } | Place::Yard { tile, .. }) => Some(tile),
                _ => None,
            };
            let in_the_way = onto.is_some_and(|tile| {
                order.iter().any(|&other| {
                    other != gear
                        && matches!(
                            self.plant.item(other).map(|g| g.place),
                            Some(Place::Floor { tile: t, .. } | Place::Yard { tile: t, .. })
                                if t == tile
                        )
                })
            });
            if from == to {
                look.stays.push((gear, E::NothingToDo));
                continue;
            }
            if in_the_way || onto.is_some_and(|t| !taken.insert(t)) {
                look.stays.push((gear, E::EquipmentThere));
                continue;
            }
            let placement = Placement { gear, place: to };
            let theirs = onto.is_some_and(|t| !self.campus.may_build(t));
            let check = if theirs {
                Err(E::NotYourLand)
            } else {
                sim.plant.check_move(registry, &sim.campus, placement)
            };
            match check {
                Ok(()) => steps.push(MoveStep {
                    gear,
                    to,
                    done: false,
                }),
                Err(error) => look.stays.push((gear, error)),
            }
        }
        if steps.is_empty() {
            let why = look.stays.first().map_or(E::NothingToDo, |s| s.1);
            return Err(why);
        }
        let pieces: Vec<u32> = steps.iter().map(|s| s.gear).collect();

        // Every cable on what moves, but for those within one rack.
        let within = |l: &Link| {
            let ends = [l.a, l.b].map(|e| e.gear().and_then(|g| self.piece_of(&pieces, g)));
            ends[0].is_some() && ends[0] == ends[1] && l.mount.is_none()
        };
        let touching: Vec<(u32, Link)> = self
            .plant
            .links()
            .filter(|(_, l)| {
                !within(l)
                    && [l.a, l.b].iter().any(|e| {
                        e.gear()
                            .is_some_and(|g| self.piece_of(&pieces, g).is_some())
                    })
            })
            .map(|(id, l)| (id, l.clone()))
            .collect();
        let (wanted, replaced) = self.cables_after(
            registry, request, &sim, &steps, &pieces, &touching, &mut look,
        );

        let (affected, theirs) = self.taken_down(registry, &pieces);
        let days = request.days_ahead(self.tick());
        look.relief = if request.tell { notice_relief(days) } else { 0 };
        look.needs_notice = theirs;
        look.affected = affected.clone();
        let removing = if request.remove_old {
            self.old_structure(request, &structure)
        } else {
            Vec::new()
        };
        let record = AreaMove {
            name: request.name.clone(),
            start: request.start,
            relief: look.relief,
            told: request.tell,
            affected,
            steps: steps.clone(),
            going: None,
            wanted,
            replaced,
            building: structure_pieces(registry, &structure),
            removing,
            offered: BTreeSet::new(),
            waiting: None,
        };

        // Doing all of it on a fresh copy shows what has to be bought.
        let mut trial = self.clone();
        trial.company.unlimited = true;
        for command in &building {
            trial.carry(registry, command)?;
        }
        trial.hurry(registry, &had);
        let mut rehearsal = record.clone();
        for index in 0..rehearsal.steps.len() {
            trial.perform_step(registry, &mut rehearsal, index)?;
            look.orders.extend(trial.hurry(registry, &had));
        }
        for spec in &record.wanted {
            let there = trial
                .plant
                .link_at(spec.b)
                .is_some_and(|(_, l)| joins(l, spec));
            if !there && !look.lost.iter().any(|(l, _)| l == spec) {
                let why = trial
                    .plant
                    .draft(registry, &trial.campus, spec)
                    .err()
                    .unwrap_or(E::NoSuchPort);
                look.lost.push((spec.clone(), why));
            }
        }
        look.labor = steps.iter().fold(Money::ZERO, |sum, step| {
            let units = i64::try_from(self.plant.mounted(step.gear).count()).unwrap_or(0);
            let each = Money::from_cents(LABOR_A_UNIT.cents() * units);
            sum.plus(LABOR_A_PIECE).plus(each)
        });
        // Removing the old gives money back, which is not counted on.
        look.cost = cash.minus(trial.company.cash).plus(look.labor);
        look.steps = steps;
        if theirs && (!request.tell || days < NOTICE_DAYS.0) {
            look.error = Some(E::NeedsNotice);
        } else if !self.can_afford(look.cost) {
            look.error = Some(E::NotEnoughCash);
        } else if self.moves().count() >= MAX_MOVES {
            look.error = Some(E::TooMuchAtOnce);
        }
        Ok(Worked {
            look,
            record,
            building,
        })
    }

    /// The cables there are to be after a move: those among what moves as they
    /// are, and those that cross its edge as chosen from what the new place
    /// offers. Also which of today's cables are to go.
    #[allow(clippy::too_many_arguments)]
    fn cables_after(
        &self,
        registry: &Registry,
        request: &MoveRequest,
        sim: &GameState,
        steps: &[MoveStep],
        pieces: &[u32],
        touching: &[(u32, Link)],
        look: &mut MoveLook,
    ) -> (Vec<LinkSpec>, BTreeSet<u32>) {
        // The copy with everything moved and nothing yet plugged in.
        let mut moved = sim.clone();
        for (link, _) in touching {
            moved.plant.unplug(*link);
        }
        for step in steps {
            moved.plant.put(step.gear, step.to);
        }
        let had: BTreeSet<u32> = moved.shop.orders().iter().map(|o| o.number).collect();
        let on_piece = |end: End| {
            end.gear()
                .is_some_and(|g| self.piece_of(pieces, g).is_some())
        };
        let mut wanted = Vec::new();
        let mut replaced = BTreeSet::new();
        let (inside, crossing): (Vec<_>, Vec<_>) = touching
            .iter()
            .partition(|(_, l)| on_piece(l.a) && on_piece(l.b));
        for (_, link) in inside {
            let spec = spec_of(link);
            let command = Command::Connect {
                links: vec![spec.clone()],
            };
            if let Err(error) = moved.carry(registry, &command) {
                look.lost.push((spec.clone(), error));
            }
            moved.hurry(registry, &had);
            wanted.push(spec);
        }
        let ours: BTreeSet<u32> = pieces.iter().flat_map(|&p| self.with_mounted(p)).collect();
        for &(number, ref link) in crossing {
            let (inner, outer) = if on_piece(link.a) {
                (link.a, link.b)
            } else {
                (link.b, link.a)
            };
            let cable = BlueprintCable {
                a: crate::blueprint::BlueprintEnd::Uplink,
                b: crate::blueprint::BlueprintEnd::Uplink,
                cable: link.cable.clone(),
                modules: link.modules.clone(),
                breaker: link.breaker.clone(),
                group: None,
            };
            let same = spec_of(link);
            // Something that another device can stand in for is matched as a
            // blueprint would match it. Anything else keeps the same end.
            let mut options: Vec<(LinkSpec, u16)> = match self.end_elsewhere(outer) {
                Some(like) => {
                    moved
                        .outside_options(registry, &cable, &like, &[inner], &ours)
                        .0
                }
                None => Vec::new(),
            };
            // Why the cable could not simply be run as it was.
            let mut why = E::NoSuchPort;
            if options.is_empty() {
                match moved.plant.draft(registry, &moved.campus, &same) {
                    Ok(drawn) => options.push((same.clone(), drawn.length_m)),
                    Err(error) => why = error,
                }
            }
            let far = |spec: &LinkSpec| if spec.a == inner { spec.b } else { spec.a };
            let suggested = options.first().map(|(s, _)| far(s));
            let chosen = match request.edges.get(&number) {
                None => options.first(),
                Some(None) => None,
                Some(&Some(end)) => options
                    .iter()
                    .find(|(s, _)| crate::blueprint::same_device(far(s), end)),
            };
            look.edges.push(MoveEdge {
                link: number,
                outer,
                options: options.iter().map(|(s, m)| (far(s), *m)).collect(),
                suggested,
                chosen: chosen.map(|(s, _)| far(s)),
            });
            match chosen {
                Some((spec, _)) => {
                    let command = Command::Connect {
                        links: vec![spec.clone()],
                    };
                    if let Err(error) = moved.carry(registry, &command) {
                        look.lost.push((spec.clone(), error));
                    }
                    moved.hurry(registry, &had);
                    let kept = (far(spec) == outer).then(|| same.clone());
                    // A cable that goes where it went is run again by the move
                    // itself.
                    if kept.is_none() {
                        replaced.insert(number);
                    }
                    wanted.push(kept.unwrap_or_else(|| spec.clone()));
                }
                None => {
                    if !matches!(request.edges.get(&number), Some(None)) {
                        look.lost.push((same, why));
                    }
                    replaced.insert(number);
                }
            }
        }
        (wanted, replaced)
    }

    /// What a move would come to, without doing anything.
    pub fn look_at_move(&self, registry: &Registry, request: &MoveRequest) -> MoveLook {
        match self.work_move(registry, request) {
            Ok(worked) => worked.look,
            Err(error) => MoveLook {
                error: Some(error),
                ..MoveLook::default()
            },
        }
    }

    /// The game once a move has been confirmed. The new place is ordered
    /// built, the cables are ordered, and the work is charged.
    pub(crate) fn confirm_move(
        &self,
        registry: &Registry,
        request: &MoveRequest,
    ) -> Result<GameState, E> {
        let mut worked = self.work_move(registry, request)?;
        if let Some(error) = worked.look.error {
            return Err(error);
        }
        let mut state = self.clone();
        for command in &worked.building {
            state.carry(registry, command)?;
        }
        state.order_lines(registry, &worked.look.orders)?;
        state.company.cash = state.company.cash.minus(worked.look.labor);
        state.business.record_upkeep(worked.look.labor);
        if worked.record.told {
            for &client in &worked.record.affected {
                state.business.upset_client(client, NEWS_UPSET);
            }
        }
        // No one new is to move into a rack that is about to be unplugged.
        for step in &worked.record.steps {
            if state.business.set_offered(step.gear, false) {
                worked.record.offered.insert(step.gear);
            }
        }
        state.moves.last += 1;
        state.moves.moves.insert(state.moves.last, worked.record);
        Ok(state)
    }

    /// Orders the cables and modules among some lines, as spares.
    fn order_lines(&mut self, registry: &Registry, lines: &[Line]) -> Result<(), E> {
        let mut counts: BTreeMap<(Id, u16), u32> = BTreeMap::new();
        for line in lines {
            if let Goods::Part { part, length_m } = &line.goods {
                *counts.entry((part.clone(), *length_m)).or_default() += u32::from(line.count);
            }
        }
        for ((part, length_m), mut count) in counts {
            while count > 0 {
                let taken = u16::try_from(count)
                    .unwrap_or(u16::MAX)
                    .min(crate::server::MAX_PART_COUNT);
                self.carry(
                    registry,
                    &Command::OrderParts {
                        part: part.clone(),
                        length_m,
                        count: taken,
                    },
                )?;
                count -= u32::from(taken);
            }
        }
        Ok(())
    }

    pub fn moves(&self) -> impl Iterator<Item = (u32, &AreaMove)> {
        self.moves.moves.iter().map(|(&id, m)| (id, m))
    }

    /// Calls off what has not been moved yet. What has been moved stays where
    /// it is now.
    pub(crate) fn cancel_move(&mut self, id: u32) -> Result<(), E> {
        let record = self.moves.moves.remove(&id).ok_or(E::UnknownMove)?;
        self.end_excuses(&record);
        for &rack in &record.offered {
            if self.plant.item(rack).is_some() {
                self.business.set_offered(rack, true);
            }
        }
        Ok(())
    }

    fn end_excuses(&mut self, record: &AreaMove) {
        for &client in &record.affected {
            let still = self
                .moves
                .moves
                .values()
                .any(|m| m.going.is_some() && m.affected.contains(&client));
            if !still {
                self.business.end_excuse(client);
            }
        }
    }

    /// Takes the next step of a move if its time has come, and the new place
    /// and the cables are ready.
    fn go_on(&mut self, registry: &Registry, id: u32) {
        let Some(mut record) = self.moves.moves.remove(&id) else {
            return;
        };
        if let Some(index) = record.going {
            let through = record
                .steps
                .get(index)
                .is_none_or(|s| self.step_is_through(s.gear));
            if through {
                record.going = None;
                self.connect_wanted(registry, &record);
                // What goes wrong from now on is not the move's doing.
                self.end_excuses(&record);
            }
        }
        let ready = record.going.is_none()
            && self.tick() >= record.start
            && record.building.iter().all(|&p| self.is_finished(p));
        if ready {
            match record.steps.iter().position(|s| !s.done) {
                Some(index) => self.begin_step(registry, &mut record, index),
                None => {
                    self.connect_wanted(registry, &record);
                    self.remove_old(registry, &record.removing);
                    return;
                }
            }
        }
        self.moves.moves.insert(id, record);
    }

    fn begin_step(&mut self, registry: &Registry, record: &mut AreaMove, index: usize) {
        // Gone, or moved there by hand.
        let step = record.steps[index];
        if self
            .plant
            .item(step.gear)
            .is_none_or(|g| g.place == Place::Store)
        {
            record.steps[index].done = true;
            return;
        }
        let had: BTreeSet<u32> = self.shop.orders().iter().map(|o| o.number).collect();
        let mut trial = self.clone();
        trial.company.unlimited = true;
        let mut rehearsal = record.clone();
        if let Err(error) = trial.perform_step(registry, &mut rehearsal, index) {
            record.waiting = Some(error);
            return;
        }
        // Nothing is unplugged until all its cables are in hand.
        let short: Vec<Line> = trial
            .shop
            .orders()
            .iter()
            .filter(|o| !had.contains(&o.number))
            .flat_map(|o| o.lines.clone())
            .collect();
        if !short.is_empty() {
            let coming: Vec<Goods> = self
                .shop
                .orders()
                .iter()
                .flat_map(|o| o.lines.iter().map(|l| l.goods.clone()))
                .collect();
            let missing: Vec<Line> = short
                .into_iter()
                .filter(|l| !coming.contains(&l.goods))
                .collect();
            record.waiting = match self.order_lines(registry, &missing) {
                Ok(()) => Some(E::WaitingForParts),
                Err(error) => Some(error),
            };
            return;
        }
        if let Err(error) = self.perform_step(registry, record, index) {
            record.waiting = Some(error);
            return;
        }
        record.waiting = None;
        record.going = Some(index);
        for &client in &record.affected {
            self.business.excuse_client(client, record.relief);
        }
    }

    pub(crate) fn step_moves(&mut self, registry: &Registry) {
        if self.moves.moves.is_empty() || !self.tick().is_multiple_of(LOOK_EVERY) {
            return;
        }
        let ids: Vec<u32> = self.moves.moves.keys().copied().collect();
        for id in ids {
            self.go_on(registry, id);
        }
    }
}

/// The pieces of a structure measured from the site's corner.
fn structure_pieces(registry: &Registry, structure: &Blueprint) -> Vec<Piece> {
    let floors = structure.floors.iter().map(|t| Piece::Floor((t.x, t.y)));
    let shelves = structure.shelves.iter().map(|t| Piece::Shelf((t.x, t.y)));
    let walls = structure
        .walls
        .iter()
        .map(|w| Piece::Wall(crate::blueprint::wall_edge(w, (0, 0))));
    let trays = structure.trays.iter().filter_map(|t| {
        let spec = &registry.tray.get(&t.kind)?.spec;
        Some(Piece::Tray(TraySlot {
            tile: (t.x, t.y),
            mount: spec.mount,
            carries: spec.carries,
        }))
    });
    floors.chain(walls).chain(trays).chain(shelves).collect()
}
