//! The fields of each kind of content. See `docs/MODDING.md`.
//!
//! Power is in watts or milliwatts, data rates in Mb/s or MB/s and lengths in
//! millimetres. All quantities are whole numbers.

use serde::{Deserialize, Serialize};

use crate::geom::{Axis, Edge, Rect, Tile};
use crate::{Date, Id};

macro_rules! spec {
    ($(#[$meta:meta])* pub struct $name:ident { $($(#[$field_meta:meta])* pub $field:ident: $type:ty,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $($(#[$field_meta])* pub $field: $type,)*
        }
    };
}

macro_rules! choice {
    ($(#[$meta:meta])* pub enum $name:ident { $($variant:ident,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant,)* }
    };
}

choice! { pub enum FormFactorUse { Board, Psu, } }
choice! { pub enum Airflow { Low, High, } }
choice! {
    /// Where a board's management controller is reached: through a port of
    /// its own, or through the second network port on the board.
    pub enum Management { Dedicated, Shared, }
}
choice! { pub enum PortType { Rj45, SfpPlus, Sfp28, Qsfp28, Qsfp56, Qsfp112, } }
choice! { pub enum DriveInterface { Sata, Sas, NvmeU2, NvmeM2, } }
choice! {
    /// `Lff` is 3.5 inch and `Sff` is 2.5 inch.
    pub enum DriveForm { Lff, Sff, M2, }
}
choice! { pub enum Media { Hdd, Ssd, } }
choice! {
    /// What a drive is built for. Consumer drives are cheap, enterprise drives
    /// last, and performance drives are quick.
    pub enum DriveGrade { Consumer, Enterprise, Performance, }
}
choice! { pub enum ControllerMode { Hba, Raid, } }
choice! { pub enum RaidLevel { Raid0, Raid1, Raid5, Raid6, Raid10, } }
choice! {
    /// What an operating system's licence is counted by.
    pub enum LicenceUnit { Server, Core, Client, Terabyte, }
}
choice! {
    /// What a utility connection brings in.
    pub enum Service { Power, Internet, Water, }
}
choice! {
    /// What a cable tray holds. Power and data cables are kept apart.
    pub enum TrayCarries { Power, Data, Pipe, ColdDuct, HotDuct, }
}
choice! { pub enum TrayMount { Overhead, Underfloor, } }
choice! {
    /// The power socket on the back of a supply or a switch. `C14` takes a cord
    /// from a C13 outlet and `C20` one from a C19 outlet.
    pub enum Inlet { C14, C20, }
}
choice! {
    /// What a cable is made for. `Copper`, `Dac`, `Multimode` and
    /// `Singlemode` carry data, a `Cord` joins a device to a PDU outlet and a
    /// `Feed` joins a breaker to a PDU.
    pub enum Medium { Copper, Dac, Multimode, Singlemode, Cord, Feed, Feeder, Refrigerant, Pipe, }
}

spec! {
    /// A CPU socket.
    pub struct Socket {}
}

spec! {
    /// A kind of memory module that cannot be mixed with other kinds.
    pub struct MemoryType {}
}

spec! {
    pub struct FormFactor {
        pub applies_to: FormFactorUse,
    }
}

spec! {
    /// A group of identical network ports.
    pub struct NetPorts {
        pub count: u8,
        pub speed_mbps: u32,
        pub port: PortType,
    }
}

spec! {
    pub struct Chassis {
        pub rack_units: u8,
        /// How many servers share the case and its power supplies. A design
        /// describes one of them, and every one is built the same. The drive
        /// bays and card slots are those of each.
        #[serde(default = "one")]
        pub nodes: u8,
        pub board_form_factors: Vec<Id>,
        pub psu_form_factor: Id,
        pub psu_bays: u8,
        /// 3.5 inch SATA or SAS bays.
        #[serde(default)]
        pub lff_bays: u8,
        /// 2.5 inch SATA or SAS bays.
        #[serde(default)]
        pub sff_bays: u8,
        /// 2.5 inch U.2 NVMe bays.
        #[serde(default)]
        pub u2_bays: u8,
        pub expansion_slots: u8,
        pub full_height_cards: bool,
        pub max_card_length_mm: u16,
        pub max_cooler_height_mm: u16,
        /// Passive heatsinks only work in high airflow.
        pub airflow: Airflow,
        pub fan_power_w: u16,
        /// Drives can be changed while the server runs.
        #[serde(default)]
        pub hot_swap_drives: bool,
        /// A power supply can be changed while another carries the server.
        #[serde(default)]
        pub hot_swap_psus: bool,
        /// A fan can be changed while the server runs.
        #[serde(default)]
        pub hot_swap_fans: bool,
        /// A tower or desktop case. It goes in a rack only standing on a rack
        /// shelf, and its `rack_units` count the shelf under it.
        #[serde(default)]
        pub tower: bool,
    }
}

spec! {
    pub struct PcieSlot {
        pub lanes: u8,
        #[serde(rename = "gen")]
        pub generation: u8,
        /// The slot only works when this many CPUs are installed.
        #[serde(default = "one")]
        pub needs_cpus: u8,
    }
}

fn consumer() -> DriveGrade {
    DriveGrade::Consumer
}

fn usual_failures() -> u16 {
    150
}

fn one() -> u8 {
    1
}

spec! {
    pub struct Motherboard {
        pub form_factor: Id,
        pub socket: Id,
        pub cpu_sockets: u8,
        pub memory_type: Id,
        pub dimm_slots: u8,
        pub channels_per_cpu: u8,
        pub max_dimm_gb: u32,
        #[serde(default)]
        pub pcie_slots: Vec<PcieSlot>,
        #[serde(default)]
        pub sata_ports: u8,
        #[serde(default)]
        pub m2_slots: u8,
        #[serde(default)]
        pub u2_ports: u8,
        #[serde(default)]
        pub onboard_nics: Vec<NetPorts>,
        /// The management controller, which can restart the server and read
        /// its sensors over the network. None means the board has none.
        #[serde(default)]
        pub management: Option<Management>,
        pub power_w: u16,
        /// Where everything sits. Without one the game arranges the board.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub layout: Option<BoardLayout>,
    }
}

/// Sizes of what a board layout places, in tenths of a millimetre.
pub mod board_size {
    pub const DIMM: (i32, i32) = (1330, 50);
    /// From one memory slot of a bank to the next.
    pub const DIMM_PITCH: i32 = 67;
    pub const M2: (i32, i32) = (800, 150);
    pub const PCIE_HEIGHT: i32 = 150;

    /// An expansion slot is longer the more lanes it is wired for.
    pub fn pcie_length(lanes: u8) -> i32 {
        match lanes {
            9.. => 890,
            5..=8 => 560,
            2..=4 => 390,
            _ => 250,
        }
    }
}

choice! {
    /// Something on a board that is only there to be looked at. `Sata`, `U2`
    /// and `Io` show the board's own number of connectors or ports.
    pub enum DetailKind { Io, Heatsink, Vrm, Chip, Sata, U2, Power, Battery, Header, }
}

spec! {
    pub struct BoardDetail {
        pub kind: DetailKind,
        /// Left, top, width and height.
        pub area: [u16; 4],
    }
}

spec! {
    /// Memory slots stacked one below the other.
    pub struct DimmBank {
        pub at: [u16; 2],
        pub count: u8,
    }
}

spec! {
    /// A motherboard seen from above, in millimetres. The rear of the board is
    /// on the left and the front on the right. Places are top left corners,
    /// listed in the order of the slots they are for.
    pub struct BoardLayout {
        /// Rear to front, then across.
        pub size: [u16; 2],
        /// The board's color, as `#rrggbb`.
        pub color: String,
        /// The side of the square that a processor and its cooler take up.
        pub socket_mm: u16,
        pub cpus: Vec<[u16; 2]>,
        pub dimms: Vec<DimmBank>,
        #[serde(default)]
        pub pcie: Vec<[u16; 2]>,
        #[serde(default)]
        pub m2: Vec<[u16; 2]>,
        #[serde(default)]
        pub details: Vec<BoardDetail>,
    }
}

impl BoardLayout {
    /// The color as red, green and blue, if it is written correctly.
    pub fn rgb(&self) -> Option<[u8; 3]> {
        let hex = self.color.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(hex, 16).ok()?;
        Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
    }
}

spec! {
    pub struct Cpu {
        pub socket: Id,
        pub cores: u16,
        pub threads: u16,
        pub base_mhz: u32,
        pub boost_mhz: u32,
        pub idle_w: u16,
        pub tdp_w: u16,
        pub memory_types: Vec<Id>,
        pub memory_channels: u8,
        /// Most CPUs of this model that can work together on one board.
        pub max_sockets: u8,
        pub pcie_lanes: u16,
        pub pcie_gen: u8,
        /// Relative multi-core performance.
        pub compute_score: u32,
    }
}

spec! {
    pub struct Memory {
        pub memory_type: Id,
        pub capacity_gb: u32,
        pub speed_mt: u32,
        pub power_mw: u32,
    }
}

spec! {
    pub struct Drive {
        pub interface: DriveInterface,
        pub form: DriveForm,
        pub media: Media,
        pub capacity_gb: u32,
        pub read_mbs: u32,
        pub write_mbs: u32,
        pub iops: u32,
        pub idle_mw: u32,
        pub active_mw: u32,
        /// Rated lifetime writes of a solid state drive, in terabytes.
        #[serde(default)]
        pub endurance_tbw: Option<u32>,
        #[serde(default = "consumer")]
        pub grade: DriveGrade,
        /// The chance that one fails within a year of use, in hundredths of a
        /// percent.
        #[serde(default = "usual_failures")]
        pub yearly_failure_bp: u16,
    }
}

spec! {
    /// A storage controller card.
    pub struct Controller {
        pub mode: ControllerMode,
        pub interfaces: Vec<DriveInterface>,
        pub drive_ports: u8,
        #[serde(default)]
        pub raid_levels: Vec<RaidLevel>,
        pub pcie_lanes: u8,
        pub pcie_gen: u8,
        pub power_w: u16,
    }
}

spec! {
    pub struct Nic {
        pub ports: NetPorts,
        pub pcie_lanes: u8,
        pub pcie_gen: u8,
        pub low_profile: bool,
        pub length_mm: u16,
        pub power_w: u16,
    }
}

spec! {
    pub struct Accelerator {
        pub pcie_lanes: u8,
        pub pcie_gen: u8,
        /// Expansion slots the card covers.
        pub slots: u8,
        pub low_profile: bool,
        pub length_mm: u16,
        pub memory_gb: u16,
        pub idle_w: u16,
        pub tdp_w: u16,
        pub ai_score: u32,
        pub video_score: u32,
        /// Needs its own power cable from the power supply.
        pub aux_power: bool,
    }
}

spec! {
    pub struct Psu {
        pub form_factor: Id,
        pub watts: u16,
        /// Efficiency in tenths of a percent at 20%, 50% and 100% load.
        pub efficiency_20: u16,
        pub efficiency_50: u16,
        pub efficiency_100: u16,
        #[serde(default = "usual_inlet")]
        pub inlet: Inlet,
        /// The lowest mains voltage the supply works on.
        #[serde(default = "any_voltage")]
        pub min_volts: u16,
    }
}

fn usual_diesel() -> u32 {
    100
}

fn usual_inlet() -> Inlet {
    Inlet::C14
}

fn any_voltage() -> u16 {
    100
}

spec! {
    /// A cabinet that equipment is mounted in. It takes one floor tile.
    pub struct Rack {
        /// Height in rack units.
        pub units: u8,
        /// Places beside the rails for power strips that take no rack units.
        #[serde(default)]
        pub side_slots: u8,
        /// A cabinet, closed at the sides, which keeps the hot air behind it
        /// from coming round to the front. An open frame lets much of it by.
        #[serde(default)]
        pub enclosed: bool,
        /// Room taken in the store.
        pub store_units: u16,
        /// The start of four sprite names, which end in `_0` to `_3` for the
        /// way the front faces as seen: down right, down left, up left and up
        /// right.
        pub sprite: Id,
    }
}

choice! {
    /// Which sort of modular chassis: a core switch or a core router.
    pub enum NetFamily { Switch, Router, }
}
choice! {
    /// What a module of a modular chassis does.
    pub enum NetRole { Supervisor, Fabric, LineCard, PowerSupply, FanTray, }
}
choice! {
    /// What a network operating system can run on.
    pub enum NetPlatform { EdgeRouter, CoreRouter, CoreSwitch, }
}

spec! {
    /// The case of a modular core switch or router, with its slots. It does
    /// nothing until modules are fitted.
    pub struct NetChassis {
        pub family: NetFamily,
        /// At least one for each line card slot, which is drawn as a row.
        pub rack_units: u8,
        pub supervisor_slots: u8,
        pub fabric_slots: u8,
        pub card_slots: u8,
        pub supply_slots: u8,
        pub fan_slots: u8,
        /// The fan trays it takes to keep it cool. Any more are spares.
        pub fans_needed: u8,
        /// What the empty case draws.
        pub idle_w: u16,
    }
}

spec! {
    /// A part that goes into a modular chassis.
    pub struct NetModule {
        pub role: NetRole,
        /// The sorts of chassis it fits. Empty fits both.
        #[serde(default)]
        pub families: Vec<NetFamily>,
        #[serde(default)]
        pub idle_w: u16,
        #[serde(default)]
        pub max_w: u16,
        /// A line card's ports.
        #[serde(default)]
        pub ports: Vec<NetPorts>,
        /// What a fabric module switches, in Gb/s, counting both ways.
        #[serde(default)]
        pub capacity_gbps: u32,
        /// What a supervisor forwards, in millions of packets a second.
        #[serde(default)]
        pub mpps: u32,
        /// What a power supply gives.
        #[serde(default)]
        pub watts: u16,
        /// A power supply's socket.
        #[serde(default = "usual_inlet")]
        pub inlet: Inlet,
    }
}

spec! {
    /// An operating system for routers and modular equipment, other than the
    /// maker's own.
    pub struct NetOs {
        pub runs_on: Vec<NetPlatform>,
        /// The licence and support fee a month for each device, in hundredths.
        #[serde(default)]
        pub fee_cents: i64,
        /// How long a device is down while it restarts.
        pub restart_minutes: u8,
        /// Packets it forwards, in percent of what the maker's system does.
        pub forwarding_percent: u16,
        /// How often it is found to have a hole, in percent of the maker's
        /// own system.
        #[serde(default = "usual_weakness")]
        pub weakness_percent: u16,
        /// Whether a modular switch running it can work as one of a pair.
        #[serde(default)]
        pub pairing: bool,
        /// How long a router running it takes over from the other of its
        /// pair.
        #[serde(default = "usual_takeover")]
        pub takeover_minutes: u8,
    }
}

/// How often the maker's own system is found to have a hole, to compare with.
pub const MAKERS_WEAKNESS_PERCENT: u16 = 100;

fn usual_weakness() -> u16 {
    MAKERS_WEAKNESS_PERCENT
}

/// How long a maker's own system takes to take over from a failed router.
pub const MAKERS_TAKEOVER_MINUTES: u8 = 3;

fn usual_takeover() -> u8 {
    MAKERS_TAKEOVER_MINUTES
}

choice! {
    /// What sort of router a piece of network equipment is.
    pub enum Routing { Edge, Core, }
}

choice! {
    /// How a switch keeps spare cables from making a loop, and how fast it
    /// takes a spare into use: not at all, in about a minute, or at once.
    pub enum SpanningTree { None, Classic, Rapid, }
}

spec! {
    pub struct Switch {
        /// Set for a router. A server or switch that is new to the rules gets
        /// online only through a router on the internet line.
        #[serde(default)]
        pub routing: Option<Routing>,
        /// For a switch: the spanning tree it runs. The rapid kind if left
        /// out.
        #[serde(default)]
        pub spanning_tree: Option<SpanningTree>,
        /// For a switch: whether two of the model can work as a pair, sharing
        /// aggregation groups.
        #[serde(default)]
        pub pairing: bool,
        /// For a router: how many internet lines it takes. Without it, 2 for
        /// an edge router and 8 for a core one.
        #[serde(default)]
        pub lines: Option<u8>,
        /// The most it can switch, in Gb/s, counting traffic both ways as
        /// makers do. Without it, it keeps up with all its ports.
        #[serde(default)]
        pub capacity_gbps: Option<u32>,
        /// The most packets it can forward, in millions a second.
        #[serde(default)]
        pub mpps: Option<u32>,
        /// What it can filter out of an attack on a client behind it, in
        /// Gb/s. A router has a little; a firewall made for it has much more.
        #[serde(default)]
        pub filter_gbps: Option<u32>,
        pub rack_units: u8,
        pub ports: Vec<NetPorts>,
        pub idle_w: u16,
        pub max_w: u16,
        /// Power cords it takes. With two, one can fail.
        pub inlets: u8,
        #[serde(default = "usual_inlet")]
        pub inlet: Inlet,
    }
}

spec! {
    /// A power distribution unit: outlets in a rack, fed by one circuit.
    pub struct Pdu {
        pub regions: Vec<Id>,
        /// What its feed is rated for.
        pub amps: u16,
        /// Poles of the breaker that feeds it.
        pub poles: u8,
        #[serde(default)]
        pub c13_outlets: u8,
        #[serde(default)]
        pub c19_outlets: u8,
        /// Rack units taken. Zero hangs in a side slot.
        pub rack_units: u8,
        /// With a battery the strip is a UPS: what it feeds stays on while
        /// the battery lasts.
        #[serde(default)]
        pub battery_wh: u32,
    }
}

choice! {
    /// What a piece of the power chain does. The transformer, generator and
    /// fuel tank stand in the yard; the rest indoors.
    pub enum UnitRole {
        Transformer,
        TransferSwitch,
        Ups,
        BatteryCabinet,
        Generator,
        FuelTank,
    }
}

impl UnitRole {
    /// What it is called in data files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Transformer => "transformer",
            Self::TransferSwitch => "transfer_switch",
            Self::Ups => "ups",
            Self::BatteryCabinet => "battery_cabinet",
            Self::Generator => "generator",
            Self::FuelTank => "fuel_tank",
        }
    }

    pub const fn outdoors(self) -> bool {
        matches!(self, Self::Transformer | Self::Generator | Self::FuelTank)
    }
}

