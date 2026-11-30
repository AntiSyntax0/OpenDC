//! Where a computer room unit's air goes. By itself it reaches its own walled
//! room, the nearest tiles first, and through a wall's grille. Cold ducts take
//! its air to supply vents, and hot ducts bring air back to it from return
//! vents. A duct network joins a unit whose tile it runs over. A room other
//! than the unit's own gets full effect only with both. See docs/COOLING.md.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use opendc_data::defs::{CoolingRole, TrayCarries, TrayMount};
use opendc_data::geom::Tile;
use opendc_data::{Id, Registry};

use super::cooling::room_of;
use super::{Facing, Place, Plant};
use crate::campus::{Campus, TraySlot};

/// What a room with vents of only one sort gets of a unit's work, in percent.
pub const ONE_SIDED_PERCENT: u32 = 40;
/// A grille in a wall counts for this many tiles of the way.
const GRILLE_TILES: u32 = 3;
/// A tile's pull on a unit falls with its way from the unit or a vent.
const NEAR: u32 = 600;

/// A tile that a unit's air gets to: how much of the unit it draws, and how
/// much of that does any good, in percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub tile: Tile,
    pub weight: u32,
    pub percent: u32,
    /// Whether the unit's air gets there only through a grille or a duct.
    /// The unit watches such tiles apart from the rest.
    pub away: bool,
}

/// The vents that a unit's ducts reach.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vents {
    pub supply: Vec<Tile>,
    pub returns: Vec<Tile>,
    /// How many rooms besides the unit's own have vents of only one sort.
    pub one_sided: usize,
}

/// Whether a role is a computer room unit, which cools a whole room and can
/// be ducted.
pub fn is_room_unit(role: CoolingRole) -> bool {
    matches!(role, CoolingRole::Crac | CoolingRole::Crah)
}

fn step((x, y): Tile, side: Facing) -> Tile {
    let (dx, dy) = side.step();
    (x + dx, y + dy)
}

fn slot(tile: Tile, carries: TrayCarries) -> TraySlot {
    TraySlot {
        tile,
        mount: TrayMount::Overhead,
        carries,
    }
}

/// Whether the tray in a slot of this campus has a vent in it.
pub(super) fn is_vent(registry: &Registry, campus: &Campus, at: TraySlot) -> bool {
    campus
        .tray(at)
        .is_some_and(|t| registry.tray.get(&t.kind).is_some_and(|k| k.spec.vent))
}

/// The tiles of the duct that runs over any of some tiles, in order, going by
/// the tiles that `counts` takes.
fn joined_to(
    from: impl IntoIterator<Item = Tile>,
    counts: impl Fn(Tile) -> bool,
) -> BTreeSet<Tile> {
    let mut queue: Vec<Tile> = from.into_iter().filter(|&t| counts(t)).collect();
    let mut found: BTreeSet<Tile> = queue.iter().copied().collect();
    while let Some(tile) = queue.pop() {
        for side in Facing::ALL {
            let to = step(tile, side);
            if counts(to) && found.insert(to) {
                queue.push(to);
            }
        }
    }
    found
}

/// The tiles of the finished duct that runs over a tile.
fn network(campus: &Campus, from: Tile, carries: TrayCarries) -> BTreeSet<Tile> {
    joined_to([from], |t| {
        campus.tray(slot(t, carries)).is_some_and(|d| d.todo == 0)
    })
}

