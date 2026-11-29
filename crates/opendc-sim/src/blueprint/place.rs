//! Putting a blueprint down. It is drawn into a plan with ordinary commands,
//! on the copy of the game that shows the plan, and carried out from there.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::{Id, Registry};

use super::{
    Blueprint, BlueprintCable, BlueprintEnd, BlueprintPlacement, BlueprintTarget, PartTrouble,
    PoolChoice, Socket, Spot, Troubled,
};
use crate::planning::{PlanReview, PlannedWorld};
use crate::plant::{End, Kind, LinkSpec, Place, Placement, device_inlets, device_ports};
use crate::server::Goods;
use crate::{Command, CommandError as E, GameState};

/// Something in a blueprint that cannot be put down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    Rack {
        rack: usize,
    },
    Unit {
        rack: usize,
        spot: Spot,
    },
    /// By its place in the blueprint's cables.
    Cable {
        cable: usize,
    },
}

/// What a cable that leaves the racks could lead to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideCable {
    /// Its place among the cables that leave.
    pub number: u16,
    /// Its place in the blueprint's cables.
    pub cable: usize,
    /// One for each switch, internet line or panel that it could reach, with
    /// the metres of cable that would take, nearest first.
    pub options: Vec<(End, u16)>,
    /// The one it is given if nothing is chosen.
    pub suggested: Option<End>,
    /// The one it is given as things were asked.
    pub chosen: Option<End>,
}

/// What putting a blueprint down comes to.
#[derive(Clone, Debug, Default)]
pub struct BlueprintPreview {
    pub troubles: Vec<Troubled>,
    pub left_out: Vec<(LeftOut, Option<E>)>,
    pub outside: Vec<OutsideCable>,
    /// The pools it names, with what would be done about each.
    pub pools: BTreeMap<String, PoolChoice>,
}

/// What came of drawing a blueprint, or would.
#[derive(Clone, Debug)]
pub struct BlueprintLook {
    pub preview: BlueprintPreview,
    /// What carrying it out would take. None if nothing could be drawn.
    pub review: Option<PlanReview>,
    /// The site with it done, for showing.
    pub world: Option<PlannedWorld>,
    /// The numbers its racks and what is in them have there.
    pub gear: Vec<u32>,
    /// Why nothing at all can be put down.
    pub error: Option<E>,
}

/// What came of drawing a blueprint.
#[derive(Clone, Debug, Default)]
pub(super) struct Drawn {
    pub(super) preview: BlueprintPreview,
    /// What each rack became, and each piece of equipment in them.
    pub(super) racks: Vec<Option<u32>>,
    pub(super) made: BTreeMap<(usize, Spot), u32>,
    /// The numbers given to the racks and what is in them.
    gear: Vec<u32>,
    /// The commands that did it.
    edits: Vec<Command>,
}

/// Whether two ends are on the same switch, internet line or panel.
fn same_device(a: End, b: End) -> bool {
    match (a, b) {
        (End::Net { gear: a, .. }, End::Net { gear: b, .. }) => a == b,
        (End::Uplink { hookup: a, .. }, End::Uplink { hookup: b, .. }) => a == b,
        (End::Breaker { panel: a, .. }, End::Breaker { panel: b, .. }) => a == b,
        _ => false,
    }
}