spec! {
    /// A piece of the power chain that stands on the floor or in the yard.
    pub struct PowerUnit {
        pub regions: Vec<Id>,
        pub role: UnitRole,
        /// The most it carries, in kilowatts. Batteries and tanks carry none.
        #[serde(default)]
        pub kw: u32,
        /// UPS and battery cabinet: usable energy.
        #[serde(default)]
        pub battery_wh: u32,
        /// Fuel tank, or a generator's own base tank.
        #[serde(default)]
        pub tank_litres: u32,
        /// Generator: diesel burnt at no load and at full load.
        #[serde(default)]
        pub idle_ml_per_hour: u32,
        #[serde(default)]
        pub full_ml_per_hour: u32,
        pub store_units: u16,
    }
}

spec! {
    /// An electrical panel on a wall, fed by the utility.
    pub struct Panel {
        pub regions: Vec<Id>,
        /// The main breaker, per phase.
        pub main_amps: u16,
        /// Places for breaker poles.
        pub slots: u8,
        pub store_units: u16,
    }
}

spec! {
    /// A shelf fitted in a rack for a tower case to stand on. It is kept in
    /// the store until a tower is put in a rack, and goes back with it.
    pub struct RackShelf {
        /// The tallest tower it holds, in rack units with the shelf.
        pub most_units: u8,
    }
}

