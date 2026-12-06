//! The equipment the company owns and the cables that join it: what is in the
//! store, what stands where, the technician who installs it, and how power and
//! network traffic flow through it.

mod aged;
mod auto;
mod bulk;
mod care;
mod chain;
mod cooling;
mod drives;
mod ducts;
mod edit;
mod fuel;
mod health;
mod humid;
mod liquid;
mod net;
mod netgear;
mod pairs;
mod plan;
mod power;
mod refit;
mod relocate;
mod route;
mod routers;
mod rules;
mod run;
mod security;
mod sell;
mod specs;
mod staged;
mod tech;
mod trees;
mod vlans;
mod water;
mod wear;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use opendc_data::defs::TrayCarries;
use opendc_data::geom::{Axis, Edge, Tile};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::campus::Campus;
use crate::server::Slot;
use crate::server::{Design, Goods, Order, Shop};
use crate::{Complexity, Rng};

pub use bulk::{BulkPlan, BulkRequest, BulkRow, Choice, Need, StripLoad};
pub use care::{
    BATTERY_LIFE_DAYS, CHANCE_OF, Care, CareNews, Every, FUEL_LEAK_ML, Job, Sort,
    TEST_DROP_MINUTES, VENDOR_EVERY_DAYS, VENDOR_FIX_MINUTES, WATER_LEAK_ML, WEAK_BATTERY_PERCENT,
    WEAR_DUE, worn_draw, worn_output,
};
pub use chain::{
    BOOT_MINUTES, COOLDOWN_MINUTES, Energy, Engine, GENERATOR_START_MINUTES, RECHARGE_MINUTES,
    RETRANSFER_MINUTES, Supply, UnitLoad,
};
pub(crate) use cooling::Conditions;
pub(crate) use cooling::HeatNews;
pub use cooling::derate;
pub use cooling::{
    AUTOMATIC, BLANKING_PRICE, COLDEST_MINUTE, FANS_FROM, GearClimate, HeatStage, OFF_FROM,
    RoomClimate, RoomPreset, SET_HUMIDITIES, SET_TEMPERATURES, Setpoint, THROTTLE_FROM, UnitState,
    WARM_FROM, WARMEST_MINUTE, outside_temperature, room_of, rooms, temperature_in,
};
pub(crate) use drives::delivered as delivered_drive;
pub use drives::{DriveWear, WORN_OUT_PPM, stand_ins};
pub use ducts::{ONE_SIDED_PERCENT, Vents, is_room_unit};
pub use edit::{LinkSpec, Placement, link_goods};
pub use fuel::{FUEL_LEAD_MINUTES, FUEL_RUSH_MINUTES, Fuel, FuelOrder, MIN_FUEL_LITRES};
pub use health::{
    CPU_ERRORS, CPU_PRICE, Component, DUST_LIMIT, DUST_MOST, FAN_PRICE, Failing, Health,
    MEMORY_ERRORS, MEMORY_PRICE, SAG_ERRORS, SAG_PRICE, management_of, management_port, psus_of,
};
pub use humid::{DAMP_MINUTES, DampNews, HARMLESS_DAMP};
pub use liquid::{PLATE_PERCENT, has_cold_plates};
pub use net::{Fault, Network, Offline};
pub use netgear::{
    MAKERS_RESTART_MINUTES, NetBuild, NetDesign, NetFigures, NetReport, assembled, beyond,
    card_ports, module_fits, needs_restart, net_report, os_runs_on, platform_of, restart_minutes,
    spec_of, starter_build, supply_watts,
};
pub use power::{
    CircuitLoad, CoolerLoad, DeviceLoad, DeviceState, LONG_PERCENT, PanelLoad, PowerFlow,
    RESET_MINUTES, STRAIN_MINUTES, TRIP_HEAT, UNBALANCED_FROM, UNBALANCED_PERCENT, heat_per_minute,
};
pub use refit::{CARD_SWAP_MINUTES, Refit};
pub use relocate::MoveReport;
pub use route::{MAX_VIA, Route, RouteProblem};
pub use rules::{MOST_RULES, NetService, Rule, first_fit, on_guard};
pub use run::{ROTATE_DAYS, RunMode, may_stand_by};
pub use security::{Hole, LEAST_PREFIX, MOST_PREFIX, Subnet};
pub use sell::{Look, RESALE_PERCENT, SCRAP_PERCENT, SaleItem};
pub(crate) use specs::nodes_of;
pub use specs::{
    DevicePort, InletInfo, LinkClass, Outlet, cage_fits, device_inlets, device_outlets,
    device_ports,
};
pub use staged::{CableChange, Staged};
pub use tech::{
    Done, Hand, Helper, INSTALL_MINUTES_PANEL, INSTALL_MINUTES_RACK, MAX_LEVEL, Task, Tech, Trade,
    Wait, Work, Worked, demand,
};
pub use trees::{MAX_GROUP, SETTLE_MINUTES, Single};
pub use vlans::{
    MANAGEMENT_VLAN, MOST_VLAN, MOST_VLANS, SHARED_VLAN, Tenant, Trunk, VLAN_NAME_LEN, Vlan,
    VlanFault, VlanPurpose,
};
pub use water::{Loop, Water, wet_bulb};
use wear::replacement;
pub use wear::{CableFault, Checked, SWAP_PAUSE_MINUTES, WEAR_OF, wear_chance};

