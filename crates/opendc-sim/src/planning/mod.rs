//! Planning: building, equipping and cabling a site without any of it being
//! done.
//!
//! A plan is kept as how the site would differ from what is built. To show or
//! edit one, the game is copied, what is under way in the copy is finished, and
//! the plan's changes are made to it for nothing and at once. An edit is an
//! ordinary command made to such a copy, after which the differences are read
//! off again. Carrying a plan out turns its changes back into ordinary
//! commands, in `build.rs`.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::geom::{Edge, Rect, Tile};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::campus::{Campus, TraySlot};
use crate::command::valid_name;
use crate::plant::{End, Kind, Link, LinkSpec, Place, Placement, Plant};
use crate::{Command, CommandError as E, GameState};

mod build;
mod needs;

pub use needs::{Lock, PlanReview};

/// Equipment, cables and connections that are only planned are numbered from
/// here up, so that they are never taken for real ones.
pub const PLANNED_IDS: u32 = 1 << 24;
pub const MAX_PLANS: usize = 32;
pub const MAX_PLAN_ITEMS: usize = 12_288;

/// Whether a number is that of something only planned.
pub const fn is_planned(id: u32) -> bool {
    id >= PLANNED_IDS
}

/// One way a plan would change the site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Planned {
    /// Buying a tile of land.
    Land {
        tile: Tile,
    },
    /// Laying a floor, or with no kind taking one up.
    Floor {
        tile: Tile,
        kind: Option<Id>,
    },
    Wall {
        edge: Edge,
        kind: Option<Id>,
    },
    Tray {
        slot: TraySlot,
        kind: Option<Id>,
    },
    Shelf {
        tile: Tile,
        kind: Option<Id>,
        along_y: bool,
    },
    /// A new utility connection.
    NewLine {
        made: u32,
        plan: Id,
        edge: Edge,
        express: bool,
    },
    MoveLine {
        hookup: u32,
        edge: Edge,
    },
    ChangeLine {
        hookup: u32,
        plan: Id,
        express: bool,
    },
    DropLine {
        hookup: u32,
    },
    /// Equipment that would be new. One that is nowhere yet waits in the
    /// plan's own store.
    New {
        made: u32,
        gear: Box<Kind>,
        name: String,
        number: u32,
        place: Place,
        /// The operating system it is to be delivered with, where that is not
        /// its maker's own.
        #[serde(default)]
        os: Option<Id>,
    },
    /// Equipment there already, put somewhere else, or back in the store.
    Place {
        gear: u32,
        place: Place,
    },
    /// A cable to run.
    Cable {
        made: u32,
        spec: Box<LinkSpec>,
    },
    /// A cable to take out.
    Pull {
        link: u32,
    },
    /// A circuit's breaker, moved to other pole spaces.
    Slot {
        link: u32,
        slot: u8,
    },
    /// A server to be put in a pool, once it is there.
    Join {
        gear: u32,
        pool: u32,
    },
    /// A rack whose free space is to be offered for colocation.
    Rent {
        rack: u32,
    },
    /// Cables, by their ends, that are to work as one group.
    Group {
        cables: Vec<(End, End)>,
    },
    /// A switch whose spanning tree is to be turned off.
    TreeOff {
        gear: u32,
    },
    /// A switch to be the root of its spanning tree.
    Root {
        gear: u32,
    },
    /// Two switches or routers to be paired.
    Pair {
        a: u32,
        b: u32,
    },
    /// The hour the nightly backup jobs are to start.
    BackupHour {
        hour: u8,
    },
}

/// What a change is about. A plan has one change for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Subject {
    Land(Tile),
    Floor(Tile),
    Wall(Edge),
    Tray(TraySlot),
    Shelf(Tile),
    Line(u32),
    Gear(u32),
    Cable(u32),
    Link(u32),
    Pool(u32),
    Rent(u32),
    /// A group, by the ends of its first cable.
    Group(End, End),
    Tree(u32),
    Pair(u32),
    BackupHour,
}