spec! {
    pub struct Breaker {
        pub regions: Vec<Id>,
        pub amps: u16,
        /// One pole feeds one phase. Two or three use that many.
        pub poles: u8,
    }
}

spec! {
    /// The longest run of a copper cable at some speed.
    pub struct Reach {
        pub speed_mbps: u32,
        pub metres: u16,
    }
}

spec! {
    /// Cable bought by the length. The listing's price is for the ends.
    pub struct Cable {
        pub medium: Medium,
        /// The lengths it is sold in, in metres, shortest first.
        pub lengths_m: Vec<u16>,
        /// Added to the price for each metre.
        pub price_per_m: i64,
        /// Copper only: the speeds it carries, and how far.
        #[serde(default)]
        pub reach: Vec<Reach>,
        /// DAC only: the cage both of its fixed ends fit.
        #[serde(default)]
        pub port: Option<PortType>,
        /// DAC only.
        #[serde(default)]
        pub speed_mbps: Option<u32>,
        /// Cords only: the device socket they fit.
        #[serde(default)]
        pub inlet: Option<Inlet>,
    }
}

spec! {
    /// A module that turns a cage into a fiber port.
    pub struct Transceiver {
        pub port: PortType,
        pub speed_mbps: u32,
        /// `multimode` or `singlemode`.
        pub fiber: Medium,
        pub reach_m: u32,
    }
}

spec! {
    /// The mains in a part of the world.
    pub struct Region {
        /// From one phase to neutral.
        pub phase_volts: u16,
        /// From one phase to another.
        pub line_volts: u16,
        /// What a litre of diesel usually costs, in cents.
        #[serde(default = "usual_diesel")]
        pub diesel_cents: u32,
        pub hertz: u8,
        /// Load above this share of a breaker's rating draws a warning.
        pub continuous_percent: u16,
        /// A breaker never trips at or below this share of its rating.
        pub hold_percent: u16,
        /// What the air outside is like.
        #[serde(default)]
        pub climate: Weather,
    }
}

/// The usual temperature outside through a year, in tenths of a degree
/// Celsius.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weather {
    /// The mean of each month, from January.
    pub month_tenths: [i16; 12],
    /// How far the warmest and coldest hours of a day are from its mean.
    pub swing_tenths: u16,
    /// How far the wet bulb temperature is below the air's on a warm day,
    /// which is as cool as evaporating water can make anything.
    #[serde(default = "usual_wet_bulb")]
    pub wet_bulb_below_tenths: u16,
    /// For each month from January, the relative humidity that the outdoor
    /// air comes to once it is as warm as a room, in percent. Cold air is
    /// dry once warmed.
    #[serde(default = "usual_humidity")]
    pub month_humidity: [u8; 12],
}

choice! {
    /// A part of the world, for the map.
    pub enum Continent {
        NorthAmerica,
        SouthAmerica,
        Europe,
        Africa,
        Asia,
        Oceania,
    }
}

/// How often each kind of disaster strikes a place, in times in ten years.
/// Zero for never.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hazards {
    #[serde(default)]
    pub hurricane: u8,
    #[serde(default)]
    pub tornado: u8,
    /// Blizzards and ice storms.
    #[serde(default)]
    pub blizzard: u8,
    #[serde(default)]
    pub flood: u8,
    #[serde(default)]
    pub wildfire: u8,
    #[serde(default)]
    pub quake: u8,
    /// Waves from the sea after a quake. Only coasts are in danger.
    #[serde(default)]
    pub tsunami: u8,
    /// Failures of the whole region's grid.
    #[serde(default)]
    pub blackout: u8,
    /// Spells of extreme heat or cold beyond the usual.
    #[serde(default)]
    pub extreme: u8,
}