impl GameState {
    /// The pool that a name stands for here, unless told otherwise.
    fn pool_called(&self, name: &str) -> Option<u32> {
        self.business()
            .pools()
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.number)
    }

    /// What is to be done about each pool a blueprint names.
    pub(super) fn pool_choices(
        &self,
        placement: &BlueprintPlacement,
    ) -> BTreeMap<String, PoolChoice> {
        placement
            .blueprint
            .pools()
            .into_keys()
            .map(|name| {
                let choice = placement.pools.get(name).copied().unwrap_or_else(|| {
                    self.pool_called(name)
                        .map_or(PoolChoice::New, PoolChoice::Join)
                });
                (name.to_owned(), choice)
            })
            .collect()
    }

    /// Makes the pools that are to be new, and returns what each pool name
    /// then stands for.
    pub(super) fn make_pools(
        &mut self,
        registry: &Registry,
        placement: &BlueprintPlacement,
    ) -> BTreeMap<String, u32> {
        let mut pools = BTreeMap::new();
        let choices = self.pool_choices(placement);
        for (name, system) in placement.blueprint.pools() {
            match choices.get(name) {
                Some(&PoolChoice::Join(number)) => {
                    pools.insert(name.to_owned(), number);
                }
                Some(PoolChoice::New) => {
                    let command = Command::CreatePool {
                        name: name.to_owned(),
                        system: system.clone(),
                    };
                    // A system that no mod has leaves the servers unset.
                    if self.carry(registry, &command).is_ok()
                        && let Some(made) = self.business().pools().last()
                    {
                        pools.insert(name.to_owned(), made.number);
                    }
                }
                Some(PoolChoice::Leave) | None => {}
            }
        }
        pools
    }

    /// Draws a blueprint on a copy of the game that shows a plan.
    pub(super) fn draw_blueprint(
        &mut self,
        registry: &Registry,
        placement: &BlueprintPlacement,
        pools: &BTreeMap<String, u32>,
        unusable: &BTreeSet<Id>,
    ) -> Drawn {
        let blueprint = &placement.blueprint;
        let mut drawn = Drawn::default();
        // The number each rack and each piece of equipment gets.
        let mut racks: Vec<Option<u32>> = Vec::new();
        let mut made: BTreeMap<(usize, Spot), u32> = BTreeMap::new();
        let places = match placement.target {
            BlueprintTarget::Floor { tile, facing } => blueprint.footprint(tile, facing),
            BlueprintTarget::Fill { .. } => Vec::new(),
        };
        for (number, rack) in blueprint.racks.iter().enumerate() {
            let result = match placement.target {
                BlueprintTarget::Floor { .. } => {
                    let (tile, facing) = places[number];
                    if unusable.contains(&rack.part) {
                        Err(None)
                    } else {
                        let name = registry.name_of(&rack.part).unwrap_or_default().to_owned();
                        let goods = Goods::Part {
                            part: rack.part.clone(),
                            length_m: 0,
                        };
                        let place = Place::Floor { tile, facing };
                        self.draw_gear(registry, &name, &goods, place, &mut drawn.edits)
                            .map_err(Some)
                    }
                }
                BlueprintTarget::Fill { rack } => self.can_fill(registry, blueprint, rack),
            };
            match result {
                Ok(id) => {
                    racks.push(Some(id));
                    drawn.gear.push(id);
                }
                Err(error) => {
                    racks.push(None);
                    drawn
                        .preview
                        .left_out
                        .push((LeftOut::Rack { rack: number }, error));
                }
            }
        }

        for (number, rack) in blueprint.racks.iter().enumerate() {
            let Some(into) = racks[number] else {
                continue;
            };
            for unit in &rack.units {
                let place = match unit.spot {
                    Spot::Unit(at) => Place::Rack {
                        rack: into,
                        unit: at,
                    },
                    Spot::Side(slot) => Place::Side { rack: into, slot },
                };
                let out = LeftOut::Unit {
                    rack: number,
                    spot: unit.spot,
                };
                if unit.gear.parts().iter().any(|&p| unusable.contains(p)) {
                    drawn.preview.left_out.push((out, None));
                    continue;
                }
                let (name, goods) = match &unit.gear {
                    super::BlueprintGear::Server { name, design } => {
                        (name.clone(), Goods::Server(design.clone()))
                    }
                    super::BlueprintGear::Switch(part) | super::BlueprintGear::Pdu(part) => {
                        let name = registry.name_of(part).unwrap_or_default().to_owned();
                        let goods = Goods::Part {
                            part: part.clone(),
                            length_m: 0,
                        };
                        (name, goods)
                    }
                };
                match self.draw_gear(registry, &name, &goods, place, &mut drawn.edits) {
                    Ok(id) => {
                        made.insert((number, unit.spot), id);
                        drawn.gear.push(id);
                        let pool = unit.pool.as_ref().and_then(|p| pools.get(&p.name));
                        if let Some(&pool) = pool {
                            let command = Command::AssignServer {
                                gear: id,
                                pool: Some(pool),
                            };
                            if self.draw_exactly(registry, &command).is_ok() {
                                drawn.edits.push(command);
                            }
                        }
                    }
                    Err(error) => drawn.preview.left_out.push((out, Some(error))),
                }
            }
        }

        // Circuits first, then power cords, then the network. Those within the
        // racks come before those that leave, which can take what is left.
        let mut order: Vec<(usize, &BlueprintCable, Option<u16>)> = Vec::new();
        let mut leaving = 0u16;
        for (number, cable) in blueprint.cables.iter().enumerate() {
            let outside = cable.leaves().then(|| {
                leaving += 1;
                leaving - 1
            });
            order.push((number, cable, outside));
        }
        order.sort_by_key(|(_, c, outside)| {
            let sockets = [&c.a, &c.b].map(|end| match end {
                BlueprintEnd::Here { socket, .. } => Some(*socket),
                _ => None,
            });
            let kind = if sockets.contains(&Some(Socket::Input)) {
                0
            } else if sockets.iter().any(|s| matches!(s, Some(Socket::Inlet(_)))) {
                1
            } else {
                2
            };
            (outside.is_some(), kind)
        });
        for (number, cable, outside) in order {
            let result = if cable
                .modules
                .iter()
                .chain([&cable.cable])
                .chain(&cable.breaker)
                .any(|p| unusable.contains(p))
            {
                Err(None)
            } else {
                self.draw_cable(
                    registry,
                    placement,
                    &made,
                    (number, cable, outside),
                    &mut drawn,
                )
            };
            if let Err(error) = result {
                drawn
                    .preview
                    .left_out
                    .push((LeftOut::Cable { cable: number }, error));
            }
        }
        drawn.preview.outside.sort_by_key(|o| o.number);
        drawn.made.clone_from(&made);

        for (number, rack) in blueprint.racks.iter().enumerate() {
            if let Some(into) = racks[number].filter(|_| rack.rented) {
                let command = Command::SetColoRack {
                    rack: into,
                    on: true,
                };
                if self.draw_exactly(registry, &command).is_ok() {
                    drawn.edits.push(command);
                }
            }
        }
        drawn.racks = racks;
        drawn
    }

    /// Whether a blueprint can go into a rack that is there.
    fn can_fill(
        &self,
        registry: &Registry,
        blueprint: &Blueprint,
        rack: u32,
    ) -> Result<u32, Option<E>> {
        let gear = self.plant().item(rack).ok_or(Some(E::NoSuchGear))?;
        let (Kind::Rack(part), Place::Floor { .. }) = (&gear.kind, gear.place) else {
            return Err(Some(E::NeedsRack));
        };
        if blueprint.racks.len() != 1 {
            return Err(Some(E::NeedsRack));
        }
        if self.plant().mounted(rack).next().is_some() {
            return Err(Some(E::RackNotEmpty));
        }
        let holds = registry.rack.get(part).ok_or(Some(E::UnknownItem))?;
        let sides = blueprint.racks[0]
            .units
            .iter()
            .all(|u| !matches!(u.spot, Spot::Side(s) if s >= holds.spec.item.side_slots));
        if blueprint.height_needed(registry, 0) > u16::from(holds.spec.item.units) || !sides {
            return Err(Some(E::NoSlot));
        }
        Ok(rack)
    }

    /// Gets one piece of equipment and puts it in its place.
    fn draw_gear(
        &mut self,
        registry: &Registry,
        name: &str,
        goods: &Goods,
        place: Place,
        edits: &mut Vec<Command>,
    ) -> Result<u32, E> {
        let before: BTreeSet<u32> = self.plant().gear().map(|(id, _)| id).collect();
        let order = match goods {
            Goods::Server(design) => Command::OrderServers {
                name: name.to_owned(),
                design: (**design).clone(),
                count: 1,
            },
            Goods::Part { part, .. } => Command::OrderParts {
                part: part.clone(),
                length_m: 0,
                count: 1,
            },
            Goods::Client(_) => return Err(E::ClientEquipment),
        };
        // The copy is only kept if the thing can be put where it is to go.
        let mut game = self.clone();
        game.draw_exactly(registry, &order)?;
        let id = game
            .plant()
            .gear()
            .map(|(id, _)| id)
            .find(|id| !before.contains(id))
            .ok_or(E::UnknownItem)?;
        let install = Command::Install {
            items: vec![Placement { gear: id, place }],
        };
        game.draw_exactly(registry, &install)?;
        *self = game;
        edits.push(install);
        Ok(id)
    }

    /// The ports of a piece of equipment that could stand for one a blueprint
    /// names, the one named first.
    fn ports_like(&self, registry: &Registry, gear: u32, socket: Socket) -> Vec<End> {
        let Some(item) = self.plant().item(gear) else {
            return Vec::new();
        };
        let (named, count) = match socket {
            Socket::Net(port) => (port, device_ports(registry, &item.kind).len()),
            Socket::Inlet(inlet) => (inlet.into(), device_inlets(registry, &item.kind).len()),
            Socket::Outlet(outlet) => {
                let outlets = item.kind.part().map_or(0, |part| {
                    crate::plant::device_outlets(registry, self.plant().region(), part).len()
                });
                (outlet, outlets)
            }
            Socket::Input => return vec![End::Input { pdu: gear }],
        };
        let count = u16::try_from(count).unwrap_or(u16::MAX);
        let others = (0..count).filter(|&p| p != named);
        std::iter::once(named)
            .chain(others)
            .filter_map(|port| {
                let small = || u8::try_from(port).ok();
                let end = match socket {
                    Socket::Net(_) => End::Net { gear, port },
                    Socket::Inlet(_) => End::Inlet {
                        gear,
                        inlet: small()?,
                    },
                    Socket::Outlet(_) => End::Outlet {
                        pdu: gear,
                        outlet: port,
                    },
                    Socket::Input => return None,
                };
                Some(end)
            })
            .filter(|&end| self.plant().port_free(end))
            .collect()
    }

    /// The first of some pairs of ends that a cable can join, with the metres
    /// of it that would take.
    fn first_fit(
        &self,
        registry: &Registry,
        cable: &BlueprintCable,
        a: &[End],
        b: &[End],
    ) -> Result<(LinkSpec, u16), E> {
        let mut refusal = E::PortTaken;
        // The port named is tried with every other end before another is.
        for &a in a {
            for &b in b {
                let spec = LinkSpec {
                    a,
                    b,
                    cable: cable.cable.clone(),
                    modules: cable.modules.clone(),
                    breaker: cable.breaker.clone(),
                    via: Vec::new(),
                };
                match self.plant().draft(registry, self.campus(), &spec) {
                    Ok(link) => return Ok((spec, link.length_m)),
                    Err(error) => refusal = error,
                }
            }
        }
        Err(refusal)
    }

    /// What a cable that leaves the racks could lead to here: one end for each
    /// device it can be joined to, nearest first.
    fn outside_options(
        &self,
        registry: &Registry,
        cable: &BlueprintCable,
        outer: &BlueprintEnd,
        inner: &[End],
        ours: &BTreeSet<u32>,
    ) -> (Vec<(LinkSpec, u16)>, Option<E>) {
        // Each device with the ports of it to try.
        let mut devices: Vec<(bool, bool, Vec<End>)> = Vec::new();
        match outer {
            BlueprintEnd::Switch { part, port } => {
                for (gear, item) in self.plant().gear() {
                    if !matches!(item.kind, Kind::Switch(_)) || ours.contains(&gear) {
                        continue;
                    }
                    let alike = item.kind.part() == Some(part);
                    let ends = self.ports_like(registry, gear, Socket::Net(*port));
                    let same = ends.first() == Some(&End::Net { gear, port: *port });
                    devices.push((alike, same, ends));
                }
            }
            BlueprintEnd::Uplink => {
                for (hookup, _) in self.campus().hookups() {
                    let Some((count, _)) = self.campus().handoff(registry, hookup) else {
                        continue;
                    };
                    let ends = (0..count)
                        .map(|port| End::Uplink { hookup, port })
                        .filter(|&e| self.plant().port_free(e))
                        .collect();
                    devices.push((true, true, ends));
                }
            }
            BlueprintEnd::Panel { part } => {
                let poles = cable
                    .breaker
                    .as_ref()
                    .and_then(|b| registry.breaker.get(b))
                    .map_or(1, |b| b.spec.item.poles);
                for (panel, item) in self.plant().gear() {
                    if !matches!(item.kind, Kind::Panel(_)) {
                        continue;
                    }
                    if let Some(slot) = self.plant().balanced_slot(registry, panel, poles) {
                        let alike = item.kind.part() == Some(part);
                        devices.push((alike, true, vec![End::Breaker { panel, slot }]));
                    }
                }
            }
            BlueprintEnd::Here { .. } => {}
        }
        let mut refusal = None;
        let mut found: Vec<(bool, bool, u16, LinkSpec)> = Vec::new();
        for (alike, same, ends) in devices {
            match self.first_fit(registry, cable, &ends, inner) {
                Ok((spec, metres)) => found.push((alike, same, metres, spec)),
                Err(error) => refusal = Some(error),
            }
        }
        // The same kind of device is preferred, then the same port, then the
        // shortest run.
        found.sort_by_key(|(alike, same, metres, _)| (!alike, !same, *metres));
        let options = found.into_iter().map(|(.., m, spec)| (spec, m)).collect();
        (options, refusal)
    }

    fn draw_cable(
        &mut self,
        registry: &Registry,
        placement: &BlueprintPlacement,
        made: &BTreeMap<(usize, Spot), u32>,
        (number, cable, outside): (usize, &BlueprintCable, Option<u16>),
        drawn: &mut Drawn,
    ) -> Result<(), Option<E>> {
        let ends = |end: &BlueprintEnd| -> Option<Vec<End>> {
            let BlueprintEnd::Here { rack, spot, socket } = end else {
                return None;
            };
            let &gear = made.get(&(usize::from(*rack), *spot))?;
            Some(self.ports_like(registry, gear, *socket))
        };
        let spec = match outside {
            None => {
                // What either end is on may have been left out.
                let (a, b) = (ends(&cable.a).ok_or(None)?, ends(&cable.b).ok_or(None)?);
                self.first_fit(registry, cable, &a, &b).map_err(Some)?.0
            }
            Some(outside) => {
                let (inner, outer) = if cable.a.is_outside() {
                    (&cable.b, &cable.a)
                } else {
                    (&cable.a, &cable.b)
                };
                let inner = ends(inner).ok_or(None)?;
                let ours: BTreeSet<u32> = made.values().copied().collect();
                let (options, refusal) =
                    self.outside_options(registry, cable, outer, &inner, &ours);
                let suggested = options.first().map(|(spec, _)| outer_end(spec, &inner));
                let chosen = match placement.outside.get(&outside) {
                    None => options.first(),
                    Some(None) => None,
                    Some(&Some(wanted)) => options
                        .iter()
                        .find(|(spec, _)| same_device(outer_end(spec, &inner), wanted)),
                };
                drawn.preview.outside.push(OutsideCable {
                    number: outside,
                    cable: number,
                    options: options
                        .iter()
                        .map(|(spec, metres)| (outer_end(spec, &inner), *metres))
                        .collect(),
                    suggested,
                    chosen: chosen.map(|(spec, _)| outer_end(spec, &inner)),
                });
                match chosen {
                    Some((spec, _)) => spec.clone(),
                    // Left out because that was asked for.
                    None if placement.outside.get(&outside) == Some(&None) => return Ok(()),
                    None => return Err(Some(refusal.unwrap_or(E::NoSuchPort))),
                }
            }
        };
        let command = Command::Connect { links: vec![spec] };
        self.draw_exactly(registry, &command).map_err(Some)?;
        drawn.edits.push(command);
        Ok(())
    }

    /// The parts of a blueprint that are to be left out. A plan can hold what
    /// is only locked, so putting a blueprint down as a plan keeps those.
    pub(super) fn unusable_parts(troubles: &[Troubled], keep_locked: bool) -> BTreeSet<Id> {
        troubles
            .iter()
            .filter(|t| !(keep_locked && matches!(t.trouble, PartTrouble::Locked(_))))
            .map(|t| t.part.clone())
            .collect()
    }

    /// Draws a blueprint into a plan and returns the changes that are new in
    /// it, with what there is to say about the result.
    pub(crate) fn blueprint_into_plan(
        &mut self,
        registry: &Registry,
        plan: u32,
        placement: &BlueprintPlacement,
        keep_locked: bool,
    ) -> Result<(Vec<u32>, BlueprintPreview, Vec<u32>), E> {
        if !placement.blueprint.is_sound() {
            return Err(E::BadBlueprint);
        }
        let troubles = self.blueprint_troubles(registry, &placement.blueprint);
        let unusable = Self::unusable_parts(&troubles, keep_locked);
        let before: BTreeSet<u32> = self
            .plan(plan)
            .ok_or(E::UnknownSitePlan)?
            .items()
            .map(|(id, _)| id)
            .collect();
        let choices = self.pool_choices(placement);
        let pools = self.make_pools(registry, placement);
        let mut result = Drawn::default();
        self.redraw(registry, plan, |game| {
            result = game.draw_blueprint(registry, placement, &pools, &unusable);
            if result.gear.is_empty() {
                let why = result.preview.left_out.iter().find_map(|l| l.1);
                return Err(why.unwrap_or(E::NothingToDo));
            }
            Ok(std::mem::take(&mut result.edits))
        })?;
        let added = self
            .plan(plan)
            .ok_or(E::UnknownSitePlan)?
            .items()
            .map(|(id, _)| id)
            .filter(|id| !before.contains(id))
            .collect();
        result.preview.troubles = troubles;
        result.preview.pools = choices;
        Ok((added, result.preview, result.gear))
    }

    /// The game once a blueprint has been put down.
    pub(crate) fn place_blueprint(
        &self,
        registry: &Registry,
        placement: &BlueprintPlacement,
        plan: Option<u32>,
        carry: Option<bool>,
    ) -> Result<(GameState, u32), E> {
        let mut state = self.clone();
        let id = match plan {
            Some(id) => id,
            None => state.add_plan(&placement.name, carry.is_some())?,
        };
        let (added, ..) = state.blueprint_into_plan(registry, id, placement, carry.is_none())?;
        if let Some(together) = carry {
            if added.is_empty() {
                return Err(E::NothingToDo);
            }
            // The money for it is left for the command to take.
            state = state.carry_out(registry, id, &added, together)?;
        }
        Ok((state, id))
    }

    /// What putting a blueprint down would come to, without doing it.
    pub fn look_at_blueprint(
        &self,
        registry: &Registry,
        placement: &BlueprintPlacement,
        plan: Option<u32>,
        carry: Option<bool>,
    ) -> BlueprintLook {
        let mut look = BlueprintLook {
            preview: BlueprintPreview {
                pools: self.pool_choices(placement),
                ..BlueprintPreview::default()
            },
            review: None,
            world: None,
            gear: Vec::new(),
            error: None,
        };
        if !placement.blueprint.is_sound() {
            look.error = Some(E::BadBlueprint);
            return look;
        }
        look.preview.troubles = self.blueprint_troubles(registry, &placement.blueprint);
        let mut state = self.clone();
        let id = match plan.map_or_else(|| state.add_plan(&placement.name, true), Ok) {
            Ok(id) => id,
            Err(error) => {
                look.error = Some(error);
                return look;
            }
        };
        match state.blueprint_into_plan(registry, id, placement, carry.is_none()) {
            Ok((added, preview, gear)) => {
                look.preview = preview;
                look.gear = gear;
                if !added.is_empty() {
                    let together = carry.unwrap_or(false);
                    look.review = state.review_plan(registry, id, &added, together);
                }
                look.world = state.planned_world(registry, id);
            }
            Err(error) => {
                // Draw it again only to say what is wrong.
                look.preview.left_out =
                    state.blueprint_faults(registry, id, placement, carry.is_none());
                look.error = Some(error);
            }
        }
        look
    }

    /// What is wrong with a blueprint none of which can be put down.
    fn blueprint_faults(
        &self,
        registry: &Registry,
        plan: u32,
        placement: &BlueprintPlacement,
        keep_locked: bool,
    ) -> Vec<(LeftOut, Option<E>)> {
        let troubles = self.blueprint_troubles(registry, &placement.blueprint);
        let unusable = Self::unusable_parts(&troubles, keep_locked);
        let Some(mut world) = self.planned_world(registry, plan) else {
            return Vec::new();
        };
        let pools = BTreeMap::new();
        let drawn = world
            .game
            .draw_blueprint(registry, placement, &pools, &unusable);
        drawn.preview.left_out
    }
}

/// The end of a cable that is not on the racks, given those that could be.
fn outer_end(spec: &LinkSpec, inner: &[End]) -> End {
    if inner.contains(&spec.a) {
        spec.b
    } else {
        spec.a
    }
}
