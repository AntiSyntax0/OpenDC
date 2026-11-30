//! Which cooling units run: each can be on, stand by or be off. One standing
//! by starts when it is called for, so that a room or a water loop has a
//! spare. See docs/COOLING.md.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::Registry;
use opendc_data::defs::CoolingRole;
use opendc_data::geom::Tile;
use serde::{Deserialize, Serialize};

use super::cooling::{room_of, rooms};
use super::{Gear, Plant, Sort, UnitState, care};
use crate::campus::Campus;
use crate::{CommandError as E, Complexity};

/// What a unit standing by draws, in percent of its most.
const STANDBY_DRAW: u32 = 3;
/// A unit standing by starts when its room is this far above what it is held
/// to,
const CALL_ABOVE: i32 = 3_000;
/// and goes back to waiting once it is no further above than this.
const REST_BELOW: i32 = 1_000;
/// Units take turns this many days apart.
pub const ROTATE_DAYS: u64 = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunMode {
    #[default]
    On,
    Standby,
    Off,
}

impl RunMode {
    pub const ALL: [Self; 3] = [Self::On, Self::Standby, Self::Off];
}

/// Whether a unit of this role can wait as a spare.
pub fn may_stand_by(role: CoolingRole) -> bool {
    use CoolingRole as R;
    let air = role.moves_air() && !matches!(role, R::Humidifier | R::Dehumidifier);
    air || matches!(
        role,
        R::Pump | R::Chiller | R::WaterChiller | R::Tower | R::DryCooler | R::Cdu
    )
}

/// Whether a unit has stopped through no wish of its owner.
fn failed(gear: &Gear) -> bool {
    matches!(
        gear.climate.state,
        UnitState::NoPower | UnitState::NoLines | UnitState::NoFlow | UnitState::Broken
    )
}

impl Plant {
    /// Whether a unit is switched off, or waits to be called for.
    pub fn resting(gear: &Gear) -> bool {
        match gear.mode {
            RunMode::On => false,
            RunMode::Standby => !gear.climate.called,
            RunMode::Off => true,
        }
    }

    /// What is left of what a cooling unit can do, in percent, with its wear
    /// and faults.
    pub fn output_percent(registry: &Registry, gear: &Gear) -> u32 {
        let Some(sort) = Self::care_sort(registry, gear) else {
            return 100;
        };
        if !sort.wears() {
            return 100;
        }
        let care = &gear.care;
        if care.broken || (sort == Sort::Pump && care.faulty) {
            return 0;
        }
        let worn = care::worn_output(care.wear);
        if care.faulty {
            worn * care::FAULTY_PERCENT / 100
        } else {
            worn
        }
    }

    pub(crate) fn set_run_mode(
        &mut self,
        registry: &Registry,
        id: u32,
        mode: RunMode,
    ) -> Result<(), E> {
        let gear = self.item(id).ok_or(E::NoSuchGear)?;
        let role = Self::cooler_of(registry, gear)
            .map(|u| u.role)
            .filter(|r| r.takes_power())
            .ok_or(E::NothingToDo)?;
        if mode == RunMode::Standby && !may_stand_by(role) {
            return Err(E::CannotStandBy);
        }
        if gear.mode == mode {
            return Err(E::NothingToDo);
        }
        if let Some(gear) = self.gear.get_mut(&id) {
            gear.mode = mode;
            gear.climate.called = false;
        }
        Ok(())
    }

    /// Whether the units of the room that a tile is in take turns at resting.
    pub fn rotates(&self, room: &[Tile]) -> bool {
        room.iter().any(|t| self.rotating.contains(t))
    }

    pub(crate) fn set_rotation(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        tile: Tile,
        on: bool,
        level: Complexity,
    ) -> Result<(), E> {
        if level != Complexity::Expert {
            return Err(E::NeedsExpertCooling);
        }
        let room = room_of(registry, campus, tile);
        if room.is_empty() {
            return Err(E::NeedsFloor);
        }
        if self.rotates(&room) == on {
            return Err(E::NothingToDo);
        }
        for tile in room {
            if on {
                self.rotating.insert(tile);
            } else {
                self.rotating.remove(&tile);
            }
        }
        Ok(())
    }