/// A piece of a colocation client's own hardware.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientGear {
    /// The client's number.
    pub client: u32,
    pub units: u8,
    /// What it draws as it usually runs.
    pub watts: u32,
    pub port_mbps: u32,
}

/// The name that routers are numbered under.
pub const ROUTER: &str = "router";

/// Pieces of equipment the company can own.
pub const MAX_GEAR: usize = 2000;
pub const MAX_LINKS: usize = 6000;
/// Cables that can be asked for in one go.
pub const MAX_RUN: usize = 1024;
/// Cables, modules and breakers share a size unit.
pub const SMALL_PER_UNIT: u32 = 10;

/// The way the front of a rack or panel faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Facing {
    PosX,
    PosY,
    NegX,
    NegY,
}

impl Facing {
    pub const ALL: [Self; 4] = [Self::PosX, Self::PosY, Self::NegX, Self::NegY];

    pub fn step(self) -> Tile {
        match self {
            Self::PosX => (1, 0),
            Self::PosY => (0, 1),
            Self::NegX => (-1, 0),
            Self::NegY => (0, -1),
        }
    }

    /// The edge on this side of a tile.
    pub fn edge_of(self, (x, y): Tile) -> Edge {
        match self {
            Self::PosX => Edge::new(x + 1, y, Axis::Y),
            Self::PosY => Edge::new(x, y + 1, Axis::X),
            Self::NegX => Edge::new(x, y, Axis::Y),
            Self::NegY => Edge::new(x, y, Axis::X),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::PosX => Self::PosY,
            Self::PosY => Self::NegX,
            Self::NegX => Self::NegY,
            Self::NegY => Self::PosX,
        }
    }
}

/// Where a piece of equipment is. Anywhere but the store may still be waiting
/// for the technician.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Store,
    /// A rack standing on a tile.
    Floor {
        tile: Tile,
        facing: Facing,
    },
    /// Standing in the open, as transformers, generators and tanks do.
    Yard {
        tile: Tile,
        facing: Facing,
    },
    /// A panel hung on the wall on one side of a tile.
    Wall {
        tile: Tile,
        side: Facing,
    },
    /// On the roof over a tile of floor, taking none of the floor.
    Roof {
        tile: Tile,
        facing: Facing,
    },
    /// Mounted in a rack with its lowest unit at `unit`, counted from 1.
    Rack {
        rack: u32,
        unit: u8,
    },
    /// A power strip beside the rails of a rack.
    Side {
        rack: u32,
        slot: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Server {
        design: Design,
        /// What it draws from its supplies when idle and flat out, in watts.
        idle_w: u32,
        max_w: u32,
    },
    /// A client's own hardware, in colocation.
    Client(ClientGear),
    Rack(Id),
    Switch(Id),
    Pdu(Id),
    Panel(Id),
    /// A transformer, transfer switch, UPS, battery cabinet, generator or
    /// fuel tank.
    Unit(Id),
    /// A fan, an air conditioner or a condenser.
    Cooler(Id),
    /// A modular core switch or router: a chassis and what is in it.
    Chassis(Box<NetBuild>),
}

impl Kind {
    /// Whether it runs on mains power and has network ports.
    pub fn is_device(&self) -> bool {
        matches!(
            self,
            Self::Server { .. } | Self::Switch(_) | Self::Client(_) | Self::Chassis(_)
        )
    }

    /// Whether it passes network traffic on: a switch or a router.
    pub fn is_switch(&self) -> bool {
        matches!(self, Self::Switch(_) | Self::Chassis(_))
    }

    /// The part it was bought as. A server is made of many.
    pub fn part(&self) -> Option<&Id> {
        match self {
            Self::Server { .. } | Self::Client(_) => None,
            // A modular device is told by its case.
            Self::Chassis(build) => Some(&build.chassis),
            Self::Rack(id)
            | Self::Switch(id)
            | Self::Pdu(id)
            | Self::Panel(id)
            | Self::Unit(id)
            | Self::Cooler(id) => Some(id),
        }
    }
}