/// How far each tile is from the nearest of some, walking indoors, and
/// whether the way there goes through a grille. Air gets past no wall but one
/// with a grille, where `grilles` lets it.
fn spread(
    registry: &Registry,
    campus: &Campus,
    from: &[Tile],
    grilles: bool,
) -> BTreeMap<Tile, (u32, bool)> {
    let mut far: BTreeMap<Tile, (u32, bool)> = from
        .iter()
        .filter(|&&t| campus.floor(t).is_some())
        .map(|&t| (t, (0, false)))
        .collect();
    let mut queue: VecDeque<Tile> = far.keys().copied().collect();
    while let Some(tile) = queue.pop_front() {
        let (here, through) = far[&tile];
        for side in Facing::ALL {
            let to = step(tile, side);
            if campus.floor(to).is_none() {
                continue;
            }
            let (cost, grille) = match campus.wall(side.edge_of(tile)) {
                None => (1, false),
                Some(wall)
                    if grilles
                        && wall.todo == 0
                        && registry
                            .wall
                            .get(&wall.kind)
                            .is_some_and(|k| k.spec.passes_air) =>
                {
                    (GRILLE_TILES, true)
                }
                Some(_) => continue,
            };
            if far.get(&to).is_none_or(|&(old, _)| here + cost < old) {
                far.insert(to, (here + cost, through || grille));
                queue.push_back(to);
            }
        }
    }
    far
}

impl Plant {
    /// The vents that the ducts over a tile reach.
    pub fn duct_vents(&self, registry: &Registry, campus: &Campus, tile: Tile) -> Vents {
        let mut found = Self::ducted(registry, campus, tile);
        if !found.supply.is_empty() || !found.returns.is_empty() {
            let home = room_of(registry, campus, tile);
            found.one_sided = remote_rooms(registry, campus, &home, &found)
                .into_iter()
                .filter(|(_, both)| !both)
                .count();
        }
        found
    }

    /// The vents alone, without looking at the rooms they are in.
    fn ducted(registry: &Registry, campus: &Campus, tile: Tile) -> Vents {
        let reached = |carries: TrayCarries| -> Vec<Tile> {
            network(campus, tile, carries)
                .into_iter()
                .filter(|&t| is_vent(registry, campus, slot(t, carries)))
                .filter(|&t| campus.floor(t).is_some())
                .collect()
        };
        Vents {
            supply: reached(TrayCarries::ColdDuct),
            returns: reached(TrayCarries::HotDuct),
            one_sided: 0,
        }
    }

    /// Where the air of a computer room unit on a tile goes. `under` are the
    /// perforated tiles it blows through, where it stands on a raised floor
    /// with any.
    pub(super) fn air_shares(
        &self,
        registry: &Registry,
        campus: &Campus,
        tile: Tile,
        under: &[Tile],
    ) -> Vec<Share> {
        let mut shares: BTreeMap<Tile, (u32, u32, bool)> = BTreeMap::new();
        let mut add = |tile: Tile, weight: u32, percent: u32, away: bool| {
            let held = shares.entry(tile).or_default();
            if (percent, weight) > (held.1, held.0) {
                *held = (weight, percent, away);
            }
        };
        // The tiles that its air gets to with no grille or duct between.
        let mut direct = BTreeSet::new();
        if under.is_empty() {
            for (t, (far, through)) in spread(registry, campus, &[tile], true) {
                add(t, NEAR / (3 + far), 100, through);
                if !through {
                    direct.insert(t);
                }
            }
        } else {
            direct.extend(under.iter().copied());
            for &t in under {
                add(t, NEAR / 3, 100, false);
            }
        }
        let vents = Self::ducted(registry, campus, tile);
        let all: Vec<Tile> = vents.supply.iter().chain(&vents.returns).copied().collect();
        if !all.is_empty() {
            let home = room_of(registry, campus, tile);
            let remote = remote_rooms(registry, campus, &home, &vents);
            // Those that do all their good, then those that do only some.
            let (full, part): (Vec<Tile>, Vec<Tile>) = all.into_iter().partition(|vent| {
                remote
                    .iter()
                    .find(|(room, _)| room.binary_search(vent).is_ok())
                    .is_none_or(|&(_, both)| both)
            });
            for (from, percent) in [(full, 100), (part, ONE_SIDED_PERCENT)] {
                for (t, (far, _)) in spread(registry, campus, &from, false) {
                    let away = !direct.contains(&t);
                    add(t, NEAR / (3 + far), percent, away);
                }
            }
        }
        shares
            .into_iter()
            .map(|(tile, (weight, percent, away))| Share {
                tile,
                weight: weight.max(1),
                percent,
                away,
            })
            .collect()
    }
}

