//! The fields of each kind of content. See `docs/MODDING.md`.
//!
//! Power is in watts or milliwatts, data rates in Mb/s or MB/s and lengths in
//! millimetres. All quantities are whole numbers.

use serde::{Deserialize, Serialize};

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
choice! { pub enum PortType { Rj45, SfpPlus, Sfp28, Qsfp28, Qsfp56, Qsfp112, } }
choice! { pub enum DriveInterface { Sata, Sas, NvmeU2, NvmeM2, } }
choice! {
    /// `Lff` is 3.5 inch and `Sff` is 2.5 inch.
    pub enum DriveForm { Lff, Sff, M2, }
}
choice! { pub enum Media { Hdd, Ssd, } }
choice! { pub enum ControllerMode { Hba, Raid, } }
choice! { pub enum RaidLevel { Raid0, Raid1, Raid5, Raid6, Raid10, } }
choice! { pub enum StartLayout { StarterRoom, EmptyLand, } }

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
        pub power_w: u16,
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
    }
}

spec! {
    /// A way to begin a new game. Money is in whole currency units.
    pub struct Start {
        pub layout: StartLayout,
        pub date: Date,
        pub cash: i64,
        #[serde(default)]
        pub loan: i64,
        pub loan_limit: i64,
        /// Yearly interest in hundredths of a percent.
        pub loan_rate_bps: u32,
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
