//! Liquid cooling: cold plates on processors, rack manifolds fed by coolant
//! units, and rear doors that cool a rack's air as it leaves. See
//! docs/COOLING.md.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::{CoolingRole, CoolingUnit};
use opendc_data::{Id, Registry};

use super::{Gear, Kind, Place, Plant, PowerFlow, UnitState};
use crate::CommandError as E;
use opendc_data::defs::SlotKind;

/// The share of a server's heat that its cold plates give to the coolant, in
/// percent. The rest goes into the air as usual.
pub const PLATE_PERCENT: u64 = 70;
/// How much warmer than its air a machine with cold plates runs when no
/// coolant comes: enough to switch it off.
pub(super) const DRY_PLATE_HEAT: i32 = 40_000;
/// What a coolant unit draws with nothing to do, in percent of its most.
const IDLE: u64 = 10;

/// Whether a server has cold plates.
pub fn has_cold_plates(registry: &Registry, kind: &Kind) -> bool {
    coolers(registry, kind).any(|c| c.liquid)
}

/// How much warmer than its air a machine feels it, for want of a better
/// heatsink.
pub(super) fn runs_warm(registry: &Registry, kind: &Kind) -> i32 {
    coolers(registry, kind)
        .map(|c| i32::try_from(c.runs_warm_mk).unwrap_or(0))
        .max()
        .unwrap_or(0)
}

fn coolers<'a>(
    registry: &'a Registry,
    kind: &'a Kind,
) -> impl Iterator<Item = &'a opendc_data::defs::Cooler> {
    let design = match kind {
        Kind::Server { design, .. } => Some(design),
        _ => None,
    };
    design
        .into_iter()
        .flat_map(|d| d.parts())
        .filter(|f| f.slot.kind == SlotKind::Cooler)
        .filter_map(|f| registry.cooler.get(&f.part).map(|c| &c.spec.item))
}

/// Whether pipes may join two units of these roles. A manifold takes its
/// hoses from a coolant unit, and a rear door takes the loop's own water.
pub(super) fn may_be_piped(a: CoolingRole, b: CoolingRole) -> bool {
    use CoolingRole as R;
    let allowed = |one: R, other: R| match one {
        R::Manifold => other == R::Cdu,
        R::RearDoor => matches!(
            other,
            R::Pump | R::Chiller | R::WaterChiller | R::Tower | R::DryCooler
        ),
        _ => true,
    };
    allowed(a, b) && allowed(b, a)
}

/// Where the heat of the machines in racks goes in one minute.
#[derive(Debug, Default)]
pub(super) struct RackWater {
    /// What each rack's heat into the air is less by.
    pub taken: BTreeMap<u32, u64>,
    /// The racks whose manifolds have coolant.
    pub wet: BTreeSet<u32>,
    /// What each coolant unit and rear door was asked for and took, in watts.
    pub users: BTreeMap<u32, (u64, u64)>,
}