spec! {
    /// A place where land can be bought: a city, with its state or country.
    /// Percentages are of the base game's figures.
    pub struct Place {
        pub continent: Continent,
        /// The state, province or country the city is in.
        pub area: String,
        /// The name of a data center region there, such as "US East".
        #[serde(default)]
        pub cloud: String,
        /// The two-letter code of the country, which picks the currency.
        pub country: String,
        /// Whose mains it is on: a `region`.
        pub standard: Id,
        /// Where it is on the map, in tenths of a degree north and east.
        pub lat_tenths: i16,
        pub lon_tenths: i16,
        /// What land costs.
        #[serde(default = "a_hundred")]
        pub land_percent: u16,
        /// What power costs.
        #[serde(default = "a_hundred")]
        pub power_percent: u16,
        /// What staff are paid.
        #[serde(default = "a_hundred")]
        pub wage_percent: u16,
        /// Tax on the profit of the site, in percent.
        #[serde(default)]
        pub tax_percent: u8,
        /// How well the place is connected to the rest of the world, in
        /// percent. More means cheaper and quicker lines.
        #[serde(default = "a_hundred")]
        pub network_percent: u16,
        #[serde(default)]
        pub climate: Weather,
        #[serde(default)]
        pub hazards: Hazards,
    }
}

const fn a_hundred() -> u16 {
    100
}

choice! {
    /// The kinds of disaster that can strike a site.
    pub enum Hazard {
        Hurricane,
        Tornado,
        Blizzard,
        Flood,
        Wildfire,
        Quake,
        Tsunami,
        Blackout,
        Extreme,
    }
}

spec! {
    /// Something a site can have built against a kind of disaster. Money is in
    /// whole currency units.
    pub struct Safeguard {
        pub protects: Hazard,
        pub price: i64,
        /// Charged by the month.
        pub monthly: i64,
        /// How much of the damage it prevents, in percent.
        pub cut_percent: u8,
    }
}

spec! {
    /// A policy that pays for part of what disasters cost. The premium is a
    /// month's `monthly_per_risk` for each point of a place's risk (the sum of
    /// how often each disaster strikes it in ten years).
    pub struct Policy {
        pub monthly_per_risk: i64,
        /// The share of the cost of clearing up that it pays, in percent.
        pub cover_percent: u8,
    }
}

spec! {
    /// A rough outline of land for the world map: corners in tenths of a
    /// degree east and north.
    pub struct Landmass {
        pub points: Vec<[i16; 2]>,
    }
}

const fn usual_humidity() -> [u8; 12] {
    [45; 12]
}

const fn usual_wet_bulb() -> u16 {
    55
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            month_tenths: [20, 30, 70, 110, 150, 190, 210, 210, 170, 120, 70, 30],
            swing_tenths: 40,
            wet_bulb_below_tenths: usual_wet_bulb(),
            month_humidity: usual_humidity(),
        }
    }
}

choice! {
    /// What a piece of cooling equipment does, and with that where it goes.
    pub enum CoolingRole {
        ExhaustFan,
        WallUnit,
        IndoorUnit,
        Crac,
        Condenser,
        Rooftop,
        Chiller,
        WaterChiller,
        Tower,
        DryCooler,
        Pump,
        Crah,
        Evaporative,
        WaterTank,
        InRow,
        InRowWater,
        Cdu,
        Manifold,
        RearDoor,
        Humidifier,
        Dehumidifier,
    }
}

impl CoolingRole {
    /// Whether it hangs on a wall.
    pub const fn hangs(self) -> bool {
        matches!(
            self,
            Self::ExhaustFan | Self::WallUnit | Self::IndoorUnit | Self::Evaporative
        )
    }

    /// What it is called in data files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ExhaustFan => "exhaust_fan",
            Self::WallUnit => "wall_unit",
            Self::IndoorUnit => "indoor_unit",
            Self::Crac => "crac",
            Self::Condenser => "condenser",
            Self::Rooftop => "rooftop",
            Self::Chiller => "chiller",
            Self::WaterChiller => "water_chiller",
            Self::Tower => "tower",
            Self::DryCooler => "dry_cooler",
            Self::Pump => "pump",
            Self::Crah => "crah",
            Self::Evaporative => "evaporative",
            Self::WaterTank => "water_tank",
            Self::InRow => "in_row",
            Self::InRowWater => "in_row_water",
            Self::Cdu => "cdu",
            Self::Manifold => "manifold",
            Self::RearDoor => "rear_door",
            Self::Humidifier => "humidifier",
            Self::Dehumidifier => "dehumidifier",
        }
    }

    /// Whether it takes a circuit of its own from a panel. A condenser is
    /// powered along its lines by the unit it serves.
    pub const fn takes_power(self) -> bool {
        !matches!(
            self,
            Self::Condenser | Self::WaterTank | Self::Manifold | Self::RearDoor
        )
    }

    /// Whether it takes heat out of the air of a room, or blows it out.
    pub const fn moves_air(self) -> bool {
        matches!(
            self,
            Self::ExhaustFan
                | Self::WallUnit
                | Self::IndoorUnit
                | Self::Crac
                | Self::Rooftop
                | Self::Crah
                | Self::Evaporative
                | Self::InRow
                | Self::InRowWater
        )
    }

    /// Whether it is part of a chilled water loop, joined by pipes.
    pub const fn on_water_loop(self) -> bool {
        matches!(
            self,
            Self::Chiller
                | Self::WaterChiller
                | Self::Tower
                | Self::DryCooler
                | Self::Pump
                | Self::Crah
                | Self::InRowWater
                | Self::Cdu
                | Self::Manifold
                | Self::RearDoor
        )
    }

    /// Whether it takes cold water from a loop and gives it back warm.
    pub const fn uses_chilled_water(self) -> bool {
        matches!(
            self,
            Self::Crah | Self::InRowWater | Self::Cdu | Self::RearDoor
        )
    }

    /// Whether it is fitted to a rack rather than standing by itself.
    pub const fn fits_a_rack(self) -> bool {
        matches!(self, Self::Manifold | Self::RearDoor)
    }

    /// Whether lines join it to a condenser.
    pub const fn needs_condenser(self) -> bool {
        matches!(self, Self::IndoorUnit | Self::Crac | Self::InRow)
    }
}

spec! {
    /// A fan, an air conditioner or a part of one.
    pub struct CoolingUnit {
        pub regions: Vec<Id>,
        pub role: CoolingRole,
        /// The most heat it takes away, in watts. For a condenser, the most
        /// it can give off. A fan has none: what it moves depends on how much
        /// colder it is outside.
        #[serde(default)]
        pub cooling_w: u32,
        /// What it draws working flat out.
        #[serde(default)]
        pub power_w: u32,
        /// What a fan carries off for each degree between inside and out, in
        /// watts.
        #[serde(default)]
        pub exchange_w_per_k: u32,
        /// How many units can share a condenser's coil.
        #[serde(default)]
        pub circuits: u8,
        /// Made to stand on a roof, over a room, and nowhere else.
        #[serde(default)]
        pub roof: bool,
        /// The heat a pump, or the pump built into a chiller, can carry round
        /// a chilled water loop, in watts.
        #[serde(default)]
        pub pump_w: u32,
        /// How many pairs of water pipes can be joined to it.
        #[serde(default)]
        pub connections: u8,
        /// The water it evaporates for each kilowatt hour of heat it gets rid
        /// of, in millilitres.
        #[serde(default)]
        pub water_ml_per_kwh: u32,
        /// What a water tank holds, in litres.
        #[serde(default)]
        pub tank_litres: u32,
        /// For humidifiers, dehumidifiers and units that hold humidity: how
        /// many points of relative humidity it can move in an hour in a room
        /// of eighty tiles.
        #[serde(default)]
        pub humidity_points: u8,
        /// The unit given free to companies saved before there was cooling.
        #[serde(default)]
        pub starter: bool,
        pub store_units: u16,
    }
}

spec! {
    /// A currency money can be shown in.
    pub struct Currency {
        pub symbol: String,
        /// Whether the symbol follows the number, after a space.
        #[serde(default)]
        pub after: bool,
        /// What a thousand of the simulation's units come to.
        pub per_thousand: u32,
        /// 2 to show hundredths, or 0 to show whole units.
        pub decimals: u8,
        /// The two-letter countries that use it.
        #[serde(default)]
        pub countries: Vec<String>,
    }
}

