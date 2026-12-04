//! Heat and what takes it away. Every indoor tile has air of its own
//! temperature, which equipment warms, which passes to the tiles around it and
//! through the building's walls and roof, and which fans and air conditioners
//! cool. Temperatures are in thousandths of a degree Celsius. The values are
//! simplified: see docs/COOLING.md.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::{Breaker, CoolingRole, CoolingUnit, UnitRole};
use opendc_data::geom::{Edge, Tile};
use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::edit::{FEEDER_SLACK_DM, solid_wall};
use super::{DeviceState, End, Facing, Gear, Kind, Place, Plant, PowerFlow};
use crate::campus::Campus;
use crate::{CommandError as E, Complexity, TICKS_PER_DAY};

/// Air in a tile that has just been built.
pub const NEW_AIR: i32 = 22_000;
/// The building's own heating lets no room get colder than this.
const FROST_GUARD: i32 = 18_000;
/// No unit blows air colder than this.
const COLDEST_SUPPLY: i32 = 16_000;
/// Air conditioners start to work above the temperature their room is set to,
/// fans a little below it, and both work flat out this many degrees above
/// where they start.
const FAN_BELOW: i32 = 1_000;
const FULL_ABOVE: i32 = 3_000;
/// Above this outside, what gives heat to the air loses this much for each
/// degree, in percent, down to half.
const DERATE_FROM: i32 = 32_000;
const DERATE_PERCENT: i32 = 2;
/// What a unit draws with nothing to do, in percent of its most.
const IDLE_PERCENT: u32 = 10;
/// How far a unit's air reaches, in tiles walked.
const REACH: u32 = 2;

/// Each minute is worked out in this many steps.
const SUBSTEPS: u32 = 4;
/// What a heat flow in milliwatts is divided by to get a step's change in
/// thousandths of a degree: 60 kJ for each degree of a tile, over 15 s.
const MASS: i64 = 4_000;

/// Heat passed between tiles, in watts for each degree.
const OPEN_AIR: i64 = 500;
/// Racks are in the way of the air.
const PAST_RACK: i64 = 120;
const THROUGH_RACK: i64 = 40;
/// An open frame hinders air far less.
const PAST_FRAME: i64 = 300;
const THROUGH_FRAME: i64 = 200;
const INSIDE_DOOR: i64 = 100;
const INSIDE_WALL: i64 = 4;
const OUTSIDE_OPEN: i64 = 60;
const OUTSIDE_DOOR: i64 = 8;
const OUTSIDE_WALL: i64 = 2;
/// Through the roof over each tile, in thousandths of a watt for each degree.
const ROOF_MW: i64 = 600;

/// Air that goes round a rack from its back to its front, in percent: with
/// every space closed, and the most that empty spaces add.
const RECIRC_SEALED: u32 = 3;
const RECIRC_BASE: u32 = 5;
const RECIRC_EMPTY: u32 = 35;
/// Round an open frame much more of the hot air comes, blanked or not.
const RECIRC_OPEN: u32 = 20;
const RECIRC_OPEN_BLANKED: u32 = 18;
/// What a unit blows is taken to be this cold in sharing it out: the warmer a
/// tile's air, the more of the unit it takes.
const SHARE_FROM: i32 = 14_000;
/// What a blanking panel costs for each rack unit, in whole units of money.
pub const BLANKING_PRICE: i64 = 8;

/// The inlet temperatures at which equipment complains, runs its fans fast,
/// slows down and switches off,
pub const WARM_FROM: i32 = 27_000;
pub const FANS_FROM: i32 = 32_000;
pub const THROTTLE_FROM: i32 = 37_000;
pub const OFF_FROM: i32 = 42_000;
/// and below which one that switched off comes back.
pub const ON_AGAIN_BELOW: i32 = 35_000;
/// A stage is left once the air is this much cooler than where it starts.
const SLACK: i32 = 500;
/// Fast fans add this much to what a machine draws, in percent.
pub const FAN_EXTRA_PERCENT: u32 = 10;

/// How a machine fares with the air it takes in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HeatStage {
    #[default]
    Fine,
    Warm,
    FastFans,
    Throttled,
    /// Switched off to save itself.
    Off,
}

impl HeatStage {
    /// The stage at an inlet temperature, coming from this one.
    pub fn next(self, inlet: i32) -> Self {
        if self == Self::Off && inlet >= ON_AGAIN_BELOW {
            return Self::Off;
        }
        let at = |slack: i32| match inlet + slack {
            t if t > OFF_FROM => Self::Off,
            t if t > THROTTLE_FROM => Self::Throttled,
            t if t > FANS_FROM => Self::FastFans,
            t if t > WARM_FROM => Self::Warm,
            _ => Self::Fine,
        };
        let rising = at(0);
        if rising >= self || self == Self::Off {
            rising
        } else {
            at(SLACK).min(self)
        }
    }
}

/// What a room is held to: a temperature and a relative humidity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setpoint {
    /// In thousandths of a degree.
    pub temperature: i32,
    /// In percent.
    pub humidity: u8,
}

/// The temperatures and humidities that may be asked for by hand.
pub const SET_TEMPERATURES: std::ops::RangeInclusive<i32> = 18_000..=30_000;
pub const SET_HUMIDITIES: std::ops::RangeInclusive<u8> = 25..=75;

/// What every room is held to at the technician level, and any room that has
/// not been set.
pub const AUTOMATIC: Setpoint = Setpoint {
    temperature: 22_000,
    humidity: 50,
};

/// The engineer's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomPreset {
    Cold,
    Colder,
    Coldest,
}

impl RoomPreset {
    pub const ALL: [Self; 3] = [Self::Cold, Self::Colder, Self::Coldest];

    pub const fn setpoint(self) -> Setpoint {
        let (temperature, humidity) = match self {
            Self::Cold => (24_000, 55),
            Self::Colder => (21_000, 50),
            Self::Coldest => (18_000, 45),
        };
        Setpoint {
            temperature,
            humidity,
        }
    }
}

/// How a room has been set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomClimate {
    Preset(RoomPreset),
    Exact(Setpoint),
}

impl RoomClimate {
    pub const fn setpoint(self) -> Setpoint {
        match self {
            Self::Preset(preset) => preset.setpoint(),
            Self::Exact(setpoint) => setpoint,
        }
    }

    /// The choice nearest to this, for an engineer who takes over a room.
    pub fn nearest_preset(self) -> RoomPreset {
        let wanted = self.setpoint().temperature;
        let far = |p: &RoomPreset| p.setpoint().temperature.abs_diff(wanted);
        RoomPreset::ALL
            .into_iter()
            .min_by_key(far)
            .unwrap_or(RoomPreset::Cold)
    }
}