    /// In each room where units take turns, the most worn of a kind at work
    /// changes places with the least worn of that kind standing by.
    pub(crate) fn take_turns(&mut self, registry: &Registry, campus: &Campus) {
        if self.rotating.is_empty() {
            return;
        }
        let mut swaps = Vec::new();
        for room in rooms(registry, campus) {
            if !self.rotates(&room) {
                continue;
            }
            let inside: BTreeSet<Tile> = room.into_iter().collect();
            // The most worn at work and the least worn waiting, of each kind.
            let mut kinds: BTreeMap<CoolingRole, [Option<(u32, u32)>; 2]> = BTreeMap::new();
            for (id, gear) in self.gear().filter(|(_, g)| g.installed) {
                let Some(unit) = Self::cooler_of(registry, gear) else {
                    continue;
                };
                if !self.tile_of(id).is_some_and(|t| inside.contains(&t)) || gear.care.broken {
                    continue;
                }
                let [work, wait] = kinds.entry(unit.role).or_default();
                let wear = gear.care.wear;
                match gear.mode {
                    RunMode::On if work.is_none_or(|(w, _)| wear > w) => *work = Some((wear, id)),
                    RunMode::Standby if wait.is_none_or(|(w, _)| wear < w) => {
                        *wait = Some((wear, id));
                    }
                    _ => {}
                }
            }
            for [work, wait] in kinds.into_values() {
                if let (Some((worn, on)), Some((rested, waiting))) = (work, wait)
                    && worn > rested
                {
                    swaps.push((on, waiting));
                }
            }
        }
        for (on, waiting) in swaps {
            for (id, mode) in [(on, RunMode::Standby), (waiting, RunMode::On)] {
                if let Some(gear) = self.gear.get_mut(&id) {
                    gear.mode = mode;
                    gear.climate.called = false;
                }
            }
        }
    }

    /// Starts the units standing by that are called for: where another of
    /// theirs has failed, or the room is too warm.
    pub(super) fn call_standbys(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        level: Complexity,
    ) {
        let waiting: Vec<(u32, CoolingRole)> = self
            .gear()
            .filter(|(_, g)| g.installed && g.mode == RunMode::Standby)
            .filter_map(|(id, g)| Some((id, Self::cooler_of(registry, g)?.role)))
            .collect();
        if waiting.is_empty() {
            return;
        }
        let groups = self.pipe_groups(true);
        let mut called = Vec::new();
        for (id, role) in waiting {
            let like = |other: u32, same: &dyn Fn(CoolingRole) -> bool| {
                other != id
                    && self.item(other).is_some_and(|g| {
                        g.installed
                            && g.mode == RunMode::On
                            && failed(g)
                            && Self::cooler_of(registry, g).is_some_and(|u| same(u.role))
                    })
            };
            let air = role.moves_air();
            let wanted = if air {
                let room: BTreeSet<Tile> = self
                    .tile_of(id)
                    .map(|t| room_of(registry, campus, t))
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
                let peer_failed = self.gear().any(|(other, _)| {
                    self.tile_of(other).is_some_and(|t| room.contains(&t))
                        && like(other, &|r| may_stand_by(r) && r.moves_air())
                });
                let tiles: Vec<Tile> = room.iter().copied().collect();
                let set = self.setpoint(&tiles, level).temperature;
                let gear = self.item(id);
                let warm = gear.is_some_and(|g| {
                    let above = if g.climate.called {
                        REST_BELOW
                    } else {
                        CALL_ABOVE
                    };
                    g.climate.inlet > set + above
                });
                peer_failed || warm
            } else {
                groups
                    .iter()
                    .filter(|group| group.contains(&id))
                    .any(|group| group.iter().any(|&other| like(other, &|r| r == role)))
            };
            called.push((id, wanted));
        }
        for (id, wanted) in called {
            if let Some(gear) = self.gear.get_mut(&id) {
                gear.climate.called = wanted;
            }
        }
    }

    /// Puts on every cooling unit what its mode and its condition make of the
    /// minute's work, and counts the minutes that each has worked.
    pub(super) fn note_condition(&mut self, registry: &Registry) {
        let ids: Vec<u32> = self.gear.keys().copied().collect();
        for id in ids {
            let Some(gear) = self.gear.get(&id).filter(|g| g.installed) else {
                continue;
            };
            let Some(unit) = Self::cooler_of(registry, gear).filter(|u| u.role.takes_power())
            else {
                continue;
            };
            let (power_w, role) = (unit.power_w, unit.role);
            let (mode, resting) = (gear.mode, Self::resting(gear));
            let stopped = Self::output_percent(registry, gear) == 0;
            let draw = care::worn_draw(gear.care.wear);
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let climate = &mut gear.climate;
            if resting || stopped {
                climate.cooling_w = 0;
                climate.load = 0;
                (climate.state, climate.draw_w) = match mode {
                    RunMode::Off => (UnitState::Off, 0),
                    _ if stopped => (UnitState::Broken, 0),
                    _ => (UnitState::Standby, power_w * STANDBY_DRAW / 100),
                };
            } else {
                // Humidifiers are settled by the hour: see `step_humidity`.
                if !matches!(role, CoolingRole::Humidifier | CoolingRole::Dehumidifier) {
                    climate.draw_w = (climate.draw_w * draw / 100).min(power_w);
                }
                if climate.load > 0 {
                    climate.ran = climate.ran.saturating_add(1);
                }
            }
        }
    }
}