spec! {
    /// Shelves for the store room, or the desks and benches of a lab. The
    /// builders put them up.
    pub struct Shelving {
        /// Per tile, in whole currency units.
        pub price: i64,
        /// Room it adds to the store.
        #[serde(default)]
        pub store_units: u16,
        /// Researchers who can sit at it, in a room that is a lab.
        #[serde(default)]
        pub seats: u8,
        /// Projects it lets the lab run at once.
        #[serde(default)]
        pub bench: u8,
        /// Whole currency units a month, charged by the day.
        #[serde(default)]
        pub monthly: i64,
        /// Points it adds to the tour score of the lobby, in a room that is
        /// marked as the lobby.
        #[serde(default)]
        pub amenity: u8,
        /// Points it adds to the comfort of a room. In a room used by staff,
        /// comfort helps them rest.
        #[serde(default)]
        pub comfort: u8,
        pub build_minutes: u16,
        /// The start of two sprite names, which end in `_x` and `_y` for the
        /// way the shelves run as seen.
        pub sprite: Id,
    }
}

spec! {
    pub struct Cooler {
        pub sockets: Vec<Id>,
        pub max_tdp_w: u16,
        pub height_mm: u16,
        pub passive: bool,
        #[serde(default)]
        pub power_mw: u32,
        /// A cold plate: it gives the processor's heat to water, so the rack
        /// needs a manifold fed by a coolant unit.
        #[serde(default)]
        pub liquid: bool,
        /// Only just up to its work: the machine feels its air this much
        /// warmer than it is, in thousandths of a degree.
        #[serde(default)]
        pub runs_warm_mk: u32,
    }
}

spec! {
    /// Indoor flooring. A tile with flooring counts as indoors.
    pub struct Flooring {
        /// Per tile, in whole currency units.
        pub price: i64,
        /// Leaves room below for cable trays.
        pub raised: bool,
        /// A raised floor panel with holes that lets cold air up.
        #[serde(default)]
        pub perforated: bool,
        pub sprite: Id,
        /// How long the builders take over one tile. Zero is at once.
        pub build_minutes: u16,
    }
}

spec! {
    /// A wall or a door, standing on the line between two tiles.
    pub struct Wall {
        /// Per tile edge, in whole currency units.
        pub price: i64,
        pub door: bool,
        /// Mesh that closes off a private cage.
        #[serde(default)]
        pub cage: bool,
        /// Closes in an aisle: it holds air in as a wall does, but is only a
        /// curtain or panel, and no wall to hang things on.
        #[serde(default)]
        pub containment: bool,
        /// How much air gets past it, in watts for each degree between the
        /// two sides. Left out, a solid wall lets almost none past.
        #[serde(default)]
        pub air_w_per_k: Option<u16>,
        /// A grille: the air of a room's cooling units gets through it.
        #[serde(default)]
        pub passes_air: bool,
        /// The start of four sprite names, which end in `_x_full`, `_y_full`,
        /// `_x_low` and `_y_low`.
        pub sprite: Id,
        /// How long the builders take over one tile edge. Zero is at once.
        pub build_minutes: u16,
    }
}

spec! {
    pub struct Tray {
        /// Per tile, in whole currency units.
        pub price: i64,
        pub carries: TrayCarries,
        pub mount: TrayMount,
        /// The number of cables that fit.
        pub capacity: u16,
        /// A duct with a vent in it, which lets air out of a cold duct or
        /// into a hot one.
        #[serde(default)]
        pub vent: bool,
        /// The start of five sprite names, which end in `_hub` and `_arm_0` to
        /// `_arm_3`. Arm 0 points toward +x as the view is rotated, then +y, -x
        /// and -y.
        pub sprite: Id,
        /// How long the builders take over one tile. Zero is at once.
        pub build_minutes: u16,
    }
}

spec! {
    /// A company that supplies power or internet access.
    pub struct Provider {}
}

spec! {
    /// One thing a provider offers. Money is in whole currency units.
    pub struct UtilityPlan {
        pub provider: Id,
        pub service: Service,
        /// Kilowatts for power, megabits per second for internet.
        pub capacity: u32,
        pub install_fee: i64,
        /// Added for each tile between the street and the building.
        pub trench_fee: i64,
        pub monthly_fee: i64,
        pub install_days: u16,
        /// The extra cost of a faster installation, if one is offered.
        #[serde(default)]
        pub express_fee: Option<i64>,
        #[serde(default)]
        pub express_days: Option<u16>,
        /// Promised availability in hundredths of a percent.
        pub uptime_bps: u16,
        /// A medium voltage supply, usable only through the company's own
        /// transformer.
        #[serde(default)]
        pub needs_transformer: bool,
        /// Water only: the price of a thousand litres, in hundredths of a
        /// currency unit.
        #[serde(default)]
        pub m3_price_cents: u32,
        /// The port an internet line is handed over on. Without one it is a
        /// copper gigabit port.
        #[serde(default)]
        pub handoff: Option<NetPorts>,
        /// Price of a kilowatt hour in thousandths of a currency unit.
        #[serde(default)]
        pub kwh_price_mills: u32,
    }
}

spec! {
    /// A utility connection that a site's building already has.
    pub struct SiteHookup {
        pub plan: Id,
        pub x: i32,
        pub y: i32,
        pub axis: Axis,
    }
}

spec! {
    /// A building that stands when the game begins.
    pub struct SiteBuilding {
        pub area: Rect,
        pub floor: Id,
        pub wall: Id,
        pub door: Id,
        /// Where on the outside walls the doors are.
        #[serde(default)]
        pub doors: Vec<Edge>,
        #[serde(default)]
        pub hookups: Vec<SiteHookup>,
        /// Rooms inside, walled all round. Their doors are in `doors` too.
        #[serde(default)]
        pub rooms: Vec<Rect>,
    }
}

spec! {
    /// A piece of countryside to build on.
    pub struct Site {
        pub width: u16,
        pub height: u16,
        /// Per tile, in whole currency units.
        pub land_price: i64,
        /// How much of the wild land has trees.
        pub tree_percent: u8,
        pub roads: Vec<Rect>,
        /// Lanes beside the roads where trucks stop.
        #[serde(default)]
        pub pull_overs: Vec<Rect>,
        /// The land owned at the start.
        pub plot: Rect,
        /// What buying a new site from this template costs where land is at
        /// its usual price, in whole currency units.
        #[serde(default)]
        pub plot_fee: i64,
        #[serde(default)]
        pub building: Option<SiteBuilding>,
    }
}

spec! {
    /// A way to begin a new game. Money is in whole currency units.
    pub struct Start {
        pub site: Id,
        pub date: Date,
        pub cash: i64,
        #[serde(default)]
        pub loan: i64,
        pub loan_limit: i64,
        /// Yearly interest in hundredths of a percent.
        pub loan_rate_bps: u32,
        /// Things that fit in the building without shelves, in store units.
        #[serde(default = "usual_floor_store")]
        pub free_store_units: u16,
        /// Cooling waiting in the store for a company whose cooling is at the
        /// technician level,
        #[serde(default)]
        pub technician_cooling: Vec<Gift>,
        /// and at the engineer level.
        #[serde(default)]
        pub engineer_cooling: Vec<Gift>,
        /// Cities the first site may be in, one for each kind of mains. The
        /// one on the game's mains is used, whatever city was picked on the
        /// map. Without any, the site is where the player picks.
        #[serde(default)]
        pub places: Vec<Id>,
        /// How long deliveries take, in percent of the usual wait.
        #[serde(default = "a_hundred")]
        pub delivery_percent: u16,
        /// How many people answer for a job each week, in percent of usual.
        #[serde(default = "a_hundred")]
        pub candidate_percent: u16,
        /// How many would-be clients come by, in percent of usual.
        #[serde(default = "a_hundred")]
        pub leads_percent: u16,
        /// How many days what the start puts in place has been running.
        #[serde(default)]
        pub age_days: u16,
        /// Cable trays already up, each a run from one tile to another.
        #[serde(default)]
        pub trays: Vec<StartTrays>,
        /// Equipment already in place and running, in the order it is put
        /// in.
        #[serde(default)]
        pub fitted: Vec<Fitted>,
        /// Pools already selling, each with its plans.
        #[serde(default)]
        pub pools: Vec<StartPool>,
        /// Plans of rack space on the racks kept for clients' own hardware,
        /// by ready-made plan.
        #[serde(default)]
        pub colo_plans: Vec<Id>,
        /// Clients already signed and in service.
        #[serde(default)]
        pub clients: Vec<StartClient>,
        /// What is already going wrong.
        #[serde(default)]
        pub faults: Vec<StartFault>,
    }
}

