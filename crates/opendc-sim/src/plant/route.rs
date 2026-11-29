//! Finding a way for a cable along the trays.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use opendc_data::Registry;
use opendc_data::defs::{TrayCarries, TrayMount};
use opendc_data::geom::Tile;

use super::Plant;
use crate::campus::{Campus, TraySlot};

/// Cable used for each tile of tray, in tenths of a metre.
const TILE_DM: u32 = 6;
/// From a tray overhead, or under the floor, down or up to the equipment.
const DROP_DM: [u32; 2] = [15, 10];
/// Left over at the ends.
const SLACK_DM: u32 = 5;
/// The most tiles a route can be forced through.
pub const MAX_VIA: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The tiles of tray, from one end to the other.
    pub tiles: Vec<Tile>,
    pub mount: TrayMount,
    /// The cable needed, in tenths of a metre.
    pub length_dm: u32,
}

/// Why there is no way for a cable, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteProblem {
    /// There is no tray over one of the ends, or at a tile it must go through.
    NoTray(Tile),
    /// The trays do not join up. The tile is the closest one to the far end
    /// that can be reached.
    Gap(Tile),
    /// A tray on the only way there has no room left.
    Full(Tile),
}

impl RouteProblem {
    pub fn tile(self) -> Tile {
        match self {
            Self::NoTray(t) | Self::Gap(t) | Self::Full(t) => t,
        }
    }
}

fn distance((ax, ay): Tile, (bx, by): Tile) -> u32 {
    ax.abs_diff(bx) + ay.abs_diff(by)
}

fn neighbors((x, y): Tile) -> [Tile; 4] {
    [(x + 1, y), (x, y + 1), (x - 1, y), (x, y - 1)]
}

/// The shortest way through tiles that `open` allows.
fn search(from: Tile, to: Tile, open: impl Fn(Tile) -> bool) -> Result<Vec<Tile>, Tile> {
    let mut came_from = BTreeMap::from([(from, from)]);
    let mut queue = VecDeque::from([from]);
    let mut closest = from;
    while let Some(tile) = queue.pop_front() {
        if tile == to {
            let mut path = vec![to];
            let mut at = to;
            while at != from {
                at = came_from[&at];
                path.push(at);
            }
            path.reverse();
            return Ok(path);
        }
        if distance(tile, to) < distance(closest, to) {
            closest = tile;
        }
        for next in neighbors(tile) {
            if !came_from.contains_key(&next) && open(next) {
                came_from.insert(next, tile);
                queue.push_back(next);
            }
        }
    }
    Err(closest)
}

impl Plant {
    /// Cables in each tray of one sort, those still to be run included.
    pub fn tray_use(
        &self,
        registry: &Registry,
        carries: TrayCarries,
        mount: TrayMount,
    ) -> BTreeMap<Tile, u32> {
        let mut used = BTreeMap::new();
        let staged = self.staged.values().map(|s| &s.link);
        for link in self.links.values().chain(staged) {
            let class = registry.cable.get(&link.cable).map(|c| c.spec.item.medium);
            let power = matches!(
                class,
                Some(
                    opendc_data::defs::Medium::Feed
                        | opendc_data::defs::Medium::Feeder
                        | opendc_data::defs::Medium::Cord
                )
            );
            if link.mount == Some(mount) && power == (carries == TrayCarries::Power) {
                for &tile in &link.route {
                    *used.entry(tile).or_default() += 1;
                }
            }
        }
        used
    }

    /// The shortest way from one tile to another along trays of one kind with
    /// room, through each tile of `via` in turn.
    pub fn route(
        &self,
        registry: &Registry,
        campus: &Campus,
        carries: TrayCarries,
        from: Tile,
        to: Tile,
        via: &[Tile],
    ) -> Result<Route, RouteProblem> {
        let mut best: Option<Route> = None;
        let mut problem = None;
        for (index, mount) in [TrayMount::Overhead, TrayMount::Underfloor]
            .into_iter()
            .enumerate()
        {
            match self.route_in(registry, campus, carries, mount, from, to, via) {
                Ok((tiles, steps)) => {
                    let along = steps * TILE_DM;
                    let length_dm = along + 2 * DROP_DM[index] + SLACK_DM;
                    if best.as_ref().is_none_or(|b| length_dm < b.length_dm) {
                        best = Some(Route {
                            tiles,
                            mount,
                            length_dm,
                        });
                    }
                }
                // Say what is wrong with the sort of tray that gets closest.
                Err(found) => {
                    let better = |old: RouteProblem| {
                        let rank = |p: RouteProblem| match p {
                            RouteProblem::Full(_) => 0,
                            RouteProblem::Gap(_) => 1,
                            RouteProblem::NoTray(_) => 2,
                        };
                        rank(found) < rank(old)
                    };
                    if problem.is_none_or(better) {
                        problem = Some(found);
                    }
                }
            }
        }
        best.ok_or_else(|| problem.unwrap_or(RouteProblem::NoTray(from)))
    }

    #[allow(clippy::too_many_arguments)]
    fn route_in(
        &self,
        registry: &Registry,
        campus: &Campus,
        carries: TrayCarries,
        mount: TrayMount,
        from: Tile,
        to: Tile,
        via: &[Tile],
    ) -> Result<(Vec<Tile>, u32), RouteProblem> {
        let used = self.tray_use(registry, carries, mount);
        let capacity = |tile: Tile| {
            let slot = TraySlot {
                tile,
                mount,
                carries,
            };
            let tray = campus.tray(slot)?;
            registry
                .tray
                .get(&tray.kind)
                .map(|t| u32::from(t.spec.capacity))
        };
        let there = |tile: Tile| capacity(tile).is_some();
        let roomy =
            |tile: Tile| capacity(tile).is_some_and(|c| used.get(&tile).copied().unwrap_or(0) < c);
        let stops: Vec<Tile> = std::iter::once(from)
            .chain(via.iter().copied().take(MAX_VIA))
            .chain([to])
            .collect();
        for &stop in &stops {
            if !there(stop) {
                return Err(RouteProblem::NoTray(stop));
            }
            if !roomy(stop) {
                return Err(RouteProblem::Full(stop));
            }
        }
        let mut tiles = vec![from];
        for pair in stops.windows(2) {
            match search(pair[0], pair[1], roomy) {
                Ok(path) => tiles.extend_from_slice(&path[1..]),
                // Would it get through if there were room?
                Err(closest) => {
                    return Err(match search(pair[0], pair[1], there) {
                        Ok(path) => RouteProblem::Full(
                            path.into_iter().find(|&t| !roomy(t)).unwrap_or(closest),
                        ),
                        Err(closest) => RouteProblem::Gap(closest),
                    });
                }
            }
        }
        // A cable forced back over its own tracks takes room only once.
        let steps = tiles.len() as u32 - 1;
        let mut seen = BTreeSet::new();
        tiles.retain(|&t| seen.insert(t));
        Ok((tiles, steps))
    }
}