impl Plant {
    /// The piece of water equipment that a piece of gear is: a unit by
    /// itself, or what is fitted to a rack.
    pub fn water_unit<'a>(registry: &'a Registry, gear: &Gear) -> Option<&'a CoolingUnit> {
        match &gear.kind {
            Kind::Rack(_) => {
                let part = gear.fitting.as_ref()?;
                registry.cooling_unit.get(part).map(|e| &e.spec.item)
            }
            _ => Self::cooler_of(registry, gear),
        }
        .filter(|u| u.role.on_water_loop())
    }

    /// Whether a unit on a loop has what it needs of its own to work: power,
    /// where it takes any.
    pub(super) fn water_live(&self, flow: &PowerFlow, id: u32, unit: &CoolingUnit) -> bool {
        let able = |g: &Gear| {
            // A fitting on a rack has no switch of its own and does not wear.
            matches!(g.kind, Kind::Rack(_))
                || !Self::resting(g)
                    && !g.care.broken
                    && !(unit.role == CoolingRole::Pump && g.care.faulty)
        };
        self.item(id).is_some_and(able)
            && (!unit.role.takes_power() || flow.coolers.get(&id).is_some_and(|c| c.live))
    }

    /// Fits a manifold or a rear door to a rack, or takes it off.
    pub(crate) fn set_rack_water(
        &mut self,
        registry: &Registry,
        rack: u32,
        part: Option<&Id>,
    ) -> Result<(), E> {
        if let Some(part) = part {
            let unit = &registry
                .cooling_unit
                .get(part)
                .ok_or(E::UnknownItem)?
                .spec
                .item;
            require(unit.role.fits_a_rack(), E::UnknownItem)?;
            require(unit.regions.contains(&self.region), E::WrongRegion)?;
        }
        let gear = self.gear.get(&rack).ok_or(E::NoSuchGear)?;
        require(matches!(gear.kind, Kind::Rack(_)), E::NeedsRack)?;
        require(gear.place != Place::Store, E::NotMounted)?;
        require(gear.fitting.as_ref() != part, E::NothingToDo)?;
        require(self.pipe_ports_used(rack) == (0, 0), E::RackStillPiped)?;
        if let Some(gear) = self.gear.get_mut(&rack) {
            gear.fitting = part.cloned();
            gear.climate.cooling_w = 0;
            gear.climate.wanted = 0;
            gear.climate.state = UnitState::Idle;
        }
        Ok(())
    }

    /// Settles what the water takes of the heat of the machines in racks.
    /// `limits` is the most that each unit on a working loop can take away.
    pub(super) fn rack_water(
        &self,
        registry: &Registry,
        flow: &PowerFlow,
        limits: &BTreeMap<u32, u64>,
    ) -> RackWater {
        let mut heat: BTreeMap<u32, u64> = BTreeMap::new();
        let mut plated: BTreeMap<u32, u64> = BTreeMap::new();
        for (&id, load) in &flow.devices {
            let (Some(rack), Some(gear)) = (self.rack_of(id), self.item(id)) else {
                continue;
            };
            *heat.entry(rack).or_default() += u64::from(load.watts);
            if has_cold_plates(registry, &gear.kind) {
                *plated.entry(rack).or_default() += u64::from(load.watts) * PLATE_PERCENT / 100;
            }
        }
        let mut found = RackWater::default();
        // The coolant unit that each manifold hangs from.
        let mut fed: BTreeMap<u32, u32> = BTreeMap::new();
        for ((a, b), pipes) in self.pipe_joints(true) {
            if pipes != (true, true) {
                continue;
            }
            for (rack, cdu) in [(a, b), (b, a)] {
                let role = |id| {
                    self.item(id)
                        .and_then(|g| Self::water_unit(registry, g))
                        .map(|u| u.role)
                };
                if role(rack) == Some(CoolingRole::Manifold)
                    && limits.get(&cdu).is_some_and(|&w| w > 0)
                {
                    fed.insert(rack, cdu);
                }
            }
        }
        for (&rack, &cdu) in &fed {
            found.wet.insert(rack);
            found.users.entry(cdu).or_default().0 += plated.get(&rack).copied().unwrap_or(0);
        }
        // What a coolant unit cannot carry stays in the air.
        for (&rack, &cdu) in &fed {
            let asked = plated.get(&rack).copied().unwrap_or(0);
            let all = found.users[&cdu].0;
            let can = limits.get(&cdu).copied().unwrap_or(0);
            let taken = if all > can {
                asked * can / all.max(1)
            } else {
                asked
            };
            found.taken.insert(rack, taken);
            if let Some(user) = found.users.get_mut(&cdu) {
                user.1 += taken;
            }
        }
        // A rear door takes what it can of all that comes out of its rack.
        for (id, gear) in self.gear() {
            let door =
                Self::water_unit(registry, gear).is_some_and(|u| u.role == CoolingRole::RearDoor);
            if !door {
                continue;
            }
            let asked = heat.get(&id).copied().unwrap_or(0);
            let taken = asked.min(limits.get(&id).copied().unwrap_or(0));
            found.taken.insert(id, taken);
            found.users.insert(id, (asked, taken));
        }
        found
    }

    /// Notes on coolant units, rear doors and manifolds what they did in a
    /// minute.
    pub(super) fn note_rack_water(
        &mut self,
        registry: &Registry,
        flow: &PowerFlow,
        limits: &BTreeMap<u32, u64>,
        water: &RackWater,
    ) {
        let piped: BTreeSet<u32> = self.pipe_groups(true).into_iter().flatten().collect();
        let ids: Vec<u32> = self.gear.keys().copied().collect();
        for id in ids {
            let Some(gear) = self.gear.get(&id) else {
                continue;
            };
            let Some(unit) = Self::water_unit(registry, gear).filter(|u| {
                matches!(
                    u.role,
                    CoolingRole::Cdu | CoolingRole::RearDoor | CoolingRole::Manifold
                )
            }) else {
                continue;
            };
            let (role, rated, power_w) = (unit.role, u64::from(unit.cooling_w), unit.power_w);
            let powered = self.water_live(flow, id, unit);
            let (asked, taken) = if role == CoolingRole::Manifold {
                let taken = water.taken.get(&id).copied().unwrap_or(0);
                (taken, taken)
            } else {
                water.users.get(&id).copied().unwrap_or((0, 0))
            };
            let flowing = if role == CoolingRole::Manifold {
                water.wet.contains(&id)
            } else {
                limits.get(&id).is_some_and(|&w| w > 0)
            };
            let wanted = (asked * 100 / rated.max(1)).min(100);
            let busy = (taken * 100 / rated.max(1)).min(100);
            let state = if !gear.installed {
                UnitState::Idle
            } else if !powered {
                UnitState::NoPower
            } else if !piped.contains(&id) {
                UnitState::NoLines
            } else if !flowing {
                UnitState::NoFlow
            } else if asked > taken {
                UnitState::Full
            } else if taken > 0 {
                UnitState::Working
            } else {
                UnitState::Idle
            };
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            gear.climate.state = state;
            // What a manifold carries is counted at its coolant unit.
            if role == CoolingRole::Manifold {
                (gear.climate.cooling_w, gear.climate.wanted) = (0, 0);
                continue;
            }
            gear.climate.cooling_w = u32::try_from(taken).unwrap_or(u32::MAX);
            gear.climate.wanted = if powered { wanted as u8 } else { 0 };
            gear.climate.load = busy as u8;
            gear.climate.draw_w = if gear.installed && powered {
                (u64::from(power_w) * busy.max(IDLE) / 100) as u32
            } else {
                0
            };
        }
    }
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}