/// How close a breaker is to tripping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trip {
    pub tripped: bool,
    /// Rises while overloaded and trips at [`TRIP_HEAT`].
    pub heat: u32,
    /// At the expert level, the minutes of load above 80%, less those below.
    #[serde(default)]
    pub strain: u16,
    /// At the technician level, minutes since it tripped.
    #[serde(default)]
    pub down: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gear {
    pub kind: Kind,
    /// Servers are named when ordered. Other gear gets a number.
    pub name: String,
    pub number: u32,
    pub place: Place,
    /// Whether the technician has finished putting it where `place` says.
    pub installed: bool,
    pub load_test: bool,
    /// How hard batch work is driving a server's processors, in percent of
    /// the way from idle to full power.
    pub work: u8,
    /// A panel's main breaker, or the one built into a power strip.
    pub main: Trip,
    /// Switched off to keep a circuit within its rating, at the technician
    /// level, until there is room again.
    #[serde(default)]
    pub shed: bool,
    #[serde(default)]
    pub energy: Energy,
    #[serde(default)]
    pub care: Care,
    /// How warm it runs, and for cooling equipment how hard it works.
    #[serde(default)]
    pub climate: GearClimate,
    /// Whether a server hangs, and what in it has died.
    #[serde(default)]
    pub health: Health,
    /// A rack's manifold or rear door.
    #[serde(default)]
    pub fitting: Option<Id>,
    /// Whether a cooling unit is to run.
    #[serde(default)]
    pub mode: RunMode,
    /// Bought before routers were required. It gets online without one and
    /// has no limit on what it switches, wherever it is moved.
    #[serde(default)]
    pub exempt: bool,
    /// The operating system of a router or modular device, where it is not
    /// its maker's own.
    #[serde(default)]
    pub net_os: Option<Id>,
    /// Minutes until a router or switch that is restarting passes traffic
    /// again.
    #[serde(default)]
    pub restart: u8,
    /// Bought before spare cables followed spanning tree: they and loops go
    /// on working as they did.
    #[serde(default)]
    pub before_trees: bool,
    /// Minutes until a switch has taken a spare cable into use.
    #[serde(default)]
    pub settling: u8,
    /// Whether the player has turned spanning tree off.
    #[serde(default)]
    pub tree_off: bool,
    /// Whether the player has chosen this switch as the root of its spanning
    /// tree.
    #[serde(default)]
    pub tree_root: bool,
    /// The other switch or router of its pair.
    #[serde(default)]
    pub paired: Option<u32>,
    /// Minutes until a switch has found its way through another router.
    #[serde(default)]
    pub takeover: u8,
    /// The VLAN of each of its ports that is in one, if it is a switch.
    #[serde(default)]
    pub port_vlan: BTreeMap<u16, u16>,
    /// The holes in its software that have been closed in it.
    #[serde(default)]
    pub patched: std::collections::BTreeSet<u32>,
    /// A router's or firewall's own rule list. None follows the automatic one.
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
    /// A machine's address given by hand, at the expert level. Without one it
    /// takes one from its VLAN's pool.
    #[serde(default)]
    pub static_address: Option<u32>,
    /// Switched off because its owner's colocation service is suspended. It
    /// comes back on, and starts up, when the service does.
    #[serde(default)]
    pub switched_off: bool,
    /// The rack shelf a tower case stands on, once it has been fitted. It goes
    /// back to the spares when the case leaves the rack.
    #[serde(default)]
    pub shelf: Option<Id>,
}

/// One end of a cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum End {
    /// A network port of a server or switch, counted from zero.
    Net { gear: u32, port: u16 },
    /// A port where an internet line is handed over.
    Uplink { hookup: u32, port: u16 },
    /// An outlet of a PDU.
    Outlet { pdu: u32, outlet: u16 },
    /// A power socket of a server or switch.
    Inlet { gear: u32, inlet: u8 },
    /// A breaker in a panel, by the first pole space it takes.
    Breaker { panel: u32, slot: u8 },
    /// Where a PDU's circuit comes in.
    Input { pdu: u32 },
    /// A utility line, as the source of a feeder.
    Utility { hookup: u32 },
    /// What a unit of the power chain puts out. Several feeders can leave it.
    PowerOut { gear: u32 },
    /// An input of a unit or a panel, counted from zero.
    PowerIn { gear: u32, input: u8 },
    /// Where an indoor unit's lines leave it.
    Coil { gear: u32 },
    /// A place on a condenser for one unit's lines.
    Condenser { gear: u32, port: u8 },
    /// A water pipe's joint on a unit of a chilled water loop: for the pipe
    /// the water leaves in, or with `back` the one it returns in.
    Pipe { gear: u32, port: u8, back: bool },
}