/// Whether an edge parts one room from another: any wall or door, but not the
/// curtains and panels of containment.
fn parts_rooms(registry: &Registry, campus: &Campus, edge: Edge) -> bool {
    campus.wall(edge).is_some_and(|w| {
        w.todo == 0
            && !registry
                .wall
                .get(&w.kind)
                .is_some_and(|k| k.spec.containment)
    })
}

/// The tiles of the room that a tile is in, in order. Empty outdoors.
pub fn room_of(registry: &Registry, campus: &Campus, tile: Tile) -> Vec<Tile> {
    if campus.floor(tile).is_none() {
        return Vec::new();
    }
    let mut seen = BTreeSet::from([tile]);
    let mut queue = vec![tile];
    while let Some(from) = queue.pop() {
        for side in Facing::ALL {
            let to = neighbor(from, side);
            if campus.floor(to).is_some()
                && !parts_rooms(registry, campus, side.edge_of(from))
                && seen.insert(to)
            {
                queue.push(to);
            }
        }
    }
    seen.into_iter().collect()
}

/// Every room, in the order of their first tiles.
pub fn rooms(registry: &Registry, campus: &Campus) -> Vec<Vec<Tile>> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for (tile, _) in campus.floors() {
        if !seen.contains(&tile) {
            let room = room_of(registry, campus, tile);
            seen.extend(room.iter().copied());
            found.push(room);
        }
    }
    found
}

/// What a fan or air conditioner is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitState {
    /// Not yet looked at, or a condenser, which only serves.
    #[default]
    Idle,
    Working,
    /// Working flat out.
    Full,
    NoPower,
    /// No lines to a condenser, or not piped to anything.
    NoLines,
    /// On a water loop that has no pump at work, or nothing to make the water
    /// cold.
    NoFlow,
    /// A cooling tower with no water to use.
    NoWater,
    /// A unit that has failed.
    Broken,
    /// Waiting to be called for.
    Standby,
    /// Switched off.
    Off,
}

/// What a piece of gear has to do with heat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearClimate {
    /// The air a server or switch takes in, or that a unit senses.
    pub inlet: i32,
    pub stage: HeatStage,
    /// Minutes above the fan stage today and the day before, which wear
    /// drives.
    pub hot_today: u16,
    pub hot_yesterday: u16,
    /// A fan or unit: the heat it takes away, in watts,
    pub cooling_w: u32,
    /// what it draws,
    pub draw_w: u32,
    /// how hard it works, in percent,
    pub load: u8,
    pub state: UnitState,
    /// A rack: whether blanking panels close its empty spaces.
    pub blanked: bool,
    /// How much of what it can do a unit was asked for, in percent.
    #[serde(default)]
    pub wanted: u8,
    /// A server with cold plates that no coolant reaches.
    #[serde(default)]
    pub dry_plate: bool,
    /// Minutes a machine sat in air too dry or too damp, today and the day
    /// before.
    #[serde(default)]
    pub damp_today: u16,
    #[serde(default)]
    pub damp_yesterday: u16,
    /// A unit standing by that has been called for,
    #[serde(default)]
    pub called: bool,
    /// and the minutes a unit has worked today.
    #[serde(default)]
    pub ran: u16,
}

/// What a compressor must put in to hold a room at a temperature, in percent
/// of what it takes for the usual one: three more for each degree colder.
fn compressor_effort(set: i32) -> u32 {
    (100 + (AUTOMATIC.temperature - set) * 3 / 1000).clamp(70, 130) as u32
}

/// The times of day at which it is coldest and warmest outdoors.
pub const COLDEST_MINUTE: u32 = 5 * 60;
pub const WARMEST_MINUTE: u32 = 15 * 60;

/// The temperature outside at a time of day, going by the monthly means and
/// the swing between night and afternoon.
pub fn outside_temperature(registry: &Registry, region: &Id, date: Date, minute: u32) -> i32 {
    match registry.region.get(region).map(|r| &r.spec.climate) {
        Some(climate) => temperature_in(climate, date, minute),
        None => NEW_AIR,
    }
}

/// The same for a given climate.
pub fn temperature_in(climate: &opendc_data::defs::Weather, date: Date, minute: u32) -> i32 {
    // The mean is the month's in its middle, and between two months' else.
    let month = usize::from(date.month().clamp(1, 12)) - 1;
    let day = i32::from(date.day());
    let (other, from_middle) = if day < 15 {
        ((month + 11) % 12, 15 - day)
    } else {
        ((month + 1) % 12, day - 15)
    };
    let tenths = |m: usize| i32::from(climate.month_tenths[m]);
    let mean = tenths(month) * 100 + (tenths(other) - tenths(month)) * 100 * from_middle / 30;
    // Coldest at five in the morning, warmest at three in the afternoon.
    let swing = i32::from(climate.swing_tenths) * 100;
    let since_coldest = ((minute + TICKS_PER_DAY - 300) % TICKS_PER_DAY) as i32;
    let daily = if since_coldest <= 600 {
        -swing + 2 * swing * since_coldest / 600
    } else {
        swing - 2 * swing * (since_coldest - 600) / 840
    };
    mean + daily
}

/// What flows between two places that an edge separates, in watts for each
/// degree. `outdoors` says that one of the two is outside.
fn through(registry: &Registry, campus: &Campus, edge: Edge, outdoors: bool) -> i64 {
    let Some(wall) = campus.wall(edge).filter(|w| w.todo == 0) else {
        return if outdoors { OUTSIDE_OPEN } else { OPEN_AIR };
    };
    let own = registry
        .wall
        .get(&wall.kind)
        .and_then(|k| k.spec.air_w_per_k)
        .map(i64::from);
    match (own, outdoors, wall.door) {
        (Some(own), false, _) => own,
        (Some(own), true, _) => own.min(OUTSIDE_OPEN),
        (None, false, true) => INSIDE_DOOR,
        (None, false, false) => INSIDE_WALL,
        (None, true, true) => OUTSIDE_DOOR,
        (None, true, false) => OUTSIDE_WALL,
    }
}

fn neighbor((x, y): Tile, side: Facing) -> Tile {
    let (dx, dy) = side.step();
    (x + dx, y + dy)
}

/// The indoor tiles that a unit's air gets to from a tile: a short walk with
/// no wall of any sort in the way.
fn reach(campus: &Campus, from: Tile) -> Vec<Tile> {
    let mut found = vec![from];
    let mut front = vec![from];
    for _ in 0..REACH {
        let mut next = Vec::new();
        for tile in front {
            for side in Facing::ALL {
                let to = neighbor(tile, side);
                if campus.floor(to).is_some()
                    && campus.wall(side.edge_of(tile)).is_none()
                    && !found.contains(&to)
                {
                    found.push(to);
                    next.push(to);
                }
            }
        }
        front = next;
    }
    found
}