impl Plant {
    /// The ducts that would join to a unit a vent that has none, as the
    /// technician runs them: for one vent, the kind of duct and the tiles
    /// that want it, the shortest way indoors to a computer room unit or to
    /// ducts that reach one.
    pub fn plan_ducts(&self, registry: &Registry, campus: &Campus) -> Vec<(Id, Vec<Tile>)> {
        let units: BTreeSet<Tile> = self
            .gear()
            .filter(|(_, g)| Self::cooler_of(registry, g).is_some_and(|u| is_room_unit(u.role)))
            .filter_map(|(_, g)| match g.place {
                Place::Floor { tile, .. } => Some(tile),
                _ => None,
            })
            .collect();
        let mut found = Vec::new();
        if units.is_empty() {
            return found;
        }
        for carries in [TrayCarries::ColdDuct, TrayCarries::HotDuct] {
            let Some((plain, _)) = registry
                .tray
                .iter()
                .find(|(_, k)| k.spec.carries == carries && !k.spec.vent)
            else {
                continue;
            };
            // Ducts count here whether they are finished or not.
            let there = |t: Tile| campus.tray(slot(t, carries)).is_some();
            for (at, _) in campus.trays() {
                if at.carries != carries || !is_vent(registry, campus, at) {
                    continue;
                }
                // A room's supply and return want to go to the same unit, so
                // a vent goes where the other sort in its room already does.
                let room = room_of(registry, campus, at.tile);
                let other = match carries {
                    TrayCarries::ColdDuct => TrayCarries::HotDuct,
                    _ => TrayCarries::ColdDuct,
                };
                let partners: BTreeSet<Tile> = units
                    .iter()
                    .copied()
                    .filter(|&unit| {
                        joined_to([unit], |t| campus.tray(slot(t, other)).is_some())
                            .into_iter()
                            .any(|t| {
                                is_vent(registry, campus, slot(t, other))
                                    && room.binary_search(&t).is_ok()
                            })
                    })
                    .collect();
                let targets = if partners.is_empty() {
                    &units
                } else {
                    &partners
                };
                let joined = joined_to(targets.iter().copied(), there);
                if joined.contains(&at.tile) {
                    continue;
                }
                // The shortest way to a unit or to what reaches one, through
                // any wall.
                let mut came = BTreeMap::from([(at.tile, at.tile)]);
                let mut queue = VecDeque::from([at.tile]);
                let mut end = None;
                while let Some(tile) = queue.pop_front() {
                    if targets.contains(&tile) || joined.contains(&tile) {
                        end = Some(tile);
                        break;
                    }
                    for side in Facing::ALL {
                        let to = step(tile, side);
                        // A duct over a unit joins it, so the way goes round
                        // the ones it is not meant for.
                        let others = units.contains(&to) && !targets.contains(&to);
                        if campus.floor(to).is_some() && !others && !came.contains_key(&to) {
                            came.insert(to, tile);
                            queue.push_back(to);
                        }
                    }
                }
                let Some(mut tile) = end else {
                    continue;
                };
                let mut path = Vec::new();
                loop {
                    if !there(tile) {
                        path.push(tile);
                    }
                    if tile == at.tile {
                        break;
                    }
                    tile = came[&tile];
                }
                if !path.is_empty() {
                    found.push((plain.clone(), path));
                }
            }
        }
        found
    }
}

/// The rooms besides `home` that have any of these vents, each with whether
/// it has one of both sorts.
fn remote_rooms(
    registry: &Registry,
    campus: &Campus,
    home: &[Tile],
    vents: &Vents,
) -> Vec<(Vec<Tile>, bool)> {
    let mut found: Vec<(Vec<Tile>, bool)> = Vec::new();
    for &vent in vents.supply.iter().chain(&vents.returns) {
        if home.binary_search(&vent).is_ok()
            || found.iter().any(|(r, _)| r.binary_search(&vent).is_ok())
        {
            continue;
        }
        let room = room_of(registry, campus, vent);
        let has = |of: &[Tile]| of.iter().any(|t| room.binary_search(t).is_ok());
        let both = has(&vents.supply) && has(&vents.returns);
        found.push((room, both));
    }
    found
}