spec! {
    /// A run of cable tray that a start has up: along x from `from`, then
    /// along y to `to`.
    pub struct StartTrays {
        pub kind: Id,
        pub from: Tile,
        pub to: Tile,
    }
}

choice! {
    /// The way something faces, or the side of a tile a wall is on.
    pub enum Side { PosX, PosY, NegX, NegY, }
}

spec! {
    /// Equipment that a start has in place. A rack or floor unit stands at
    /// `at`, facing `facing`; a panel or wall unit hangs on the wall on the
    /// `facing` side of `at`; anything else goes in the `rack`-th rack
    /// fitted before it, counted from zero.
    pub struct Fitted {
        /// The part, or one for each kind of mains: the first the game's mains
        /// can use.
        #[serde(default)]
        pub parts: Vec<Id>,
        /// A ready-made server design, in place of a part.
        #[serde(default)]
        pub design: Option<Id>,
        /// What servers are called.
        #[serde(default)]
        pub name: String,
        #[serde(default = "one_gift")]
        pub count: u16,
        #[serde(default)]
        pub at: Option<Tile>,
        #[serde(default)]
        pub facing: Option<Side>,
        #[serde(default)]
        pub wall: bool,
        #[serde(default)]
        pub rack: Option<u16>,
        /// A rack whose space is rented to clients for their own hardware.
        #[serde(default)]
        pub colo: bool,
    }
}

spec! {
    /// A pool that a start has selling: the servers fitted under a name, and
    /// plans made from ready-made ones.
    pub struct StartPool {
        pub name: String,
        pub system: Id,
        pub servers: String,
        pub plans: Vec<Id>,
    }
}

spec! {
    /// Clients of a kind already signed to a plan, by the ready-made plan it
    /// was made from.
    pub struct StartClient {
        pub plan: Id,
        pub segment: Id,
        #[serde(default = "one_gift")]
        pub count: u16,
    }
}

choice! {
    /// Something already going wrong at the start: a power supply or a case
    /// fan that will soon die, a drive with bad sectors, memory giving errors
    /// nobody has seen, a network cable whose link comes and goes, or a
    /// cooling unit overdue for a service.
    pub enum FaultKind {
        FailingSupply,
        FailingFan,
        FailingDrive,
        MemoryErrors,
        FlappingCable,
        WornCooling,
    }
}

spec! {
    /// A fault, in the `index`-th server fitted (or for cooling, the
    /// `index`-th cooling unit), counted from zero.
    pub struct StartFault {
        pub kind: FaultKind,
        pub index: u16,
    }
}

/// Something a start gives a company: a part, and for cable a length.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gift {
    pub part: Id,
    #[serde(default)]
    pub length_m: u16,
    #[serde(default = "one_gift")]
    pub count: u16,
}

const fn one_gift() -> u16 {
    1
}

fn usual_floor_store() -> u16 {
    24
}

choice! {
    /// A kind of place in a server that parts go into.
    ///
    /// The order is the one in which parts are checked: what others depend on
    /// comes first.
    pub enum SlotKind {
        Cpu,
        Cooler,
        Memory,
        Card,
        LffBay,
        SffBay,
        U2Bay,
        M2Slot,
        Psu,
    }
}

spec! {
    /// Some of one part in a server design.
    pub struct DesignParts {
        pub slot: SlotKind,
        pub part: Id,
        #[serde(default = "one")]
        pub count: u8,
    }
}

spec! {
    /// A ready-made server that players can order or copy.
    pub struct ServerDesign {
        pub chassis: Id,
        pub board: Id,
        /// Fitted in this order, each into the best free slots.
        pub parts: Vec<DesignParts>,
    }
}

choice! {
    /// What a server's operating system makes it good for.
    pub enum Role { BareMetal, Hypervisor, Storage, Web, Game, Mail, Cloud, Database, }
}
choice! {
    /// A kind of thing sold to clients.
    pub enum ProductKind { Dedicated, Vps, Service, Colo, }
}
choice! {
    /// What makes a client open a ticket.
    pub enum TicketCause { Routine, Slow, Down, Upgrade, Care, }
}

spec! {
    /// An operating system that pools of servers run. Money is in
    /// hundredths.
    pub struct Os {
        pub role: Role,
        /// The licence and support fee a month, for each unit of `licence`.
        #[serde(default)]
        pub fee_cents: i64,
        /// What the fee is counted by.
        #[serde(default = "per_server")]
        pub licence: LicenceUnit,
        /// The fewest units billed for each server.
        #[serde(default)]
        pub licence_min: u16,
        /// How many tickets its clients open, in percent of usual.
        #[serde(default = "hundred")]
        pub ticket_percent: u16,
        /// Memory it can sell, in percent of what it does not keep. Above 100
        /// when it shares identical pages between guests.
        #[serde(default = "hundred")]
        pub memory_percent: u16,
        /// The RAID levels it can build without a RAID card.
        #[serde(default)]
        pub software_raid: Vec<RaidLevel>,
        pub install_minutes: u16,
        /// Memory it keeps for itself.
        pub memory_gb: u32,
        /// Whether a vendor stands behind it, which some clients insist on.
        #[serde(default)]
        pub supported: bool,
        /// How often it is found to have a hole, in percent of usual.
        #[serde(default = "usual_weakness")]
        pub weakness_percent: u16,
        /// The research project that must be done before a pool can run it.
        #[serde(default)]
        pub research: Option<Id>,
    }
}

/// How much of everything a plan offers, or a client wants. Fields that do not
/// apply are zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sizing {
    /// Processor cores of a dedicated server, or virtual processors of a VPS.
    pub cores: u32,
    pub memory_gb: u32,
    /// Space that has to be on NVMe drives.
    pub nvme_gb: u32,
    /// Space on solid state drives of any sort. NVMe space does for it too.
    pub ssd_gb: u32,
    pub hdd_gb: u32,
    pub port_mbps: u32,
    /// Traffic included each month. Zero is unmetered, or burstable if there
    /// is a committed rate.
    pub traffic_gb: u32,
    /// Burstable traffic: the rate in megabits a second that the 95th
    /// percentile of a month may reach before anything more is charged. Zero
    /// is not burstable.
    pub commit_mbps: u32,
    /// Rack units of colocation space.
    pub units: u8,
    /// Racks in a private cage. Zero is space in shared racks.
    pub cage_racks: u8,
    /// Power included with colocation.
    pub watts: u32,
    /// The AI score of the accelerator cards that a dedicated server has to
    /// carry, added up. Zero asks for none.
    pub ai_score: u32,
}

impl Sizing {
    /// All the disk space, on drives of any kind.
    pub fn disk_gb(&self) -> u32 {
        self.solid_gb().saturating_add(self.hdd_gb)
    }

    /// The disk space that has to be on solid state drives.
    pub fn solid_gb(&self) -> u32 {
        self.nvme_gb.saturating_add(self.ssd_gb)
    }
}

/// What a plan charges a month for each step beyond its size, in hundredths,
/// for those who need more than it has. Zero is not offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Upgrades {
    /// Each core or virtual processor.
    pub core_cents: i64,
    pub memory_gb_cents: i64,
    pub nvme_100gb_cents: i64,
    pub ssd_100gb_cents: i64,
    pub hdd_100gb_cents: i64,
    pub traffic_tb_cents: i64,
    /// Colocation: each 100 watts.
    pub watts_100_cents: i64,
    /// Burstable plans: each 100 Mb/s more of committed rate.
    pub commit_100mbps_cents: i64,
    /// Each 100 points of AI score.
    pub ai_100_cents: i64,
}