/// The perforated tiles that share the space under a raised floor with a tile.
/// The air gets under curtains and panels but not under walls.
fn vents(registry: &Registry, campus: &Campus, from: Tile) -> Vec<Tile> {
    let raised = |t: Tile| campus.floor(t).is_some_and(|f| f.raised);
    if !raised(from) {
        return Vec::new();
    }
    let mut seen = BTreeSet::from([from]);
    let mut queue = vec![from];
    let mut found = Vec::new();
    while let Some(tile) = queue.pop() {
        let perforated = campus.floor(tile).is_some_and(|f| {
            f.todo == 0
                && registry
                    .flooring
                    .get(&f.kind)
                    .is_some_and(|k| k.spec.perforated)
        });
        if perforated {
            found.push(tile);
        }
        for side in Facing::ALL {
            let to = neighbor(tile, side);
            let edge = side.edge_of(tile);
            let open = campus.wall(edge).is_none()
                || !solid_wall(registry, campus, edge)
                    && campus.wall(edge).is_some_and(|w| !w.door);
            if raised(to) && open && seen.insert(to) {
                queue.push(to);
            }
        }
    }
    found.sort_unstable();
    found
}

/// Whether a rack of this part is a closed cabinet.
fn enclosed(registry: &Registry, part: &Id) -> bool {
    registry
        .rack
        .get(part)
        .is_some_and(|r| r.spec.item.enclosed)
}

/// A fan or unit at work during a minute.
struct Worker {
    id: u32,
    role: CoolingRole,
    /// The temperature its room is held to.
    set: i32,
    /// Where it takes heat from, and where it senses the air.
    delivers: Vec<Tile>,
    around: Vec<Tile>,
    under_floor: bool,
    /// For a computer room unit: each of the tiles it delivers to, with how
    /// much of the unit it draws and how much of that does good. Empty for
    /// the others, which share alike.
    shares: Vec<(u32, u32, bool)>,
    /// The most it moves: watts, or for a fan watts for each degree.
    most: i64,
    powered: bool,
    lines: bool,
    moved: i64,
    wanted: i64,
    /// For what draws in outside air: how warm that comes in.
    supply: i32,
}

/// What a unit senses, from the air at the places around it and at those it
/// blows into.
fn sensed_by<T: Copy>(
    worker: &Worker,
    around: &[T],
    delivers: &[T],
    air: impl Fn(T) -> i32,
) -> i32 {
    let mean = |places: &[T]| {
        let sum: i64 = places.iter().map(|&t| i64::from(air(t))).sum();
        (sum / places.len().max(1) as i64) as i32
    };
    let here = if worker.shares.is_empty() || worker.under_floor {
        mean(around)
    } else {
        // A computer room unit goes by all the air it reaches, what is near
        // counting for the most. What only a grille or a duct gets it to is
        // looked at apart, so that cool air round the unit does not hide a
        // hot room or aisle.
        let mut sums = [(0i64, 0i64); 2];
        for (&at, &(weight, percent, away)) in delivers.iter().zip(&worker.shares) {
            let weight = i64::from(weight * percent / 100);
            let (sum, weights) = &mut sums[usize::from(away)];
            *sum += i64::from(air(at)) * weight;
            *weights += weight;
        }
        sums.into_iter()
            .filter(|&(_, weights)| weights > 0)
            .map(|(sum, weights)| (sum / weights) as i32)
            .max()
            .unwrap_or_else(|| mean(around))
    };
    if worker.under_floor {
        // What blows through the floor should stay cool where it comes out as
        // well.
        here.max(mean(delivers) + FULL_ABOVE)
    } else {
        here
    }
}

/// The weather and the water, as cooling sees them during a minute.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Conditions {
    pub outside: i32,
    /// What the water line can bring in a minute, in millilitres.
    pub water_line_ml: u64,
}

/// What is left, in percent, of what gives its heat to the air outside.
pub fn derate(outside: i32) -> u64 {
    (100 - ((outside - DERATE_FROM).max(0) / 1000 * DERATE_PERCENT).min(50)) as u64
}

/// News about heat.
pub(crate) enum HeatNews {
    /// A machine has begun to run its fans fast.
    Hot(u32),
    /// A machine has switched off.
    Off(u32),
}