impl End {
    /// The equipment this end is on, unless it is an internet line.
    pub fn gear(self) -> Option<u32> {
        match self {
            Self::Net { gear, .. }
            | Self::Inlet { gear, .. }
            | Self::PowerOut { gear }
            | Self::PowerIn { gear, .. }
            | Self::Coil { gear }
            | Self::Condenser { gear, .. }
            | Self::Pipe { gear, .. } => Some(gear),
            Self::Outlet { pdu, .. } | Self::Input { pdu } => Some(pdu),
            Self::Breaker { panel, .. } => Some(panel),
            Self::Uplink { .. } | Self::Utility { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub a: End,
    pub b: End,
    pub cable: Id,
    pub length_m: u16,
    /// Transceivers, for fiber: the one at `a` first.
    pub modules: Vec<Id>,
    /// The breaker of a circuit feed.
    pub breaker: Option<Id>,
    /// The tiles of tray it runs through. Empty within one rack.
    pub route: Vec<Tile>,
    pub mount: Option<opendc_data::defs::TrayMount>,
    /// Whether its parts are in hand, or still on a truck.
    pub has_parts: bool,
    pub installed: bool,
    /// Whether a circuit's breaker is switched on.
    pub on: bool,
    pub trip: Trip,
    /// What has gone wrong with it.
    #[serde(default)]
    pub fault: Option<CableFault>,
    /// What the last test of it showed.
    #[serde(default)]
    pub checked: Option<Checked>,
    /// Minutes it is out of use, as after being moved to another breaker.
    #[serde(default)]
    pub pause: u8,
    /// The aggregation group it is in, which has the number of one of them.
    #[serde(default)]
    pub group: Option<u32>,
    /// What it carries, if it is set up as a trunk.
    #[serde(default)]
    pub trunk: Option<Trunk>,
}

impl Link {
    /// The sort of tray it lies in, where it lies in one.
    pub fn carries(&self) -> TrayCarries {
        match self.b {
            End::Inlet { .. } | End::Input { .. } | End::PowerIn { .. } => TrayCarries::Power,
            End::Condenser { .. } | End::Pipe { .. } => TrayCarries::Pipe,
            _ => TrayCarries::Data,
        }
    }
}

/// A kind of spare: a part and, for cables, a length.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Stock {
    pub part: Id,
    /// Zero for anything but cable.
    pub length_m: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plant {
    region: Id,
    /// Where in the world the site is, if it has been placed on the map. Its
    /// climate is used in place of the region's.
    #[serde(default)]
    place: Option<Id>,
    /// Room for things without any shelves.
    free_store: u16,
    gear: BTreeMap<u32, Gear>,
    links: BTreeMap<u32, Link>,
    /// New cables waiting to take the place of ones that are in.
    #[serde(default)]
    staged: BTreeMap<u32, Staged>,
    /// While planning, the store takes any amount. Not saved.
    #[serde(skip)]
    roomy: bool,
    /// Cables, modules and breakers on hand and not spoken for.
    spares: BTreeMap<Stock, u32>,
    /// How worn the drives in servers are, by server and slot. One that is
    /// not here is as new.
    #[serde(default)]
    wear: BTreeMap<(u32, Slot), DriveWear>,
    /// The wear of each spare drive. There is one for every spare drive that
    /// `spares` counts.
    #[serde(default)]
    shelf: BTreeMap<Id, Vec<DriveWear>>,
    /// The technician's jobs, oldest first.
    jobs: VecDeque<Work>,
    tech: Option<Tech>,
    /// Hired technicians at their tasks, by employee number.
    #[serde(default)]
    helpers: BTreeMap<u32, Helper>,
    /// Tasks kept for some of the hired people for the minute under way, by
    /// employee number. Set and cleared within each minute, so never saved.
    #[serde(skip)]
    held: Vec<(Task, Vec<u32>)>,
    /// The last number given to gear, a link or a job.
    numbered: u32,
    /// At the technician level, equipment still waiting for its cables.
    #[serde(default)]
    to_cable: BTreeSet<u32>,
    #[serde(default)]
    pub(crate) fuel: Fuel,
    /// At the expert level, feeders between things indoors go along trays.
    #[serde(default)]
    pub(crate) feeders_on_trays: bool,
    /// Above the technician level of cooling, lines go along pipe hangers
    /// indoors.
    #[serde(default)]
    pub(crate) lines_on_trays: bool,
    /// The air on each indoor tile, in thousandths of a degree Celsius.
    #[serde(default)]
    pub(crate) air: BTreeMap<Tile, i32>,
    /// The humidity indoors, in tenths of a percent.
    #[serde(default)]
    pub(crate) damp: BTreeMap<Tile, u16>,
    /// The last days that machines sat in air too dry, and too damp.
    #[serde(default)]
    damp_seen: [Option<u64>; 2],
    /// What the player has set rooms to, by tile.
    #[serde(default)]
    pub(crate) room_climates: BTreeMap<Tile, cooling::RoomClimate>,
    /// The tiles of the rooms whose units take turns at resting.
    #[serde(default)]
    pub(crate) rotating: BTreeSet<Tile>,
    /// The water in the tanks, and what has been used.
    #[serde(default)]
    pub(crate) water: water::Water,
    /// Whether nothing needs a router, as a sandbox may choose.
    #[serde(default)]
    pub(crate) no_router_rule: bool,
    /// Changes of modules that wait for parts or for the technician, by the
    /// device they are to go into.
    #[serde(default)]
    pub(crate) refits: BTreeMap<u32, Refit>,
    /// The level of the network part of the game, which settles how spare
    /// cables behave.
    #[serde(default)]
    pub(crate) net_level: Complexity,
    /// The cable by which each switch with classic spanning tree last got
    /// online, to tell when it has had to take another.
    #[serde(default)]
    pub(crate) ways: BTreeMap<u32, u32>,
    /// The router that each switch last got out by, to tell when another has
    /// had to take over.
    #[serde(default)]
    pub(crate) gateways: BTreeMap<u32, u32>,
    /// The VLANs that were made, besides the first two.
    #[serde(default)]
    pub(crate) vlans: BTreeMap<u16, Vlan>,
    /// The machines of clients who are kept apart.
    #[serde(default)]
    pub(crate) tenants: BTreeMap<u32, Tenant>,
    /// The address block of each VLAN that has one.
    #[serde(default)]
    pub(crate) ranges: BTreeMap<u16, Subnet>,
    /// What each machine of a client is reached for, as the business last
    /// said.
    #[serde(default)]
    pub(crate) services: BTreeMap<u32, NetService>,
    /// At the expert level, the part of a VLAN's block that is handed out by
    /// itself: the first and last address.
    #[serde(default)]
    pub(crate) pools: BTreeMap<u16, (u32, u32)>,
}

/// How much room something takes: whole units, and the number of small things.
#[derive(Clone, Copy, Debug, Default)]
struct Bulk {
    units: u32,
    small: u32,
}

impl Bulk {
    fn add(&mut self, other: Self, count: u32) {
        self.units += other.units * count;
        self.small += other.small * count;
    }

    fn total(self) -> u32 {
        self.units + self.small.div_ceil(SMALL_PER_UNIT)
    }
}

/// The room one of some goods takes.
fn bulk_of(registry: &Registry, goods: &Goods) -> Bulk {
    let units = |units: u32| Bulk { units, small: 0 };
    match goods {
        Goods::Server(design) => units(server_units(registry, design)),
        Goods::Client(gear) => units(u32::from(gear.units) + 1),
        Goods::Chassis(design) => {
            let chassis = registry.net_chassis.get(&design.build.chassis);
            units(chassis.map_or(2, |c| u32::from(c.spec.item.rack_units) + 1))
        }
        Goods::Part { part, .. } => {
            if let Some(rack) = registry.rack.get(part) {
                units(rack.spec.item.store_units.into())
            } else if let Some(switch) = registry.switch.get(part) {
                units(u32::from(switch.spec.item.rack_units) + 1)
            } else if registry.pdu.contains_key(part) || registry.rack_shelf.contains_key(part) {
                units(1)
            } else if let Some(panel) = registry.panel.get(part) {
                units(panel.spec.item.store_units.into())
            } else if let Some(unit) = registry.power_unit.get(part) {
                units(unit.spec.item.store_units.into())
            } else if let Some(unit) = registry.cooling_unit.get(part) {
                units(unit.spec.item.store_units.into())
            } else {
                Bulk { units: 0, small: 1 }
            }
        }
    }
}

fn server_units(registry: &Registry, design: &Design) -> u32 {
    registry
        .chassis
        .get(&design.chassis)
        .map_or(2, |c| u32::from(c.spec.item.rack_units) + 1)
}

fn goods_of(gear: &Gear) -> Goods {
    match &gear.kind {
        Kind::Server { design, .. } => Goods::Server(Box::new(design.clone())),
        Kind::Client(box_) => Goods::Client(*box_),
        Kind::Chassis(build) => Goods::Chassis(Box::new(NetDesign {
            build: (**build).clone(),
            os: None,
        })),
        Kind::Rack(part)
        | Kind::Switch(part)
        | Kind::Pdu(part)
        | Kind::Panel(part)
        | Kind::Unit(part)
        | Kind::Cooler(part) => Goods::Part {
            part: part.clone(),
            length_m: 0,
        },
    }
}

/// Where the numbers of equipment that a start gives begin. Below the numbers
/// that only a plan has.
const FIRST_GIFT: u32 = 1 << 23;

impl Plant {
    pub(crate) fn new(region: Id, free_store: u16) -> Self {
        Self {
            region,
            place: None,
            free_store,
            gear: BTreeMap::new(),
            links: BTreeMap::new(),
            staged: BTreeMap::new(),
            roomy: false,
            spares: BTreeMap::new(),
            wear: BTreeMap::new(),
            shelf: BTreeMap::new(),
            jobs: VecDeque::new(),
            tech: None,
            helpers: BTreeMap::new(),
            held: Vec::new(),
            net_level: Complexity::default(),
            ways: BTreeMap::new(),
            gateways: BTreeMap::new(),
            vlans: BTreeMap::new(),
            tenants: BTreeMap::new(),
            ranges: BTreeMap::new(),
            services: BTreeMap::new(),
            pools: BTreeMap::new(),
            numbered: 0,
            to_cable: BTreeSet::new(),
            fuel: Fuel::default(),
            feeders_on_trays: false,
            lines_on_trays: false,
            water: water::Water::default(),
            air: BTreeMap::new(),
            damp: BTreeMap::new(),
            damp_seen: [None; 2],
            room_climates: BTreeMap::new(),
            rotating: BTreeSet::new(),
            no_router_rule: false,
            refits: BTreeMap::new(),
        }
    }

    /// The part of the world whose mains the site is on.
    pub fn region(&self) -> &Id {
        &self.region
    }

    /// A plant for a new site that follows the same levels and rules as this
    /// one, with nothing in it.
    pub(crate) fn branch(&self, region: Id, place: Id, free_store: u16) -> Self {
        let mut plant = Self::new(region, free_store);
        plant.place = Some(place);
        plant.feeders_on_trays = self.feeders_on_trays;
        plant.lines_on_trays = self.lines_on_trays;
        plant.no_router_rule = self.no_router_rule;
        plant.net_level = self.net_level;
        plant
    }

    /// The city the site is in, if it has one.
    pub fn place(&self) -> Option<&Id> {
        self.place.as_ref()
    }

    pub(crate) fn set_place(&mut self, place: Option<Id>) {
        self.place = place;
    }

    /// The climate outdoors: the city's, or else the region's.
    pub fn climate<'r>(&self, registry: &'r Registry) -> Option<&'r opendc_data::defs::Weather> {
        self.place
            .as_ref()
            .and_then(|p| registry.place.get(p))
            .map(|p| &p.spec.climate)
            .or_else(|| registry.region.get(&self.region).map(|r| &r.spec.climate))
    }

    pub fn gear(&self) -> impl Iterator<Item = (u32, &Gear)> {
        self.gear.iter().map(|(&id, g)| (id, g))
    }

    pub fn item(&self, id: u32) -> Option<&Gear> {
        self.gear.get(&id)
    }

    pub fn links(&self) -> impl Iterator<Item = (u32, &Link)> {
        self.links.iter().map(|(&id, l)| (id, l))
    }

    pub fn link(&self, id: u32) -> Option<&Link> {
        self.links.get(&id)
    }

    /// The cable plugged into an end, if there is one.
    pub fn link_at(&self, end: End) -> Option<(u32, &Link)> {
        self.links().find(|(_, l)| l.a == end || l.b == end)
    }

    pub fn spares(&self) -> impl Iterator<Item = (&Stock, u32)> {
        self.spares.iter().map(|(s, &n)| (s, n))
    }

    /// Equipment waiting in the store.
    pub fn stored(&self) -> impl Iterator<Item = (u32, &Gear)> {
        self.gear().filter(|(_, g)| g.place == Place::Store)
    }

    /// The rack or panel standing on or hung beside a tile.
    pub fn standing_at(&self, tile: Tile) -> impl Iterator<Item = (u32, &Gear)> {
        self.gear().filter(move |(_, g)| match g.place {
            Place::Floor { tile: at, .. }
            | Place::Yard { tile: at, .. }
            | Place::Wall { tile: at, .. }
            | Place::Roof { tile: at, .. } => at == tile,
            _ => false,
        })
    }

    /// What is mounted in a rack, whether or not the technician has got to it.
    pub fn mounted(&self, rack: u32) -> impl Iterator<Item = (u32, &Gear)> {
        self.gear().filter(move |(_, g)| match g.place {
            Place::Rack { rack: r, .. } | Place::Side { rack: r, .. } => r == rack,
            _ => false,
        })
    }

    /// The rack a piece of gear is in, or is.
    pub fn rack_of(&self, id: u32) -> Option<u32> {
        let gear = self.item(id)?;
        match gear.place {
            Place::Rack { rack, .. } | Place::Side { rack, .. } => Some(rack),
            _ => matches!(gear.kind, Kind::Rack(_)).then_some(id),
        }
    }

    /// The tile where a piece of gear is.
    pub fn tile_of(&self, id: u32) -> Option<Tile> {
        match self.item(id)?.place {
            Place::Store => None,
            Place::Floor { tile, .. }
            | Place::Yard { tile, .. }
            | Place::Wall { tile, .. }
            | Place::Roof { tile, .. } => Some(tile),
            Place::Rack { rack, .. } | Place::Side { rack, .. } => match self.item(rack)?.place {
                Place::Floor { tile, .. } => Some(tile),
                _ => None,
            },
        }
    }

    /// Rack units a piece of gear takes. Zero for a side strip.
    pub fn height_of(&self, registry: &Registry, gear: &Gear) -> u8 {
        Self::height_of_kind(registry, &gear.kind)
    }

    /// The same for equipment that need not be there.
    pub fn height_of_kind(registry: &Registry, kind: &Kind) -> u8 {
        match kind {
            Kind::Server { design, .. } => registry
                .chassis
                .get(&design.chassis)
                .map_or(1, |c| c.spec.item.rack_units),
            Kind::Switch(part) => registry
                .switch
                .get(part)
                .map_or(1, |s| s.spec.item.rack_units),
            Kind::Pdu(part) => registry.pdu.get(part).map_or(1, |p| p.spec.item.rack_units),
            Kind::Client(gear) => gear.units,
            Kind::Chassis(build) => registry
                .net_chassis
                .get(&build.chassis)
                .map_or(1, |c| c.spec.item.rack_units),
            Kind::Rack(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_) => 0,
        }
    }

    /// Room in the store, with the shelves the builders have finished.
    pub fn store_capacity(&self, registry: &Registry, campus: &Campus) -> u32 {
        u32::from(self.free_store) + campus.shelf_room(registry)
    }

    fn stored_bulk(&self, registry: &Registry) -> Bulk {
        let mut bulk = Bulk::default();
        for (_, gear) in self.stored() {
            bulk.add(bulk_of(registry, &goods_of(gear)), 1);
        }
        for &count in self.spares.values() {
            bulk.add(Bulk { units: 0, small: 1 }, count);
        }
        bulk
    }

    /// Room taken by what is in the store now.
    pub fn stored_room(&self, registry: &Registry) -> u32 {
        self.stored_bulk(registry).total()
    }

    /// Room taken by what is in the store and by everything on order.
    pub fn store_used(&self, registry: &Registry, shop: &Shop) -> u32 {
        let mut bulk = self.stored_bulk(registry);
        for line in shop.orders().iter().flat_map(|o| &o.lines) {
            bulk.add(bulk_of(registry, &line.goods), line.count.into());
        }
        bulk.total()
    }

    /// Puts a spare back in the store.
    pub(crate) fn put_spare(&mut self, stock: Stock) {
        *self.spares.entry(stock).or_default() += 1;
    }

    /// How many of a part lie spare.
    pub(crate) fn spare_count(&self, stock: &Stock) -> u32 {
        self.spares.get(stock).copied().unwrap_or(0)
    }

    pub(crate) fn is_roomy(&self) -> bool {
        self.roomy
    }

    pub(crate) fn allow_any_amount(&mut self) {
        self.roomy = true;
    }

    /// The last number given to a piece of gear, cable or job.
    pub(crate) fn numbered(&self) -> u32 {
        self.numbered
    }

    pub(crate) fn set_numbered(&mut self, numbered: u32) {
        self.numbered = numbered;
    }

    /// Finishes all the technician has yet to do, and what deliveries it waits
    /// for, as a plan shows things.
    pub(crate) fn finish_all(&mut self) {
        while let Some(&id) = self.staged.keys().next() {
            self.recabled(id);
        }
        for gear in self.gear.values_mut() {
            gear.installed = gear.place != Place::Store;
        }
        for link in self.links.values_mut() {
            (link.has_parts, link.installed, link.pause) = (true, true, 0);
        }
        self.jobs.clear();
        self.tech = None;
        self.helpers.clear();
    }

    /// Puts a piece of gear that is only planned into the store, under a number
    /// of the plan's own.
    pub(crate) fn add_planned(&mut self, id: u32, kind: Kind, name: String, number: u32) {
        self.gear.insert(
            id,
            Gear {
                care: Care::default(),
                kind,
                name,
                number,
                place: Place::Store,
                installed: false,
                load_test: false,
                work: 0,
                main: Trip::default(),
                shed: false,
                energy: Energy::default(),
                climate: GearClimate::default(),
                health: Health::default(),
                fitting: None,
                mode: RunMode::On,
                exempt: false,
                before_trees: false,
                settling: 0,
                tree_off: false,
                tree_root: false,
                paired: None,
                takeover: 0,
                port_vlan: BTreeMap::new(),
                patched: Default::default(),
                net_os: None,
                restart: 0,
                rules: None,
                static_address: None,
                switched_off: false,
                shelf: None,
            },
        );
    }

    pub(crate) fn set_planned_os(&mut self, id: u32, os: Option<Id>) {
        if let Some(gear) = self.gear.get_mut(&id) {
            gear.net_os = os;
        }
    }

    /// Forgets a piece of gear that has been taken out and is gone for good.
    fn forget_gear(&mut self, id: u32) {
        self.gear.remove(&id);
        self.refits.remove(&id);
        self.wear.retain(|&(gear, _), _| gear != id);
        self.to_cable.remove(&id);
        self.claim();
    }

    /// Forgets a planned piece of gear altogether.
    pub(crate) fn drop_planned(&mut self, id: u32) {
        self.take_out(id);
        self.gear.remove(&id);
        self.claim();
    }

    fn next_number(&mut self) -> u32 {
        self.numbered += 1;
        self.numbered
    }

    /// The hardware of a colocation client, wherever it is.
    pub fn client_gear(&self, client: u32) -> impl Iterator<Item = (u32, &Gear)> {
        self.gear()
            .filter(move |(_, g)| matches!(g.kind, Kind::Client(c) if c.client == client))
    }

    /// Switches a colocation client's own hardware off, or back on. Returns
    /// whether any of it changed.
    pub(crate) fn switch_client(&mut self, client: u32, off: bool) -> bool {
        let mut changed = false;
        for gear in self.gear.values_mut() {
            if matches!(gear.kind, Kind::Client(c) if c.client == client)
                && gear.switched_off != off
            {
                gear.switched_off = off;
                changed = true;
            }
        }
        changed
    }

    /// Has the hardware of exactly these colocation clients switched off.
    pub(crate) fn switch_clients(&mut self, off: &BTreeSet<u32>) {
        for gear in self.gear.values_mut() {
            if let Kind::Client(c) = gear.kind {
                gear.switched_off = off.contains(&c.client);
            }
        }
    }

    /// Takes a departing client's hardware out, and they take it with them.
    pub(crate) fn hand_back(&mut self, client: u32) {
        let theirs: Vec<u32> = self.client_gear(client).map(|(id, _)| id).collect();
        for id in theirs {
            self.take_out(id);
            self.gear.remove(&id);
        }
        self.claim();
    }

    /// The next number for gear of a kind, for its name.
    fn next_of_kind(&self, kind: &Kind, name: &str) -> u32 {
        // Modular devices are switches and routers like any others.
        let same = std::mem::discriminant(kind);
        let alike = |other: &Kind| match kind.is_switch() {
            true => other.is_switch(),
            false => std::mem::discriminant(other) == same,
        };
        let highest = self
            .gear
            .values()
            .filter(|g| alike(&g.kind))
            // Each role in the power chain is numbered by itself.
            // So are routers, apart from switches.
            .filter(|g| {
                !(matches!(g.kind, Kind::Unit(_) | Kind::Cooler(_)) || g.kind.is_switch())
                    || g.name == name
            })
            .map(|g| g.number)
            .max();
        highest.unwrap_or(0) + 1
    }

    /// Puts something in the store that nobody paid for.
    pub(crate) fn gift(
        &mut self,
        registry: &Registry,
        rng: &mut Rng,
        part: &Id,
        length_m: u16,
        count: u16,
    ) {
        let order = Order {
            number: 0,
            name: String::new(),
            lines: vec![crate::server::Line {
                goods: Goods::Part {
                    part: part.clone(),
                    length_m,
                },
                count,
                paid_each: crate::Money::ZERO,
            }],
            ordered_tick: 0,
            arrives_tick: 0,
            supplies: false,
            before_trees: false,
            exempt: false,
        };
        self.receive(registry, rng, &order);
        self.claim();
    }

    /// What a way of beginning gives, numbered apart: what a player orders is
    /// numbered from one, whatever the start gave at their level.
    pub(crate) fn gift_at_start(
        &mut self,
        registry: &Registry,
        rng: &mut Rng,
        part: &Id,
        length_m: u16,
        count: u16,
    ) {
        let ordered = self.numbered;
        let given = self.gear.range(FIRST_GIFT..).count();
        self.numbered = FIRST_GIFT + u32::try_from(given).unwrap_or(0);
        self.gift(registry, rng, part, length_m, count);
        self.numbered = ordered;
    }

    /// Equipment that a way of beginning has in place, put in the store for
    /// now and numbered apart like its gifts. Returns what was added.
    pub(crate) fn fit_at_start(
        &mut self,
        registry: &Registry,
        rng: &mut Rng,
        goods: Goods,
        (name, count): (&str, u16),
    ) -> Vec<u32> {
        let before: BTreeSet<u32> = self.gear.keys().copied().collect();
        let ordered = self.numbered;
        let given = self.gear.range(FIRST_GIFT..).count();
        self.numbered = FIRST_GIFT + u32::try_from(given).unwrap_or(0);
        let order = Order {
            number: 0,
            name: name.to_owned(),
            lines: vec![crate::server::Line {
                goods,
                count,
                paid_each: crate::Money::ZERO,
            }],
            ordered_tick: 0,
            arrives_tick: 0,
            supplies: false,
            before_trees: false,
            exempt: false,
        };
        self.receive(registry, rng, &order);
        self.claim();
        self.numbered = ordered;
        self.gear
            .keys()
            .filter(|id| !before.contains(id))
            .copied()
            .collect()
    }

    /// Takes in a delivery: equipment goes to the store, and small things
    /// become spares.
    pub(crate) fn receive(&mut self, registry: &Registry, rng: &mut Rng, order: &Order) {
        for line in &order.lines {
            for _ in 0..line.count {
                let (kind, name) = match &line.goods {
                    Goods::Server(design) => {
                        let figures = crate::server::report(registry, design).figures;
                        let kind = Kind::Server {
                            design: (**design).clone(),
                            idle_w: figures.idle_w,
                            max_w: figures.max_w,
                        };
                        (kind, order.name.clone())
                    }
                    Goods::Client(gear) => (Kind::Client(*gear), order.name.clone()),
                    Goods::Chassis(design) => {
                        let build = design.build.clone();
                        let routes =
                            assembled(registry, &build).is_some_and(|s| s.routing.is_some());
                        let name = if routes { ROUTER } else { "" };
                        (Kind::Chassis(Box::new(build)), name.to_owned())
                    }
                    Goods::Part { part, length_m } => {
                        let kind = if registry.rack.contains_key(part) {
                            Kind::Rack(part.clone())
                        } else if registry.switch.contains_key(part) {
                            Kind::Switch(part.clone())
                        } else if registry.pdu.contains_key(part) {
                            Kind::Pdu(part.clone())
                        } else if registry.panel.contains_key(part) {
                            Kind::Panel(part.clone())
                        } else if registry.power_unit.contains_key(part) {
                            Kind::Unit(part.clone())
                        } else if registry.cooling_unit.contains_key(part) {
                            Kind::Cooler(part.clone())
                        } else if let Some(wear) = drives::delivered(registry, rng, part) {
                            self.shelve_drive(part.clone(), wear);
                            continue;
                        } else {
                            let stock = Stock {
                                part: part.clone(),
                                length_m: *length_m,
                            };
                            *self.spares.entry(stock).or_default() += 1;
                            continue;
                        };
                        // A unit of the power chain is known by what it does.
                        let name = registry
                            .power_unit
                            .get(part)
                            .map(|u| u.spec.item.role.name())
                            .or_else(|| {
                                let switch = registry.switch.get(part)?;
                                switch.spec.item.routing.map(|_| ROUTER)
                            })
                            .or_else(|| {
                                let cooler = registry.cooling_unit.get(part);
                                cooler.map(|c| c.spec.item.role.name())
                            })
                            .map_or_else(String::new, ToOwned::to_owned);
                        (kind, name)
                    }
                };
                let number = self.next_of_kind(&kind, &name);
                let id = self.next_number();
                if let Kind::Server { design, .. } = &kind {
                    for fit in design.parts() {
                        let wear = drives::delivered(registry, rng, &fit.part);
                        // Only the drives that come worn need noting.
                        if let Some(wear) = wear.filter(|w| *w != DriveWear::default()) {
                            self.wear.insert((id, fit.slot), wear);
                        }
                    }
                }
                self.gear.insert(
                    id,
                    Gear {
                        care: Care::default(),
                        kind,
                        name,
                        number,
                        place: Place::Store,
                        installed: false,
                        load_test: false,
                        work: 0,
                        main: Trip::default(),
                        shed: false,
                        energy: Energy::default(),
                        climate: GearClimate::default(),
                        health: Health::default(),
                        fitting: None,
                        mode: RunMode::On,
                        exempt: order.exempt,
                        net_os: match &line.goods {
                            Goods::Chassis(design) => design.os.clone(),
                            _ => None,
                        },
                        restart: 0,
                        before_trees: order.before_trees,
                        settling: 0,
                        tree_off: false,
                        tree_root: false,
                        paired: None,
                        takeover: 0,
                        port_vlan: BTreeMap::new(),
                        patched: Default::default(),
                        rules: None,
                        static_address: None,
                        switched_off: false,
                        shelf: None,
                    },
                );
            }
        }
    }
}