spec! {
    /// A service sold by the account, such as web hosting. What a plan of it
    /// offers is disk space. Money is in hundredths.
    pub struct ServiceType {
        /// The role of the pools it runs on.
        pub role: Role,
        /// Thousandths of a processor thread that an account keeps busy at
        /// most.
        pub thread_milli: u32,
        pub memory_mb: u32,
        /// The going monthly rate: this, plus a rate for each 100 GB.
        pub base_cents: i64,
        pub per_100gb_cents: i64,
    }
}

spec! {
    /// The going monthly rates for a kind of product, in hundredths.
    pub struct Market {
        pub product: ProductKind,
        pub base_cents: i64,
        #[serde(default)]
        pub core_cents: i64,
        #[serde(default)]
        pub memory_gb_cents: i64,
        #[serde(default)]
        pub nvme_100gb_cents: i64,
        #[serde(default)]
        pub ssd_100gb_cents: i64,
        #[serde(default)]
        pub hdd_100gb_cents: i64,
        #[serde(default)]
        pub port_100mbps_cents: i64,
        /// Colocation: each rack unit.
        #[serde(default)]
        pub unit_cents: i64,
        /// Colocation: each 100 watts included.
        #[serde(default)]
        pub watts_100_cents: i64,
        /// Added for each terabyte of included traffic.
        #[serde(default)]
        pub traffic_tb_cents: i64,
        /// Added for each 100 Mb/s committed on a burstable plan.
        #[serde(default)]
        pub commit_100mbps_cents: i64,
        /// Added for each 100 points of AI score a dedicated server carries.
        #[serde(default)]
        pub ai_100_cents: i64,
    }
}

spec! {
    /// An extra that plans can offer. Money is in hundredths per month.
    pub struct Addon {
        pub products: Vec<ProductKind>,
        /// What clients expect to pay for it.
        pub market_cents: i64,
        /// What it costs you for each client who takes it.
        pub cost_cents: i64,
        /// Backup space it takes on a storage pool, in percent of the plan's
        /// disk.
        #[serde(default)]
        pub backup_percent: u16,
        /// Whether the copy of their data is kept live, so that when their
        /// server stops, the server that holds the copy takes over after a
        /// short gap. It needs `backup_percent`, for the room the copy takes.
        #[serde(default)]
        pub replica: bool,
        /// How many tickets a client who takes it opens, in percent of usual.
        #[serde(default = "hundred")]
        pub ticket_percent: u16,
        /// How long their tickets may wait, in percent of usual.
        #[serde(default = "hundred")]
        pub due_percent: u16,
        /// What a late ticket of theirs sours, in percent of usual.
        #[serde(default = "hundred")]
        pub penalty_percent: u16,
        /// For a client whose system the company looks after: the days
        /// between one round of maintenance and the next. Zero for add-ons
        /// that are not looked after.
        #[serde(default)]
        pub care_days: u16,
        /// A managed firewall: the filtering it takes on a firewall in front
        /// of the client, in Mb/s. Without that much spare it does not
        /// protect them.
        #[serde(default)]
        pub firewall_mbps: u32,
    }
}

fn yes() -> bool {
    true
}

fn usually_late() -> u16 {
    30
}

fn hundred() -> u16 {
    100
}

fn per_server() -> LicenceUnit {
    LicenceUnit::Server
}

/// Something a kind of client shops for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Want {
    pub product: ProductKind,
    /// For a service, which one.
    #[serde(default)]
    pub service: Option<Id>,
    /// Shoppers a month, in thousandths, for a company of middling name.
    pub leads_milli: u32,
    /// The sizes they come in. Each shopper wants one of them at least.
    pub sizes: Vec<Sizing>,
    /// Of those who want a whole server, how many in a hundred insist on a
    /// management controller they can reach.
    #[serde(default)]
    pub management_percent: u8,
}

/// How often a kind of client asks for an add-on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddonWish {
    pub addon: Id,
    pub percent: u8,
}

spec! {
    /// A kind of client. Tastes are in percent of usual.
    pub struct Segment {
        #[serde(default)]
        pub min_reputation: u32,
        /// Of these clients, how many in a hundred require their traffic to
        /// pass a firewall made for it.
        #[serde(default)]
        pub firewall_percent: u8,
        /// How much price matters to them.
        pub price_percent: u16,
        /// How much outages upset them.
        pub uptime_percent: u16,
        /// How much slowness upsets them.
        pub speed_percent: u16,
        /// Whether they insist on a supported operating system.
        #[serde(default)]
        pub supported_os: bool,
        /// Whether they tour the site before signing, so that the lobby can
        /// win them over.
        #[serde(default)]
        pub tours: bool,
        /// Below this satisfaction, of 1000, they may leave at once.
        pub patience: u16,
        /// Tickets each client opens a month, in thousandths.
        pub tickets_milli: u32,
        /// The chance, in thousandths, that a monthly payment does not
        /// arrive.
        #[serde(default = "usually_late")]
        pub late_milli: u16,
        /// The research project that must be done before they come at all.
        #[serde(default)]
        pub research: Option<Id>,
        /// If any, they buy only from pools that run one of these systems.
        #[serde(default)]
        pub systems: Vec<Id>,
        /// Add-ons they insist on: a plan that does not offer them all will
        /// not do, and they always take them.
        #[serde(default)]
        pub requires_addons: Vec<Id>,
        /// What what they buy is worth to them, in percent of the going rate.
        #[serde(default = "hundred")]
        pub pay_percent: u16,
        /// How much of what they buy they use at busy times, in percent.
        pub cpu_percent: u8,
        pub memory_percent: u8,
        pub disk_percent: u8,
        /// The hour their traffic peaks.
        pub peak_hour: u8,
        /// How the shoppers who buy split between paying monthly, quarterly and
        /// yearly.
        pub term_weights: [u8; 3],
        pub wants: Vec<Want>,
        #[serde(default)]
        pub addons: Vec<AddonWish>,
        /// Names that clients of this kind go by.
        pub names: Vec<String>,
    }
}

spec! {
    /// A kind of support ticket.
    pub struct Ticket {
        pub products: Vec<ProductKind>,
        pub cause: TicketCause,
        /// For services, the pools whose clients can open it. None means any.
        #[serde(default)]
        pub roles: Vec<Role>,
        /// Whether the technician has to go to the machine.
        #[serde(default)]
        pub hands_on: bool,
        /// Whether, on a whole server of the client's own, it is done through
        /// the management controller: quicker and from the desk where one can
        /// be reached, and by the technician where not.
        #[serde(default)]
        pub console: bool,
        /// Work it takes.
        pub minutes: u16,
        /// How soon the client expects it done.
        pub due_hours: u16,
        /// Among tickets with the same cause, how common it is.
        pub weight: u16,
        /// Satisfaction, of 1000, lost for each day it is late.
        pub late_penalty: u16,
        /// What it costs, in whole currency units, to have this kind handled
        /// automatically: once, and then each month.
        #[serde(default)]
        pub automate_fee: Option<i64>,
        #[serde(default)]
        pub automate_monthly: i64,
        /// What clients say when they open one, for answering it by hand.
        #[serde(default)]
        pub cases: Vec<TicketCase>,
    }
}

/// One way a ticket can read, with what puts it right and two things that do
/// not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TicketCase {
    pub says: String,
    pub right: String,
    pub wrong: [String; 2],
}

choice! {
    /// What a contract asks for: servers kept running, a lump of computing
    /// done by a deadline, or space kept for data.
    pub enum ContractKind { Hosting, Batch, Storage, }
}

/// A step of the credits owed when an agreement is missed: once downtime is
/// more than this many times what was allowed, this share of the period's pay
/// is given back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreditStep {
    pub over: u16,
    pub percent: u8,
}

spec! {
    /// A tier of service level agreement.
    pub struct Sla {
        /// The uptime promised, in hundredths of a percent.
        pub uptime_bp: u16,
        /// What it pays, in percent of the plain rate.
        pub pay_percent: u16,
        /// The reputation a company needs before it is offered.
        #[serde(default)]
        pub min_reputation: u32,
        pub credits: Vec<CreditStep>,
    }
}