impl Plant {
    /// What a piece of gear is, if it cools.
    pub fn cooler_of<'a>(registry: &'a Registry, gear: &Gear) -> Option<&'a CoolingUnit> {
        match &gear.kind {
            Kind::Cooler(part) => registry.cooling_unit.get(part).map(|e| &e.spec.item),
            _ => None,
        }
    }

    /// The air on an indoor tile.
    pub fn air_at(&self, tile: Tile) -> i32 {
        self.air.get(&tile).copied().unwrap_or(NEW_AIR)
    }

    /// For tests: sets the air on a tile.
    #[doc(hidden)]
    pub fn set_air(&mut self, tile: Tile, air: i32) {
        self.air.insert(tile, air);
    }

    /// How the room with these tiles has been set, if it has. Where walls
    /// have since joined rooms set differently, the first tile's setting
    /// goes.
    pub fn room_climate(&self, room: &[Tile]) -> Option<RoomClimate> {
        room.iter().find_map(|t| self.room_climates.get(t).copied())
    }

    /// What the room with these tiles is held to.
    pub fn setpoint(&self, room: &[Tile], level: Complexity) -> Setpoint {
        match (level, self.room_climate(room)) {
            (Complexity::Technician, _) | (_, None) => AUTOMATIC,
            (Complexity::Engineer, Some(set)) => set.nearest_preset().setpoint(),
            (Complexity::Expert, Some(set)) => set.setpoint(),
        }
    }

    /// Sets the room that a tile is in. The engineer picks from the presets;
    /// the expert may also give the figures.
    pub(crate) fn set_room_climate(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        tile: Tile,
        climate: RoomClimate,
        level: Complexity,
    ) -> Result<(), E> {
        require(level != Complexity::Technician, E::ClimateIsAutomatic)?;
        if let RoomClimate::Exact(set) = climate {
            require(level == Complexity::Expert, E::NeedsExpertCooling)?;
            require(
                SET_TEMPERATURES.contains(&set.temperature)
                    && SET_HUMIDITIES.contains(&set.humidity),
                E::BadClimate,
            )?;
        }
        let room = room_of(registry, campus, tile);
        require(!room.is_empty(), E::NeedsFloor)?;
        require(self.room_climate(&room) != Some(climate), E::NothingToDo)?;
        for tile in room {
            self.room_climates.insert(tile, climate);
        }
        Ok(())
    }

    /// The warmest air indoors.
    pub fn warmest_air(&self) -> Option<i32> {
        self.air.values().copied().max()
    }

    /// Whether a fan or unit may go somewhere. `others` are the places that
    /// other gear takes.
    pub(super) fn check_cooler_spot(
        &self,
        registry: &Registry,
        campus: &Campus,
        part: &Id,
        place: Place,
        mut others: impl Iterator<Item = Place>,
    ) -> Result<(), E> {
        let unit = &registry
            .cooling_unit
            .get(part)
            .ok_or(E::UnknownItem)?
            .spec
            .item;
        require(unit.regions.contains(&self.region), E::WrongRegion)?;
        let mut others: Vec<Place> = others.by_ref().collect();
        let roof = |others: &mut Vec<Place>, tile: Tile| {
            require(
                campus.floor(tile).is_some_and(|f| f.todo == 0),
                E::NeedsFloor,
            )?;
            let taken = others
                .iter()
                .any(|p| matches!(p, Place::Roof { tile: t, .. } if *t == tile));
            require(!taken, E::SpaceTaken)
        };
        let stands = |others: &mut Vec<Place>, tile: Tile| {
            let taken = others.iter().any(|p| {
                matches!(p, Place::Floor { tile: t, .. } | Place::Yard { tile: t, .. }
                    if *t == tile)
            });
            require(!taken && campus.shelf(tile).is_none(), E::SpaceTaken)
        };
        let yard = |others: &mut Vec<Place>, tile: Tile| {
            require(campus.floor(tile).is_none(), E::NeedsYard)?;
            require(campus.may_build(tile), E::NeedsYard)?;
            require(campus.tree(tile).is_none(), E::NeedsYard)?;
            stands(others, tile)
        };
        match (unit.role, place) {
            (
                CoolingRole::ExhaustFan
                | CoolingRole::WallUnit
                | CoolingRole::IndoorUnit
                | CoolingRole::Evaporative,
                Place::Wall { tile, side },
            ) => {
                require(campus.floor(tile).is_some(), E::NeedsFloor)?;
                let edge = side.edge_of(tile);
                require(solid_wall(registry, campus, edge), E::NeedsWall)?;
                require(campus.hookup_at(edge).is_none(), E::HookupHere)?;
                // All but an indoor unit give their heat to what is behind.
                let outside = campus.floor(neighbor(tile, side)).is_none();
                require(
                    unit.role == CoolingRole::IndoorUnit || outside,
                    E::NeedsOutsideWall,
                )?;
                require(!others.contains(&place), E::SpaceTaken)
            }
            (
                CoolingRole::Crac
                | CoolingRole::Crah
                | CoolingRole::InRow
                | CoolingRole::InRowWater
                | CoolingRole::Cdu
                | CoolingRole::Humidifier
                | CoolingRole::Dehumidifier
                | CoolingRole::WaterChiller
                | CoolingRole::Pump,
                Place::Floor { tile, .. },
            ) => {
                require(campus.floor(tile).is_some(), E::NeedsFloor)?;
                stands(&mut others, tile)
            }
            (
                CoolingRole::Condenser
                | CoolingRole::Chiller
                | CoolingRole::Tower
                | CoolingRole::DryCooler,
                Place::Yard { tile, .. },
            ) if !unit.roof => yard(&mut others, tile),
            (CoolingRole::Pump | CoolingRole::WaterTank, Place::Yard { tile, .. }) => {
                yard(&mut others, tile)
            }
            (
                CoolingRole::Condenser
                | CoolingRole::Chiller
                | CoolingRole::Tower
                | CoolingRole::DryCooler
                | CoolingRole::Rooftop,
                Place::Roof { tile, .. },
            ) if unit.roof => roof(&mut others, tile),
            (role, _) => Err(match role {
                CoolingRole::ExhaustFan
                | CoolingRole::WallUnit
                | CoolingRole::IndoorUnit
                | CoolingRole::Evaporative => E::NeedsWall,
                CoolingRole::Crac
                | CoolingRole::Crah
                | CoolingRole::InRow
                | CoolingRole::InRowWater
                | CoolingRole::Cdu
                | CoolingRole::Humidifier
                | CoolingRole::Dehumidifier
                | CoolingRole::WaterChiller
                | CoolingRole::Pump => E::NeedsFloor,
                // Fitted to a rack, never put anywhere.
                CoolingRole::Manifold | CoolingRole::RearDoor => E::NeedsRack,
                CoolingRole::WaterTank => E::NeedsYard,
                _ if unit.roof => E::NeedsRoof,
                _ => E::NeedsYard,
            }),
        }
    }

    /// Whether lines may join an indoor unit to a place on a condenser.
    pub(super) fn check_lines(&self, registry: &Registry, indoor: &Gear, to: End) -> Result<(), E> {
        let needs = Self::cooler_of(registry, indoor).is_some_and(|u| u.role.needs_condenser());
        require(needs, E::PortsDoNotMatch)?;
        let End::Condenser { gear, port } = to else {
            return Err(E::PortsDoNotMatch);
        };
        let condenser = self.item(gear).ok_or(E::NoSuchGear)?;
        require(condenser.place != Place::Store, E::NotMounted)?;
        let unit = Self::cooler_of(registry, condenser).ok_or(E::PortsDoNotMatch)?;
        require(unit.role == CoolingRole::Condenser, E::PortsDoNotMatch)?;
        require(port < unit.circuits, E::NoSuchPort)
    }

    /// How a unit's lines run. Where they are routed by hand they go along
    /// pipe hangers to wherever indoors is nearest the condenser, and the
    /// rest of the way as they may.
    /// A circuit to a unit in the yard runs the same way, in power trays.
    pub(super) fn run_of_lines(
        &self,
        registry: &Registry,
        campus: &Campus,
        spec: &super::LinkSpec,
        carries: opendc_data::defs::TrayCarries,
    ) -> Result<(u32, Vec<Tile>, Option<opendc_data::defs::TrayMount>), E> {
        use opendc_data::defs::{TrayCarries, TrayMount};
        let tile = |end: End| {
            end.gear()
                .and_then(|g| self.tile_of(g))
                .ok_or(E::NoSuchPort)
        };
        let outdoors = |end: End| {
            end.gear()
                .and_then(|g| self.item(g))
                .is_some_and(|g| matches!(g.place, Place::Yard { .. } | Place::Roof { .. }))
        };
        let (mut from, mut to) = (tile(spec.a)?, tile(spec.b)?);
        // The route is worked out from the end indoors.
        let (mut a, mut b) = (spec.a, spec.b);
        if outdoors(a) && !outdoors(b) {
            (from, to) = (to, from);
            (a, b) = (b, a);
        }
        let walk = |a: Tile, b: Tile| a.0.abs_diff(b.0) + a.1.abs_diff(b.1);
        // Between two things outdoors a run goes whatever way is shortest.
        let by_hand = self.lines_on_trays || carries == TrayCarries::Power;
        if !by_hand || outdoors(a) {
            return Ok((walk(from, to) * 10 + FEEDER_SLACK_DM, Vec::new(), None));
        }
        let trays_used = |route: Result<super::Route, super::RouteProblem>| {
            route.map_err(|problem| match problem {
                super::RouteProblem::NoTray(_) => E::NoTray,
                super::RouteProblem::Gap(_) => E::TrayGap,
                super::RouteProblem::Full(_) => E::TrayFull,
            })
        };
        if !outdoors(b) {
            let route = trays_used(self.route(registry, campus, carries, from, to, &spec.via))?;
            return Ok((route.length_dm, route.tiles, Some(route.mount)));
        }
        let on_roof = b
            .gear()
            .and_then(|g| self.item(g))
            .is_some_and(|g| matches!(g.place, Place::Roof { .. }));
        // Where the lines may leave: up through the roof under a condenser
        // there, or out through any outside wall.
        let mut exits: Vec<Tile> = if on_roof {
            vec![to]
        } else {
            campus
                .trays()
                .filter(|(slot, _)| slot.carries == carries)
                .map(|(slot, _)| slot.tile)
                .filter(|&t| {
                    Facing::ALL
                        .iter()
                        .any(|&s| campus.floor(neighbor(t, s)).is_none())
                })
                .collect()
        };
        exits.sort_unstable_by_key(|&t| (walk(t, to) + walk(from, t), t));
        let mut problem = super::RouteProblem::NoTray(from);
        let mut best: Option<(u32, Vec<Tile>, TrayMount)> = None;
        // The nearest few by a straight line are enough to find the best.
        for exit in exits.into_iter().take(8) {
            match self.route(registry, campus, carries, from, exit, &spec.via) {
                Ok(route) => {
                    let outside = if on_roof { 0 } else { walk(exit, to) * 10 };
                    let length = route.length_dm + outside;
                    if best.as_ref().is_none_or(|(l, ..)| length < *l) {
                        best = Some((length, route.tiles, route.mount));
                    }
                }
                Err(found) => problem = found,
            }
        }
        let (length, tiles, mount) = best.ok_or(match problem {
            super::RouteProblem::NoTray(_) => E::NoTray,
            super::RouteProblem::Gap(_) => E::TrayGap,
            super::RouteProblem::Full(_) => E::TrayFull,
        })?;
        Ok((length, tiles, Some(mount)))
    }

    /// Whether a breaker suits a fan or unit: it carries the most the unit
    /// draws with a fifth to spare.
    pub fn breaker_carries(&self, registry: &Registry, gear: &Gear, breaker: &Breaker) -> bool {
        let Some(unit) = Self::cooler_of(registry, gear).filter(|u| u.role.takes_power()) else {
            return false;
        };
        self.cooler_current(registry, breaker.poles, unit.power_w) <= u32::from(breaker.amps) * 800
    }

    /// The current a unit draws on a circuit with so many poles, in
    /// milliamps in each.
    pub(super) fn cooler_current(&self, registry: &Registry, poles: u8, watts: u32) -> u32 {
        let Some(region) = registry.region.get(&self.region) else {
            return 0;
        };
        let volts = match poles {
            1 => u64::from(region.spec.phase_volts),
            2 => u64::from(region.spec.line_volts),
            _ => 3 * u64::from(region.spec.phase_volts),
        };
        (u64::from(watts) * 1000 / volts.max(1)) as u32
    }

    /// How empty a rack is, in rack units, and how many it has.
    pub fn empty_units(&self, registry: &Registry, rack: u32) -> (u32, u32) {
        let Ok(spec) = self.rack_spec(registry, rack) else {
            return (0, 0);
        };
        let used: u32 = self
            .mounted(rack)
            .filter(|(_, g)| matches!(g.place, Place::Rack { .. }))
            .map(|(_, g)| u32::from(self.height_of(registry, g)))
            .sum();
        let units = u32::from(spec.units);
        (units.saturating_sub(used), units)
    }

    /// Where a rack takes its air from and where it blows it: the tile in
    /// front, and the one behind unless a wall is in the way.
    pub fn rack_air(&self, campus: &Campus, rack: u32) -> Option<(Tile, Tile)> {
        let Place::Floor { tile, facing } = self.item(rack)?.place else {
            return None;
        };
        let open = |side: Facing| {
            let to = neighbor(tile, side);
            (campus.floor(to).is_some() && campus.wall(side.edge_of(tile)).is_none()).then_some(to)
        };
        let back = match facing {
            Facing::PosX => Facing::NegX,
            Facing::PosY => Facing::NegY,
            Facing::NegX => Facing::PosX,
            Facing::NegY => Facing::PosY,
        };
        Some((open(facing).unwrap_or(tile), open(back).unwrap_or(tile)))
    }

    /// The air that equipment in a rack takes in.
    pub fn rack_inlet(&self, registry: &Registry, campus: &Campus, rack: u32) -> Option<i32> {
        self.inlet_of(registry, campus, rack, self.empty_units(registry, rack))
    }

    /// As [`Plant::rack_inlet`], for a rack that has been measured already.
    fn inlet_of(
        &self,
        registry: &Registry,
        campus: &Campus,
        rack: u32,
        (empty, units): (u32, u32),
    ) -> Option<i32> {
        let (front, back) = self.rack_air(campus, rack)?;
        let gear = self.item(rack)?;
        let closed = matches!(&gear.kind, Kind::Rack(part) if enclosed(registry, part));
        let round = match (gear.climate.blanked, closed) {
            (true, true) => RECIRC_SEALED,
            (true, false) => RECIRC_OPEN_BLANKED,
            (false, _) => {
                let base = if closed { RECIRC_BASE } else { RECIRC_OPEN };
                base + RECIRC_EMPTY * empty / units.max(1)
            }
        };
        let (cold, hot) = (self.air_at(front), self.air_at(back));
        Some(cold + (hot - cold).max(0) * round as i32 / 100)
    }

    /// The heat that equipment gives off indoors, in watts on each tile.
    fn heat_sources(
        &self,
        registry: &Registry,
        campus: &Campus,
        flow: &PowerFlow,
        water: &super::liquid::RackWater,
    ) -> BTreeMap<Tile, i64> {
        let mut heat: BTreeMap<Tile, i64> = BTreeMap::new();
        for (&id, load) in &flow.devices {
            let Some(rack) = self.rack_of(id) else {
                continue;
            };
            if let Some((_, back)) = self.rack_air(campus, rack) {
                *heat.entry(back).or_default() += i64::from(load.watts);
            }
        }
        // What water carries off never reaches the air.
        for (&rack, &taken) in &water.taken {
            if let Some((_, back)) = self.rack_air(campus, rack)
                && let Some(watts) = heat.get_mut(&back)
            {
                *watts -= i64::try_from(taken).unwrap_or(i64::MAX).min(*watts);
            }
        }
        // What the power chain loses on the way through, where it is indoors.
        for (&id, unit) in &flow.units {
            let Some(gear) = self.item(id) else {
                continue;
            };
            let Place::Floor { tile, .. } = gear.place else {
                continue;
            };
            let lost = match Self::unit_of(registry, gear).map(|u| u.role) {
                Some(UnitRole::Ups) => 60,
                Some(UnitRole::Transformer) => 20,
                Some(UnitRole::TransferSwitch) => 5,
                _ => 0,
            };
            if unit.live {
                *heat.entry(tile).or_default() += i64::from(unit.watts) * lost / 1000;
            }
        }
        heat
    }

    /// The fans and units that are in place, ready for a minute's work.
    fn workers(
        &self,
        registry: &Registry,
        campus: &Campus,
        flow: &PowerFlow,
        (outside, wet): (i32, i32),
        level: Complexity,
        loops: &[super::Loop],
    ) -> Vec<Worker> {
        let derate = derate(outside) as i64;
        let chilled = self.crah_limits(registry, loops);
        // What is asked of each condenser, to share it out if it is too much.
        let mut condenser_of: BTreeMap<u32, u32> = BTreeMap::new();
        let mut asked: BTreeMap<u32, i64> = BTreeMap::new();
        for link in self.links.values().filter(|l| l.works()) {
            if let (
                End::Coil { gear },
                End::Condenser {
                    gear: condenser, ..
                },
            ) = (link.a, link.b)
                && self.item(condenser).is_some_and(|g| g.installed)
                && let Some(unit) = self.item(gear).and_then(|g| Self::cooler_of(registry, g))
            {
                condenser_of.insert(gear, condenser);
                *asked.entry(condenser).or_default() += i64::from(unit.cooling_w);
            }
        }
        let mut sets: BTreeMap<Tile, i32> = BTreeMap::new();
        let mut workers = Vec::new();
        for (id, gear) in self.gear().filter(|(_, g)| g.installed) {
            let Some(unit) = Self::cooler_of(registry, gear) else {
                continue;
            };
            let Some(tile) = self.tile_of(id) else {
                continue;
            };
            if !unit.role.moves_air() || campus.floor(tile).is_none() {
                continue;
            }
            let set = match sets.get(&tile) {
                Some(&set) => set,
                None => {
                    let room = room_of(registry, campus, tile);
                    let set = self.setpoint(&room, level).temperature;
                    sets.extend(room.into_iter().map(|t| (t, set)));
                    set
                }
            };
            let around = reach(campus, tile);
            let under = if matches!(unit.role, CoolingRole::Crac | CoolingRole::Crah) {
                vents(registry, campus, tile)
            } else {
                Vec::new()
            };
            let swaps = matches!(
                unit.role,
                CoolingRole::ExhaustFan | CoolingRole::Evaporative
            );
            let mut most = if swaps {
                i64::from(unit.exchange_w_per_k)
            } else if unit.role.uses_chilled_water() {
                // Its chiller, not the weather, holds it back.
                chilled.get(&id).map_or(0, |&w| w as i64)
            } else {
                i64::from(unit.cooling_w) * derate / 100
            };
            let supply = if unit.role == CoolingRole::Evaporative {
                super::water::through_wet_pads(outside, wet, self.water.supply_percent)
            } else {
                outside
            };
            // A worn unit does less. What the water carries to one has that
            // in it already.
            let left = i64::from(Self::output_percent(registry, gear));
            if !unit.role.uses_chilled_water() {
                most = most * left / 100;
            }
            let mut lines = !unit.role.uses_chilled_water() || chilled.contains_key(&id);
            if unit.role.needs_condenser() {
                match condenser_of.get(&id) {
                    Some(condenser) => {
                        let can = self
                            .item(*condenser)
                            .and_then(|g| Self::cooler_of(registry, g))
                            .map_or(0, |u| i64::from(u.cooling_w) * derate / 100);
                        let can = self.item(*condenser).map_or(0, |g| {
                            can * i64::from(Self::output_percent(registry, g)) / 100
                        });
                        let wanted = asked.get(condenser).copied().unwrap_or(0);
                        if wanted > can {
                            most = most.min(i64::from(unit.cooling_w) * can / wanted.max(1));
                        }
                    }
                    None => lines = false,
                }
            }
            let under_floor = !under.is_empty();
            let (delivers, shares) = if super::is_room_unit(unit.role) {
                self.air_shares(registry, campus, tile, &under)
                    .into_iter()
                    .map(|s| (s.tile, (s.weight, s.percent, s.away)))
                    .unzip()
            } else if under.is_empty() {
                (around.clone(), Vec::new())
            } else {
                (under, Vec::new())
            };
            workers.push(Worker {
                id,
                role: unit.role,
                set,
                under_floor,
                delivers,
                shares,
                around,
                most,
                powered: flow.coolers.get(&id).is_some_and(|c| c.live)
                    && !Self::resting(gear)
                    && left > 0,
                lines,
                moved: 0,
                wanted: 0,
                supply,
            });
        }
        workers
    }

    /// One minute of heat.
    pub(crate) fn step_climate(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        now: Conditions,
        level: Complexity,
    ) -> Vec<HeatNews> {
        let outside = now.outside;
        self.call_standbys(registry, campus, level);
        let flow = self.power_flow(registry, campus);
        let wet = super::wet_bulb(registry, &self.region, outside);
        let loops = self.water_loops(registry, &flow, (outside, wet, derate(outside)));
        let limits = self.crah_limits(registry, &loops);
        let rack_water = self.rack_water(registry, &flow, &limits);
        let heat = self.heat_sources(registry, campus, &flow, &rack_water);
        let mut workers = self.workers(registry, campus, &flow, (outside, wet), level, &loops);
        self.step_air(registry, campus, outside, &heat, &mut workers);
        let piped: BTreeSet<u32> = self.pipe_groups(true).into_iter().flatten().collect();
        let mut water_ml = 0;
        for worker in workers {
            let sensed = self.sensed(&worker);
            let Some(gear) = self.gear.get_mut(&worker.id) else {
                continue;
            };
            let Some(unit) = registry.cooling_unit.get(match &gear.kind {
                Kind::Cooler(part) => part,
                _ => continue,
            }) else {
                continue;
            };
            let power_w = unit.spec.item.power_w;
            let moved = worker.moved / i64::from(SUBSTEPS);
            let wanted = (worker.wanted / i64::from(SUBSTEPS)).clamp(0, 100) as u32;
            // A fan's work is its speed; a unit's, the heat it takes away.
            let swaps = matches!(
                worker.role,
                CoolingRole::ExhaustFan | CoolingRole::Evaporative
            );
            let load = if !worker.powered || !worker.lines {
                0
            } else if swaps {
                wanted
            } else {
                let rated = i64::from(unit.spec.item.cooling_w).max(1);
                (moved * 100 / rated).clamp(0, 100) as u32
            };
            gear.climate.inlet = sensed;
            gear.climate.cooling_w = u32::try_from(moved).unwrap_or(0);
            gear.climate.load = load as u8;
            // Neither a fan nor a coil of cold water has a compressor.
            let effort = if swaps || worker.role.uses_chilled_water() {
                100
            } else {
                compressor_effort(worker.set)
            };
            gear.climate.draw_w = (power_w * load.max(IDLE_PERCENT) * effort / 10_000).min(power_w);
            gear.climate.wanted = if worker.powered { wanted as u8 } else { 0 };
            if worker.role == CoolingRole::Evaporative {
                let used = moved.max(0) as u64 * u64::from(unit.spec.item.water_ml_per_kwh);
                water_ml += used / 60_000 * u64::from(self.water.supply_percent) / 100;
            }
            gear.climate.state = if !worker.powered {
                UnitState::NoPower
            } else if worker.role.uses_chilled_water()
                && !worker.lines
                && piped.contains(&worker.id)
            {
                UnitState::NoFlow
            } else if !worker.lines {
                UnitState::NoLines
            } else if wanted >= 100 {
                UnitState::Full
            } else if wanted > 0 {
                UnitState::Working
            } else {
                UnitState::Idle
            };
        }
        // A unit not at work, because it has just been moved or the like,
        // must still be able to start drawing.
        for gear in self.gear.values_mut() {
            if matches!(gear.kind, Kind::Cooler(_)) && !gear.installed {
                gear.climate = GearClimate::default();
            }
        }
        self.note_rack_water(registry, &flow, &limits, &rack_water);
        water_ml += self.work_loops(registry, &flow, &loops, (outside, wet));
        self.note_condition(registry);
        water_ml += self.leaks(registry);
        self.draw_water(registry, water_ml, now.water_line_ml);
        self.feel_heat(registry, campus, &flow, &rack_water.wet)
    }

    /// The air a unit goes by.
    fn sensed(&self, worker: &Worker) -> i32 {
        sensed_by(worker, &worker.around, &worker.delivers, |t| self.air_at(t))
    }

    fn step_air(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        outside: i32,
        heat: &BTreeMap<Tile, i64>,
        workers: &mut [Worker],
    ) {
        let tiles: Vec<Tile> = campus
            .floors()
            .filter(|(_, f)| f.todo == 0 || f.replaces.is_some())
            .map(|(tile, _)| tile)
            .collect();
        // The tiles come in order, so each is found by searching.
        let index = |tile: Tile| tiles.binary_search(&tile).ok();
        // Each rack's tile, with the way it faces and whether it is closed.
        let racks: BTreeMap<Tile, (Facing, bool)> = self
            .gear()
            .filter_map(|(_, g)| match (&g.kind, g.place) {
                (Kind::Rack(part), Place::Floor { tile, facing }) => {
                    Some((tile, (facing, enclosed(registry, part))))
                }
                _ => None,
            })
            .collect();
        // What passes between each pair of tiles, and between each tile and
        // outdoors, in thousandths of a watt for each degree.
        let mut pairs: Vec<(usize, usize, i64)> = Vec::new();
        let mut outward = vec![ROOF_MW; tiles.len()];
        for (i, &tile) in tiles.iter().enumerate() {
            for side in Facing::ALL {
                let to = neighbor(tile, side);
                let edge = side.edge_of(tile);
                let Some(j) = index(to) else {
                    outward[i] += through(registry, campus, edge, true) * 1000;
                    continue;
                };
                // Each pair once.
                if j < i {
                    continue;
                }
                let mut passes = through(registry, campus, edge, false);
                for (rack, (facing, closed)) in [tile, to]
                    .into_iter()
                    .filter_map(|t| racks.get(&t).map(|&f| (t, f)))
                {
                    let ahead = neighbor(rack, facing);
                    let along = ahead.0 - rack.0;
                    let front_to_back = if along == 0 {
                        tile.0 == to.0
                    } else {
                        tile.1 == to.1
                    };
                    passes = passes.min(match (front_to_back, closed) {
                        (true, true) => THROUGH_RACK,
                        (false, true) => PAST_RACK,
                        (true, false) => THROUGH_FRAME,
                        (false, false) => PAST_FRAME,
                    });
                }
                pairs.push((i, j, passes * 1000));
            }
        }
        let mut air: Vec<i32> = tiles.iter().map(|&t| self.air_at(t)).collect();
        // Where each unit senses and blows, by place in that list. A tile
        // still being built has no air of its own.
        let places: Vec<[Vec<Option<usize>>; 2]> = workers
            .iter()
            .map(|w| [&w.around, &w.delivers].map(|of| of.iter().map(|&t| index(t)).collect()))
            .collect();
        let heat: Vec<(usize, i64)> = heat
            .iter()
            .filter_map(|(&tile, &watts)| Some((index(tile)?, watts)))
            .collect();
        let mut flows = vec![0i64; tiles.len()];
        for _ in 0..SUBSTEPS {
            // In milliwatts into each tile.
            for ((flow, &g), &t) in flows.iter_mut().zip(&outward).zip(&air) {
                *flow = g * i64::from(outside - t) / 1000;
            }
            for &(i, j, g) in &pairs {
                let q = g * i64::from(air[j] - air[i]) / 1000;
                flows[i] += q;
                flows[j] -= q;
            }
            for &(i, watts) in &heat {
                flows[i] += watts * 1000;
            }
            // The units go by the air as it was before this step.
            for (worker, [around, delivers]) in workers.iter_mut().zip(&places) {
                let swaps = matches!(
                    worker.role,
                    CoolingRole::ExhaustFan | CoolingRole::Evaporative
                );
                let from = if worker.role == CoolingRole::ExhaustFan {
                    worker.set - FAN_BELOW
                } else {
                    worker.set
                };
                let sensed = sensed_by(worker, around, delivers, |at| {
                    at.map_or(NEW_AIR, |i| air[i])
                });
                let wanted = i64::from((sensed - from) * 100 / FULL_ABOVE).clamp(0, 100);
                worker.wanted += wanted;
                if !worker.powered || !worker.lines || wanted == 0 {
                    continue;
                }
                let count = delivers.iter().flatten().count().max(1) as i64;
                let most = worker.most * wanted / 100;
                let mut moved = 0;
                // How much of a computer room unit each tile takes, by how
                // near it is and how warm.
                let pull = |i: usize, weight: u32| {
                    i64::from(weight) * i64::from((air[i] - SHARE_FROM).max(500)) / 100
                };
                let pulls: i64 = delivers
                    .iter()
                    .zip(&worker.shares)
                    .filter_map(|(i, &(weight, ..))| Some(pull((*i)?, weight)))
                    .sum();
                for (n, i) in delivers.iter().enumerate() {
                    let Some(i) = *i else {
                        continue;
                    };
                    let q = if let Some(&(weight, percent, _)) = worker.shares.get(n) {
                        let room = i64::from((air[i] - COLDEST_SUPPLY).max(0)) * MASS;
                        let part = most * 1000 * pull(i, weight) / pulls.max(1);
                        part.min(room) * i64::from(percent) / 100
                    } else if swaps {
                        // It swaps the air for what comes in from outside.
                        most * i64::from((air[i] - worker.supply).max(0)) / count
                    } else {
                        let room = i64::from((air[i] - COLDEST_SUPPLY).max(0)) * MASS;
                        (most * 1000 / count).min(room)
                    };
                    flows[i] -= q;
                    moved += q;
                }
                worker.moved += moved / 1000;
            }
            for (t, &q) in air.iter_mut().zip(&flows) {
                *t = t.saturating_add((q / MASS) as i32);
            }
        }
        for t in &mut air {
            if *t < FROST_GUARD {
                *t = (*t + 200).min(FROST_GUARD);
            }
        }
        self.air = tiles.into_iter().zip(air).collect();
    }

    /// What the air that each machine takes in does to it.
    fn feel_heat(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        flow: &PowerFlow,
        wet: &BTreeSet<u32>,
    ) -> Vec<HeatNews> {
        // How many units of each rack are filled, counted in one go.
        let mut filled: BTreeMap<u32, u32> = BTreeMap::new();
        for (_, gear) in self.gear() {
            if let Place::Rack { rack, .. } = gear.place {
                *filled.entry(rack).or_default() += u32::from(self.height_of(registry, gear));
            }
        }
        let inlets: BTreeMap<u32, i32> = self
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Rack(_)))
            .filter_map(|(id, _)| {
                let units = u32::from(self.rack_spec(registry, id).ok()?.units);
                let used = filled.get(&id).copied().unwrap_or(0);
                let empty = (units.saturating_sub(used), units);
                Some((id, self.inlet_of(registry, campus, id, empty)?))
            })
            .collect();
        let felt: Vec<(u32, i32)> = flow
            .devices
            .iter()
            .filter_map(|(&id, load)| {
                let inlet = *inlets.get(&self.rack_of(id)?)?;
                // What is switched off for want of power is in no danger,
                // and comes back when the air allows.
                let running = matches!(
                    load.state,
                    DeviceState::Running | DeviceState::Booting | DeviceState::Overheated
                );
                Some((id, if running { inlet } else { inlet.min(OFF_FROM) }))
            })
            .collect();
        let mut news = Vec::new();
        for (id, inlet) in felt {
            let rack = self.rack_of(id);
            let Some(gear) = self.gear.get_mut(&id) else {
                continue;
            };
            let before = gear.climate.stage;
            // With a dead fan a machine runs as if the air were much warmer.
            let mut missing = if gear.health.dead_fan {
                super::health::DEAD_FAN_HEAT
            } else {
                0
            };
            // Dust inside makes it run as if the air were warmer.
            missing += i32::from(gear.health.dust) * super::health::DUST_HEAT;
            // Cold plates with nothing flowing through them cool nothing, and
            // a heatsink that barely copes wants colder air.
            let dry = super::has_cold_plates(registry, &gear.kind)
                && !rack.is_some_and(|r| wet.contains(&r));
            if dry {
                missing += super::liquid::DRY_PLATE_HEAT;
            } else {
                missing += super::liquid::runs_warm(registry, &gear.kind);
            }
            gear.climate.dry_plate = dry;
            let after = before.next(inlet + missing);
            gear.climate.inlet = inlet;
            gear.climate.stage = after;
            if inlet + missing > FANS_FROM {
                gear.climate.hot_today = gear.climate.hot_today.saturating_add(1);
            }
            if after == HeatStage::Off && before != HeatStage::Off {
                news.push(HeatNews::Off(id));
            } else if after >= HeatStage::FastFans && before < HeatStage::FastFans {
                news.push(HeatNews::Hot(id));
            }
        }
        news
    }

    /// Turns the count of hot minutes over to a new day.
    pub(crate) fn end_hot_day(&mut self) {
        for gear in self.gear.values_mut() {
            gear.climate.hot_yesterday = std::mem::take(&mut gear.climate.hot_today);
            gear.climate.damp_yesterday = std::mem::take(&mut gear.climate.damp_today);
        }
    }

    /// What closing a rack's empty spaces would cost, in whole units of
    /// money.
    pub fn blanking_price(&self, registry: &Registry, rack: u32) -> i64 {
        i64::from(self.empty_units(registry, rack).0) * BLANKING_PRICE
    }

    /// Fits blanking panels in a rack, or takes them out.
    pub(crate) fn set_blanking(&mut self, rack: u32, fitted: bool) -> Result<(), E> {
        let gear = self.gear.get_mut(&rack).ok_or(E::NoSuchGear)?;
        require(matches!(gear.kind, Kind::Rack(_)), E::NeedsRack)?;
        require(gear.place != Place::Store, E::NotMounted)?;
        require(gear.climate.blanked != fitted, E::NothingToDo)?;
        gear.climate.blanked = fitted;
        Ok(())
    }
}

fn require(ok: bool, error: E) -> Result<(), E> {
    if ok { Ok(()) } else { Err(error) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_stages_rise_and_fall() {
        let fine = HeatStage::Fine;
        assert_eq!(fine.next(26_000), HeatStage::Fine);
        assert_eq!(fine.next(33_000), HeatStage::FastFans);
        assert_eq!(fine.next(43_000), HeatStage::Off);
        // A little cooler is not enough to leave a stage.
        assert_eq!(HeatStage::FastFans.next(31_800), HeatStage::FastFans);
        assert_eq!(HeatStage::FastFans.next(31_000), HeatStage::Warm);
        // What has switched off waits for the air to cool well down.
        assert_eq!(HeatStage::Off.next(36_000), HeatStage::Off);
        assert_eq!(HeatStage::Off.next(34_000), HeatStage::FastFans);
    }
}