impl Planned {
    pub(crate) fn subject(&self) -> Subject {
        match *self {
            Self::Land { tile } => Subject::Land(tile),
            Self::Floor { tile, .. } => Subject::Floor(tile),
            Self::Wall { edge, .. } => Subject::Wall(edge),
            Self::Tray { slot, .. } => Subject::Tray(slot),
            Self::Shelf { tile, .. } => Subject::Shelf(tile),
            Self::NewLine { made, .. } => Subject::Line(made),
            Self::MoveLine { hookup, .. }
            | Self::ChangeLine { hookup, .. }
            | Self::DropLine { hookup } => Subject::Line(hookup),
            Self::New { made, .. } => Subject::Gear(made),
            Self::Place { gear, .. } => Subject::Gear(gear),
            Self::Cable { made, .. } => Subject::Cable(made),
            Self::Pull { link } | Self::Slot { link, .. } => Subject::Link(link),
            Self::Join { gear, .. } => Subject::Pool(gear),
            Self::Rent { rack } => Subject::Rent(rack),
            Self::Group { ref cables } => {
                let first = cables.iter().min().copied();
                let (a, b) = first.unwrap_or((End::Input { pdu: 0 }, End::Input { pdu: 0 }));
                Subject::Group(a, b)
            }
            Self::TreeOff { gear } | Self::Root { gear } => Subject::Tree(gear),
            Self::Pair { a, b } => Subject::Pair(a.min(b)),
            Self::BackupHour { .. } => Subject::BackupHour,
        }
    }

    /// Whether it only takes something away.
    pub fn is_removal(&self) -> bool {
        matches!(
            self,
            Self::Pull { .. }
                | Self::DropLine { .. }
                | Self::Floor { kind: None, .. }
                | Self::Wall { kind: None, .. }
                | Self::Tray { kind: None, .. }
                | Self::Shelf { kind: None, .. }
                | Self::Place {
                    place: Place::Store,
                    ..
                }
        )
    }