spec! {
    /// A kind of job that clients post. Hosting and storage ask for a number of
    /// units of one size and pay by the day. Batch work is an amount of
    /// computing, in compute score hours, to be done by a deadline, and pays a
    /// lump sum. Ranges are the least and the most.
    pub struct Contract {
        pub kind: ContractKind,
        /// The role of pool that can take it.
        pub role: Role,
        #[serde(default)]
        pub min_reputation: u32,
        /// How common it is among the jobs on offer.
        pub weight: u16,
        /// How much it counts towards a good name, or against it.
        pub standing: u8,
        /// Whether the price is bid for, rather than taken as posted.
        #[serde(default)]
        pub bid: bool,
        #[serde(default)]
        pub supported_os: bool,
        /// Hosting and storage: for a service, which one.
        #[serde(default)]
        pub service: Option<Id>,
        /// Hosting and storage: the fewest and most units.
        #[serde(default)]
        pub units: [u16; 2],
        /// Hosting and storage: the size of each unit.
        #[serde(default)]
        pub size: Sizing,
        /// Hosting and storage: the monthly pay, in percent of the going rate.
        #[serde(default)]
        pub rate_percent: u16,
        /// Hosting and storage: the lengths of term on offer, in months.
        #[serde(default)]
        pub months: Vec<u8>,
        /// The agreements on offer with it.
        #[serde(default)]
        pub slas: Vec<Id>,
        #[serde(default)]
        pub backup_required: bool,
        /// Days from taking it on to having it all in service.
        #[serde(default)]
        pub start_days: u8,
        /// Of what each unit buys, how much is used at busy times, in percent.
        #[serde(default)]
        pub cpu_percent: u8,
        #[serde(default)]
        pub memory_percent: u8,
        #[serde(default)]
        pub disk_percent: u8,
        #[serde(default)]
        pub peak_hour: u8,
        /// Traffic each unit sends on average, in kilobits a second.
        #[serde(default)]
        pub unit_kbps: u32,
        /// Batch: the amount of work.
        #[serde(default)]
        pub work: [u32; 2],
        /// Batch: hours from taking it on to the deadline.
        #[serde(default)]
        pub hours: [u16; 2],
        /// Batch: free memory a server needs to take part.
        #[serde(default)]
        pub memory_gb: u32,
        /// Batch: the pay is this, plus a rate for each 100 of work.
        #[serde(default)]
        pub base_cents: i64,
        #[serde(default)]
        pub work_cents: i64,
        /// The research project that must be done before it is posted.
        #[serde(default)]
        pub research: Option<Id>,
        /// Batch: the work is training, counted in AI score hours, and only
        /// servers with accelerator cards get through it.
        #[serde(default)]
        pub ai: bool,
        /// Names that those who post it go by.
        pub clients: Vec<String>,
    }
}

choice! {
    pub enum StaffJob { Support, NightSupport, Technician, Logistics, Sales, Researcher, Recruiter, }
}

spec! {
    /// Someone who can be hired. `hire_fee` and `monthly` are in whole
    /// currency units.
    pub struct Staff {
        pub about: String,
        pub job: StaffJob,
        /// A desk's speed in percent of the usual, or percent more from the
        /// technician, off delivery times or on top of the shoppers. For a
        /// researcher, the points of work done in a day.
        pub power: u16,
        pub hire_fee: i64,
        pub monthly: i64,
    }
}

choice! {
    /// The shelf of the research list that a project is on.
    pub enum ResearchField { Hardware, Networking, Power, Software, Clients, }
}

spec! {
    /// Something the lab can work out. Parts and gear name it in their
    /// listings, and cannot be bought until it is done. `cost` is in whole
    /// currency units.
    pub struct Research {
        pub field: ResearchField,
        /// Paid when work begins.
        pub cost: i64,
        /// Days of work for a researcher whose `power` is 100.
        pub work_days: u16,
        /// What has to be done first.
        #[serde(default)]
        pub requires: Vec<Id>,
        /// Benches the lab needs for it, which is also how many projects run
        /// at once.
        #[serde(default)]
        pub benches: u8,
        /// Test servers that must be running in the lab.
        #[serde(default)]
        pub servers: u8,
        #[serde(default)]
        pub min_reputation: u32,
    }
}

spec! {
    /// A company that sells to the same clients. Clients up for renewal
    /// compare what it offers with what they have.
    pub struct Rival {
        pub about: String,
        /// The kinds of client it goes after.
        pub segments: Vec<Id>,
        /// Its price as a percent of the going rate.
        pub price_percent: u16,
        /// How content its clients are, of 1000.
        pub quality: u16,
        /// The chance in thousandths that it has an outage on a day.
        pub outage_milli: u16,
        /// Reputation at which it starts to compete with the company.
        #[serde(default)]
        pub min_reputation: u32,
    }
}

spec! {
    /// A loan the bank offers once the company's name is good enough. `amount`
    /// is in whole currency units, and `rate_bps` is a year's interest in
    /// hundredths of a percent.
    pub struct Loan {
        pub about: String,
        pub amount: i64,
        pub rate_bps: u32,
        /// Days it is repaid over, by the day.
        pub days: u16,
        /// The reputation level that opens it.
        pub min_level: u32,
    }
}

/// An add-on that a plan offers, and its monthly price in hundredths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateAddon {
    pub addon: Id,
    pub price_cents: i64,
}

spec! {
    /// A ready-made plan that players can start theirs from.
    pub struct PlanTemplate {
        pub product: ProductKind,
        #[serde(default)]
        pub service: Option<Id>,
        pub size: Sizing,
        pub price_cents: i64,
        #[serde(default)]
        pub setup_cents: i64,
        /// Charged for each terabyte over the included traffic.
        #[serde(default)]
        pub overage_tb_cents: i64,
        /// Burstable: charged a month for each megabit a second that the 95th
        /// percentile is over the committed rate.
        #[serde(default)]
        pub overage_mbps_cents: i64,
        /// Colocation: charged for each kilowatt hour over the included power.
        #[serde(default)]
        pub overage_kwh_cents: i64,
        #[serde(default)]
        pub addons: Vec<TemplateAddon>,
        #[serde(default)]
        pub upgrades: Upgrades,
        /// Whether those who want less may have the plan cut down to what they
        /// want, for less.
        #[serde(default = "yes")]
        pub sell_smaller: bool,
    }
}

spec! {
    /// A rectangle of an image, used to draw one thing.
    pub struct Sprite {
        pub image: Id,
        pub x: u32,
        pub y: u32,
        pub width: u32,
        pub height: u32,
        /// The pixel of the rectangle that is placed on the drawing position.
        #[serde(default)]
        pub anchor: [i32; 2],
    }
}

impl Switch {
    /// How many internet lines a router takes.
    pub fn line_limit(&self) -> u8 {
        self.lines.unwrap_or(match self.routing {
            Some(Routing::Edge) => 2,
            _ => 8,
        })
    }

    /// The traffic of all its ports at once, both ways, in Gb/s.
    pub fn port_gbps(&self) -> u32 {
        let mbps: u64 = self
            .ports
            .iter()
            .map(|p| u64::from(p.count) * u64::from(p.speed_mbps))
            .sum();
        u32::try_from(mbps * 2 / 1000).unwrap_or(u32::MAX).max(1)
    }

    /// Its switching capacity in Gb/s.
    pub fn switching_gbps(&self) -> u32 {
        self.capacity_gbps.unwrap_or_else(|| self.port_gbps())
    }

    /// The packets it forwards at most, in thousands a second. Unless it says
    /// otherwise, it keeps up with the smallest packets at its capacity.
    pub fn forwarding_kpps(&self) -> u64 {
        match self.mpps {
            Some(mpps) => u64::from(mpps) * 1000,
            // 1.488 million 64 byte packets fill a gigabit each way.
            None => u64::from(self.switching_gbps()) * 744,
        }
    }
}