    /// The order in which changes are best tried: what makes room, then the
    /// building, then equipment, then cables.
    pub(crate) fn rank(&self) -> u8 {
        match self {
            Self::Land { .. } => 0,
            Self::Pull { .. } => 1,
            Self::Place {
                place: Place::Store,
                ..
            } => 2,
            Self::Tray { kind: None, .. } | Self::Shelf { kind: None, .. } => 3,
            Self::DropLine { .. } | Self::Wall { kind: None, .. } => 4,
            Self::Floor { kind: None, .. } => 5,
            Self::Floor { .. } => 6,
            Self::Wall { .. } => 7,
            Self::Tray { .. } | Self::Shelf { .. } => 8,
            Self::NewLine { .. } | Self::MoveLine { .. } | Self::ChangeLine { .. } => 9,
            Self::New { gear, .. } => match **gear {
                Kind::Rack(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_) => 10,
                _ => 12,
            },
            Self::Place { place, .. } => match place {
                Place::Floor { .. }
                | Place::Yard { .. }
                | Place::Wall { .. }
                | Place::Roof { .. } => 11,
                _ => 12,
            },
            Self::Slot { .. } => 13,
            Self::Cable { spec, .. } => match (spec.a, spec.b) {
                (_, End::PowerIn { .. }) => 14,
                (_, End::Input { .. }) => 15,
                (_, End::Inlet { .. }) => 16,
                _ => 17,
            },
            Self::Join { .. }
            | Self::Rent { .. }
            | Self::TreeOff { .. }
            | Self::Root { .. }
            | Self::Pair { .. }
            | Self::BackupHour { .. } => 18,
            // A group may go to both of a pair, so pairs come first.
            Self::Group { .. } => 19,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub change: Planned,
    /// Whether it has been ordered carried out, and is waiting its turn.
    pub carried: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SitePlan {
    pub name: String,
    items: BTreeMap<u32, PlanItem>,
    /// The last number given to a change.
    last_item: u32,
    /// How far the numbers of planned things have got.
    made: u32,
    /// Whether what is being carried out waits for every delivery before any
    /// equipment is touched.
    pub together: bool,
    /// Made only to carry something out, and gone once that is done.
    #[serde(default)]
    pub passing: bool,
}

impl SitePlan {
    pub fn items(&self) -> impl Iterator<Item = (u32, &PlanItem)> {
        self.items.iter().map(|(&id, item)| (id, item))
    }

    pub fn item(&self, id: u32) -> Option<&PlanItem> {
        self.items.get(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether any of it is being carried out.
    pub fn is_being_carried_out(&self) -> bool {
        self.items.values().any(|i| i.carried)
    }

    /// The changes, in the order they are best made in.
    fn in_order(&self) -> Vec<(u32, &Planned)> {
        let mut all: Vec<(u32, &Planned)> =
            self.items.iter().map(|(&id, i)| (id, &i.change)).collect();
        all.sort_by_key(|(id, change)| (change.rank(), *id));
        all
    }
}

/// The plans of a game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planning {
    plans: BTreeMap<u32, SitePlan>,
    /// The last number given to a plan.
    last: u32,
}

/// The site as it would be with a plan.
#[derive(Clone, Debug)]
pub struct PlannedWorld {
    /// A game in which the plan is done. Nothing in it costs anything or is
    /// locked. It is only for looking at and for trying edits on.
    pub game: GameState,
    /// The changes that cannot be made as things stand, and why.
    pub blocked: BTreeMap<u32, E>,
}

/// Whether an error only says that a change has been made already, or that
/// what it was about has gone.
fn already(change: &Planned, error: E) -> bool {
    match change {
        Planned::Pull { .. } | Planned::Slot { .. } => {
            matches!(error, E::NothingToDo | E::UnknownLink)
        }
        Planned::DropLine { .. } => matches!(error, E::UnknownHookup),
        Planned::Place { .. } => matches!(error, E::NothingToDo | E::NoSuchGear),
        Planned::New { .. } | Planned::Cable { .. } => false,
        Planned::Group { .. } => matches!(error, E::NothingToDo | E::AlreadyGrouped),
        Planned::Pair { .. } => matches!(error, E::NothingToDo | E::AlreadyPaired),
        _ => error == E::NothingToDo,
    }
}

/// The request that would give a cable like one that is there.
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

/// Whether two requests give the same cable, however it is routed.
fn same_cable(a: &LinkSpec, b: &LinkSpec) -> bool {
    (a.a, a.b, &a.cable, &a.modules, &a.breaker) == (b.a, b.b, &b.cable, &b.modules, &b.breaker)
}

/// How the site in `after` differs from that in `before`.
fn changes_between(before: &GameState, after: &GameState) -> Vec<Planned> {
    let mut found = Vec::new();
    let (old, new): (&Campus, &Campus) = (&before.campus, &after.campus);
    for tile in Rect::new(0, 0, new.width(), new.height()).tiles() {
        if new.owns(tile) && !old.owns(tile) {
            found.push(Planned::Land { tile });
        }
        let kinds = [old, new].map(|c| c.floor(tile).map(|f| &f.kind));
        if kinds[0] != kinds[1] {
            let kind = kinds[1].cloned();
            found.push(Planned::Floor { tile, kind });
        }
        let kinds = [old, new].map(|c| c.shelf(tile).map(|s| (&s.kind, s.along_y)));
        if kinds[0] != kinds[1] {
            let kind = kinds[1].map(|(kind, _)| kind.clone());
            let along_y = kinds[1].is_some_and(|(_, along_y)| along_y);
            found.push(Planned::Shelf {
                tile,
                kind,
                along_y,
            });
        }
    }
    let edges: BTreeSet<Edge> = old.walls().chain(new.walls()).map(|w| w.0).collect();
    for edge in edges {
        let kinds = [old, new].map(|c| c.wall(edge).map(|w| &w.kind));
        if kinds[0] != kinds[1] {
            let kind = kinds[1].cloned();
            found.push(Planned::Wall { edge, kind });
        }
    }
    let slots: BTreeSet<TraySlot> = old.trays().chain(new.trays()).map(|t| t.0).collect();
    for slot in slots {
        let kinds = [old, new].map(|c| c.tray(slot).map(|t| &t.kind));
        if kinds[0] != kinds[1] {
            let kind = kinds[1].cloned();
            found.push(Planned::Tray { slot, kind });
        }
    }
    for (number, line) in new.hookups() {
        let plan = &line.subscription().plan;
        match old.hookup(number) {
            None => found.push(Planned::NewLine {
                made: number,
                plan: plan.clone(),
                edge: line.edge,
                express: false,
            }),
            Some(was) if was.edge != line.edge => found.push(Planned::MoveLine {
                hookup: number,
                edge: line.edge,
            }),
            Some(was) if was.subscription().plan != *plan => found.push(Planned::ChangeLine {
                hookup: number,
                plan: plan.clone(),
                express: false,
            }),
            Some(_) => {}
        }
    }
    for (number, _) in old.hookups() {
        if new.hookup(number).is_none() {
            found.push(Planned::DropLine { hookup: number });
        }
    }
    let (old, new): (&Plant, &Plant) = (&before.plant, &after.plant);
    for (id, gear) in new.gear() {
        if is_planned(id) {
            found.push(Planned::New {
                made: id,
                gear: Box::new(gear.kind.clone()),
                name: gear.name.clone(),
                number: gear.number,
                place: gear.place,
                os: gear.net_os.clone(),
            });
        } else if old.item(id).is_some_and(|g| g.place != gear.place) {
            found.push(Planned::Place {
                gear: id,
                place: gear.place,
            });
        }
    }
    for (id, link) in new.links() {
        if is_planned(id) {
            found.push(Planned::Cable {
                made: id,
                spec: Box::new(spec_of(link)),
            });
        } else if let Some(was) = old.link(id)
            && let (End::Breaker { slot: from, .. }, End::Breaker { slot, .. }) = (was.a, link.a)
            && from != slot
        {
            found.push(Planned::Slot { link: id, slot });
        }
    }
    for (id, _) in old.links() {
        if new.link(id).is_none() {
            found.push(Planned::Pull { link: id });
        }
    }
    let (old, new) = (&before.business, &after.business);
    for (gear, member) in new.members() {
        if old.member(gear).map(|m| m.pool) != Some(member.pool) && after.plant.item(gear).is_some()
        {
            let pool = member.pool;
            found.push(Planned::Join { gear, pool });
        }
    }
    for rack in new.colo_racks() {
        if !old.rents_out(rack) && after.plant.item(rack).is_some() {
            found.push(Planned::Rent { rack });
        }
    }
    if new.backup_hour() != old.backup_hour() {
        found.push(Planned::BackupHour {
            hour: new.backup_hour(),
        });
    }
    found.extend(network_changes(&before.plant, &after.plant));
    found
}

/// How the network is set up differently: groups, spanning tree and pairs.
fn network_changes(old: &Plant, new: &Plant) -> Vec<Planned> {
    let mut found = Vec::new();
    let groups = |plant: &Plant| {
        let mut groups: BTreeMap<u32, Vec<(End, End)>> = BTreeMap::new();
        for (_, link) in plant.links() {
            if let Some(group) = link.group {
                groups.entry(group).or_default().push((link.a, link.b));
            }
        }
        groups
            .into_values()
            .map(|mut cables| {
                cables.sort_unstable();
                cables
            })
            .collect::<BTreeSet<_>>()
    };
    let had = groups(old);
    for cables in groups(new) {
        if !had.contains(&cables) {
            found.push(Planned::Group { cables });
        }
    }
    for (id, gear) in new.gear() {
        let was = old.item(id);
        if gear.tree_root && !was.is_some_and(|g| g.tree_root) {
            found.push(Planned::Root { gear: id });
        }
        if gear.tree_off && !was.is_some_and(|g| g.tree_off) {
            found.push(Planned::TreeOff { gear: id });
        }
        if let Some(other) = gear.paired.filter(|&other| id < other)
            && was.and_then(|g| g.paired) != Some(other)
        {
            found.push(Planned::Pair { a: id, b: other });
        }
    }
    found
}

/// The cable that joins two ends, either way round.
fn link_between(plant: &Plant, (a, b): (End, End)) -> Option<u32> {
    plant
        .link_at(a)
        .filter(|(_, l)| (l.a, l.b) == (a, b) || (l.a, l.b) == (b, a))
        .map(|(id, _)| id)
}

/// What an edit says that cannot be read off the site afterwards: whether a
/// provider is to hurry, and which way a cable was asked to go.
fn hints(edit: &Command, change: &mut Planned) {
    match (edit, change) {
        (
            Command::OrderHookup { edge, express, .. },
            Planned::NewLine {
                edge: at,
                express: hurry,
                ..
            },
        ) if edge == at => *hurry = *express,
        (
            Command::ChangeHookup {
                hookup, express, ..
            },
            Planned::ChangeLine {
                hookup: of,
                express: hurry,
                ..
            },
        ) if hookup == of => *hurry = *express,
        (Command::Connect { links }, Planned::Cable { spec, .. }) => {
            if let Some(asked) = links.iter().find(|l| l.a == spec.a && l.b == spec.b) {
                spec.via.clone_from(&asked.via);
            }
        }
        (Command::Recable { changes }, Planned::Cable { spec, .. }) => {
            let mut asked = changes.iter().map(|c| &c.link);
            if let Some(asked) = asked.find(|l| l.a == spec.a && l.b == spec.b) {
                spec.via.clone_from(&asked.via);
            }
        }
        _ => {}
    }
}

/// Whether a command is one that can be planned.
pub fn can_plan(command: &Command) -> bool {
    matches!(
        command,
        Command::BuyLand { .. }
            | Command::LayFloor { .. }
            | Command::RemoveFloor { .. }
            | Command::BuildWalls { .. }
            | Command::RemoveWalls { .. }
            | Command::LayTrays { .. }
            | Command::RemoveTrays { .. }
            | Command::LayShelving { .. }
            | Command::RemoveShelving { .. }
            | Command::OrderHookup { .. }
            | Command::ChangeHookup { .. }
            | Command::MoveHookup { .. }
            | Command::RemoveHookup { .. }
            | Command::OrderServers { .. }
            | Command::OrderParts { .. }
            | Command::SaveNetDesign { .. }
            | Command::DeleteNetDesign { .. }
            | Command::OrderChassis { .. }
            | Command::Install { .. }
            | Command::Remove { .. }
            | Command::Connect { .. }
            | Command::Disconnect { .. }
            | Command::Recable { .. }
            | Command::Move { .. }
            | Command::MoveCircuit { .. }
    )
}

impl GameState {
    pub fn plans(&self) -> impl Iterator<Item = (u32, &SitePlan)> {
        self.planning.plans.iter().map(|(&id, p)| (id, p))
    }

    pub fn plan(&self, id: u32) -> Option<&SitePlan> {
        self.planning.plans.get(&id)
    }

    /// The number that the next new plan will get.
    pub fn next_plan(&self) -> u32 {
        self.planning.last + 1
    }

    /// The game as a plan starts from: what is under way is done, and nothing
    /// costs anything or is locked.
    pub(crate) fn plan_base(&self) -> GameState {
        let mut base = self.clone();
        base.planning = Planning::default();
        base.history.clear();
        base.company.unlimited = true;
        base.business.unlock_all();
        base.campus.allow_anywhere();
        base.campus.finish_all();
        base.plant.allow_any_amount();
        base.plant.finish_all();
        base
    }

    /// Makes one change to a copy of the game at once, or leaves the copy as it
    /// was.
    fn put_in(&mut self, registry: &Registry, change: &Planned) -> Result<(), E> {
        let mut campus = self.campus.clone();
        let mut plant = self.plant.clone();
        let mut shop = self.shop.clone();
        let mut business = self.business.clone();
        let when = (self.date(), self.tick());
        let one = |(x, y): Tile| Rect::new(x, y, 1, 1);
        match change {
            &Planned::Land { tile } => campus.plan_land(tile)?,
            Planned::Floor { tile, kind } => {
                match kind {
                    Some(kind) => campus.lay_floor(registry, one(*tile), kind)?,
                    None => campus.remove_floor(one(*tile))?,
                };
            }
            Planned::Wall { edge, kind } => {
                match kind {
                    Some(kind) => campus.build_walls(registry, &[*edge], kind)?,
                    None => campus.remove_walls(&[*edge])?,
                };
            }
            Planned::Tray { slot, kind } => {
                match kind {
                    Some(kind) => campus.lay_trays(registry, &[slot.tile], kind)?,
                    None => campus.remove_trays(&[slot.tile], slot.mount, slot.carries)?,
                };
            }
            Planned::Shelf {
                tile,
                kind,
                along_y,
            } => {
                match kind {
                    Some(kind) => campus.lay_shelving(registry, &[*tile], kind, *along_y)?,
                    None => campus.remove_shelving(&[*tile])?,
                };
            }
            Planned::NewLine {
                made,
                plan,
                edge,
                express,
            } => {
                if campus.hookup(*made).is_some() {
                    return Err(E::HookupHere);
                }
                let next = campus.next_hookup();
                campus.set_next_hookup(*made);
                campus.order_hookup(registry, when.1, plan, *edge, *express)?;
                campus.set_next_hookup(next.max(made + 1));
            }
            &Planned::MoveLine { hookup, edge } => {
                campus.move_hookup(registry, when.1, hookup, edge)?;
                plant.follow_hookup(registry, &campus, &mut shop, when, hookup)?;
            }
            Planned::ChangeLine {
                hookup,
                plan,
                express,
            } => {
                campus.change_hookup(registry, when.1, *hookup, plan, *express)?;
            }
            &Planned::DropLine { hookup } => {
                campus.remove_hookup(hookup)?;
            }
            Planned::New {
                made,
                gear,
                name,
                number,
                place,
                os,
            } => {
                if plant.item(*made).is_some() {
                    return Err(E::SpaceTaken);
                }
                plant.add_planned(*made, (**gear).clone(), name.clone(), *number);
                plant.set_planned_os(*made, os.clone());
                if *place != Place::Store {
                    let items = [Placement {
                        gear: *made,
                        place: *place,
                    }];
                    plant.install(registry, &campus, &items)?;
                    business.check_spaces(registry, &plant, &items)?;
                }
            }
            &Planned::Place { gear, place } => {
                let now = plant.item(gear).ok_or(E::NoSuchGear)?.place;
                if now == place {
                    return Err(E::NothingToDo);
                }
                let placement = Placement { gear, place };
                if place == Place::Store {
                    plant.remove(&[gear])?;
                    business.check_racks(&plant)?;
                } else if now == Place::Store {
                    plant.install(registry, &campus, &[placement])?;
                    business.check_spaces(registry, &plant, &[placement])?;
                } else {
                    if business.spans_in(gear).next().is_some() {
                        return Err(E::RackRented);
                    }
                    plant.relocate(registry, &campus, &mut shop, when, placement)?;
                    business.check_spaces(registry, &plant, &[placement])?;
                }
            }
            Planned::Cable { made, spec } => {
                if plant.link(*made).is_some() {
                    return Err(E::PortTaken);
                }
                let numbered = plant.numbered();
                plant.set_numbered(made - 1);
                plant.connect(registry, &campus, &mut shop, when, &[(**spec).clone()])?;
                plant.set_numbered(numbered.max(*made));
            }
            &Planned::Pull { link } => plant.disconnect(&[link])?,
            &Planned::Slot { link, slot } => plant.move_circuit(registry, link, slot)?,
            &Planned::Join { gear, pool } => business.assign(registry, &plant, gear, Some(pool))?,
            &Planned::Rent { rack } => business.set_colo_rack(&plant, rack, true)?,
            Planned::Group { cables } => {
                let links: Option<Vec<u32>> =
                    cables.iter().map(|&c| link_between(&plant, c)).collect();
                plant.group_cables(registry, &campus, &links.ok_or(E::UnknownLink)?)?;
            }
            &Planned::TreeOff { gear } => plant.set_spanning_tree(registry, gear, false)?,
            &Planned::Root { gear } => plant.set_root_switch(registry, gear, true)?,
            &Planned::Pair { a, b } => plant.pair_devices(registry, a, b)?,
            &Planned::BackupHour { hour } => business.set_backup_hour(hour)?,
        }
        plant.check_campus(&campus)?;
        campus.finish_all();
        plant.finish_all();
        (self.campus, self.plant, self.business) = (campus, plant, business);
        Ok(())
    }

    /// Makes a plan's changes to a copy of the game. What cannot be made yet is
    /// tried again after the rest, so that order matters little.
    fn materialize(&self, registry: &Registry, plan: &SitePlan) -> PlannedWorld {
        let mut game = self.plan_base();
        let mut waiting = plan.in_order();
        let mut blocked = BTreeMap::new();
        loop {
            let before = waiting.len();
            blocked.clear();
            waiting.retain(|&(id, change)| match game.put_in(registry, change) {
                Ok(()) => false,
                Err(error) if already(change, error) => false,
                Err(error) => {
                    blocked.insert(id, error);
                    true
                }
            });
            if waiting.is_empty() || waiting.len() == before {
                return PlannedWorld { game, blocked };
            }
        }
    }

    /// The site as it would be with a plan.
    pub fn planned_world(&self, registry: &Registry, plan: u32) -> Option<PlannedWorld> {
        Some(self.materialize(registry, self.plan(plan)?))
    }

    /// The site as a new plan would start from.
    pub fn blank_planned_world(&self, registry: &Registry) -> PlannedWorld {
        self.materialize(registry, &SitePlan::default())
    }

    pub(crate) fn new_plan(&mut self, name: &str) -> Result<(), E> {
        self.add_plan(name, false).map(|_| ())
    }

    /// Starts a plan and returns its number.
    pub(crate) fn add_plan(&mut self, name: &str, passing: bool) -> Result<u32, E> {
        if !valid_name(name) {
            return Err(E::InvalidName);
        }
        if self.planning.plans.len() >= MAX_PLANS {
            return Err(E::TooMuchAtOnce);
        }
        self.planning.last += 1;
        let plan = SitePlan {
            name: name.to_owned(),
            passing,
            ..SitePlan::default()
        };
        self.planning.plans.insert(self.planning.last, plan);
        Ok(self.planning.last)
    }

    fn plan_mut(&mut self, id: u32) -> Result<&mut SitePlan, E> {
        self.planning.plans.get_mut(&id).ok_or(E::UnknownSitePlan)
    }

    pub(crate) fn rename_plan(&mut self, id: u32, name: &str) -> Result<(), E> {
        if !valid_name(name) {
            return Err(E::InvalidName);
        }
        name.clone_into(&mut self.plan_mut(id)?.name);
        Ok(())
    }

    pub(crate) fn delete_plan(&mut self, id: u32) -> Result<(), E> {
        let gone = self.planning.plans.remove(&id);
        gone.map(|_| ()).ok_or(E::UnknownSitePlan)
    }

    /// Stops carrying a plan out. What has been ordered still comes, and what
    /// has been started is finished.
    pub(crate) fn hold_plan(&mut self, id: u32) -> Result<(), E> {
        let plan = self.plan_mut(id)?;
        if !plan.is_being_carried_out() {
            return Err(E::NothingToDo);
        }
        for item in plan.items.values_mut() {
            item.carried = false;
        }
        Ok(())
    }

    /// Makes an ordinary change to a copy of the game that shows a plan.
    /// Whatever it orders is there at once, and whatever it starts is done.
    pub(crate) fn draw(&mut self, registry: &Registry, command: &Command) -> Result<(), E> {
        self.draw_by(registry, command, true)
    }

    /// As `draw`, but with nothing that the technician level would add.
    pub(crate) fn draw_exactly(&mut self, registry: &Registry, command: &Command) -> Result<(), E> {
        self.draw_by(registry, command, false)
    }

    fn draw_by(&mut self, registry: &Registry, command: &Command, helped: bool) -> Result<(), E> {
        let there: BTreeSet<u32> = self.shop.orders().iter().map(|o| o.number).collect();
        if helped {
            self.apply(registry, command)?;
        } else {
            self.carry(registry, command)?;
        }
        for order in self.shop.take_orders_but(&there) {
            self.plant.receive(registry, &mut self.rng, &order);
        }
        self.plant.claim();
        self.campus.finish_all();
        self.plant.finish_all();
        Ok(())
    }

    /// Makes an ordinary change to a plan instead of to the site.
    pub(crate) fn edit_plan(
        &mut self,
        registry: &Registry,
        id: u32,
        edit: &Command,
    ) -> Result<(), E> {
        if !can_plan(edit) {
            return Err(E::NotInPlans);
        }
        self.redraw(registry, id, |game| {
            // Planned equipment that is taken out of the plan's store is
            // simply forgotten.
            let mut forgotten = false;
            let mut edit = edit.clone();
            if let Command::Remove { gear } = &mut edit {
                let stored = |g: &u32| {
                    is_planned(*g) && game.plant.item(*g).is_some_and(|i| i.place == Place::Store)
                };
                let (gone, rest): (Vec<u32>, Vec<u32>) = gear.iter().copied().partition(stored);
                for g in gone {
                    game.plant.drop_planned(g);
                    forgotten = true;
                }
                *gear = rest;
            }
            let spent = forgotten && matches!(&edit, Command::Remove { gear } if gear.is_empty());
            if !spent {
                game.draw(registry, &edit)?;
            }
            // As is what the edit took out of its place.
            if let Command::Remove { gear } = &edit {
                for &gear in gear.iter().filter(|&&g| is_planned(g)) {
                    game.plant.drop_planned(gear);
                }
            }
            Ok(vec![edit])
        })
    }

    /// Changes a plan by changing the copy of the game that shows it, with
    /// `change`, which returns the commands it made. What differs from the
    /// site afterwards is what the plan holds.
    pub(crate) fn redraw(
        &mut self,
        registry: &Registry,
        id: u32,
        change: impl FnOnce(&mut GameState) -> Result<Vec<Command>, E>,
    ) -> Result<(), E> {
        let mut plan = self.plan(id).ok_or(E::UnknownSitePlan)?.clone();
        let base = self.plan_base();
        let PlannedWorld { mut game, blocked } = self.materialize(registry, &plan);

        // What the change makes is numbered after what the plan has made.
        game.plant.set_numbered(PLANNED_IDS + plan.made);
        game.campus.set_next_hookup(PLANNED_IDS + plan.made + 1);
        let edits = change(&mut game)?;
        let lines = game.campus.next_hookup().saturating_sub(PLANNED_IDS + 1);
        let others = game.plant.numbered().saturating_sub(PLANNED_IDS);
        plan.made = plan.made.max(lines).max(others);

        let mut old: BTreeMap<Subject, (u32, PlanItem)> = plan
            .items
            .iter()
            .map(|(&id, item)| (item.change.subject(), (id, item.clone())))
            .collect();
        let mut items = BTreeMap::new();
        for mut change in changes_between(&base, &game) {
            let before = old.remove(&change.subject());
            let (number, item) = match before {
                Some((number, item)) => {
                    // What is not changed keeps what was asked of it.
                    let kept = match (&item.change, &change) {
                        (Planned::Cable { spec: a, .. }, Planned::Cable { spec: b, .. }) => {
                            same_cable(a, b)
                        }
                        (
                            Planned::NewLine {
                                plan: a, edge: at, ..
                            },
                            Planned::NewLine {
                                plan: b, edge: to, ..
                            },
                        ) => a == b && at == to,
                        (
                            Planned::ChangeLine { plan: a, .. },
                            Planned::ChangeLine { plan: b, .. },
                        ) => a == b,
                        (a, b) => a == b,
                    };
                    if kept {
                        (number, item)
                    } else {
                        for edit in &edits {
                            hints(edit, &mut change);
                        }
                        let carried = false;
                        (number, PlanItem { change, carried })
                    }
                }
                None => {
                    for edit in &edits {
                        hints(edit, &mut change);
                    }
                    plan.last_item += 1;
                    let carried = false;
                    (plan.last_item, PlanItem { change, carried })
                }
            };
            items.insert(number, item);
        }
        // What could not be shown has not been touched by the edit.
        for (number, item) in old.into_values() {
            if blocked.contains_key(&number) {
                items.insert(number, item);
            }
        }
        if items.len() > MAX_PLAN_ITEMS {
            return Err(E::TooMuchAtOnce);
        }
        if items == plan.items {
            return Err(E::NothingToDo);
        }
        plan.items = items;
        self.planning.plans.insert(id, plan);
        Ok(())
    }

    /// Takes changes out of a plan, and with them whatever cannot be made
    /// without them.
    pub(crate) fn unplan(&mut self, registry: &Registry, id: u32, gone: &[u32]) -> Result<(), E> {
        let mut plan = self.plan(id).ok_or(E::UnknownSitePlan)?.clone();
        if gone.is_empty() || gone.iter().any(|i| !plan.items.contains_key(i)) {
            return Err(E::NothingToDo);
        }
        let before = self.materialize(registry, &plan).blocked;
        for item in gone {
            plan.items.remove(item);
        }
        loop {
            let after = self.materialize(registry, &plan).blocked;
            let stranded: Vec<u32> = after
                .keys()
                .copied()
                .filter(|i| !before.contains_key(i))
                .collect();
            if stranded.is_empty() {
                break;
            }
            for item in stranded {
                plan.items.remove(&item);
            }
        }
        if plan.passing && plan.is_empty() {
            self.planning.plans.remove(&id);
        } else {
            self.planning.plans.insert(id, plan);
        }
        Ok(())
    }
}
