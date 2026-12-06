//! How hard a game is, and how much of it the player looks after: the
//! difficulty, which is chosen once for a new game, and the complexity, which
//! can be changed while playing.

use serde::{Deserialize, Serialize};

/// How hard the market presses, how often things go wrong and what they cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
    /// The player chooses what applies.
    Sandbox,
}

impl Difficulty {
    pub const ALL: [Self; 4] = [Self::Easy, Self::Normal, Self::Hard, Self::Sandbox];

    /// What a game of this difficulty is played under. A sandbox starts with
    /// everything free and unlocked.
    pub const fn terms(self) -> Terms {
        let (market, parts) = match self {
            Self::Easy => (140, 60),
            Self::Normal | Self::Sandbox => (100, 100),
            Self::Hard => (80, 125),
        };
        let sandbox = matches!(self, Self::Sandbox);
        Terms {
            difficulty: self,
            market_percent: market,
            parts_percent: parts,
            unlimited_money: sandbox,
            all_unlocked: sandbox,
            outage_percent: match self {
                Self::Easy => 50,
                Self::Normal => 100,
                Self::Hard => 160,
                Self::Sandbox => 0,
            },
            router_rule: true,
        }
    }

    /// How often drives fail, in percent of what is true to life. A sandbox
    /// starts without failures.
    pub const fn failure_percent(self) -> u16 {
        match self {
            Self::Easy => 50,
            Self::Normal => 100,
            Self::Hard => 200,
            Self::Sandbox => 0,
        }
    }

    /// How often clients fall behind with payment, in percent of usual. A
    /// sandbox starts with everyone paying.
    pub const fn late_percent(self) -> u16 {
        match self {
            Self::Easy => 50,
            Self::Normal => 100,
            Self::Hard => 150,
            Self::Sandbox => 0,
        }
    }
}

/// The rates and switches of one game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    pub difficulty: Difficulty,
    /// What clients think things are worth, in percent of the base rates.
    pub market_percent: u16,
    /// What servers and parts cost, in percent of list price.
    pub parts_percent: u16,
    /// Nothing is too expensive, and debt has no consequences.
    pub unlimited_money: bool,
    /// Nothing waits for reputation.
    pub all_unlocked: bool,
    /// How often utility lines fail, in percent of usual. Zero for never.
    #[serde(default = "usual_outages")]
    pub outage_percent: u16,
    /// Whether new servers and switches need a router to get online.
    #[serde(default = "routers_needed")]
    pub router_rule: bool,
}

const fn routers_needed() -> bool {
    true
}

const fn usual_outages() -> u16 {
    100
}

impl Default for Terms {
    fn default() -> Self {
        Difficulty::Normal.terms()
    }
}

/// How much the player looks after by hand, and how strict the equipment is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Complexity {
    /// Mounted equipment is cabled by itself, tripped breakers recover, and
    /// routine chores are free.
    Technician,
    #[default]
    Engineer,
    /// Loads above 80% trip breakers in time, risky server designs cannot be
    /// ordered, and there are no tools to do the chores.
    Expert,
}

impl Complexity {
    pub const ALL: [Self; 3] = [Self::Technician, Self::Engineer, Self::Expert];
}

/// A part of the game that has a level of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Skill {
    /// Circuits, breakers, the power chain and phases.
    Power,
    /// Heat, airflow and the equipment that takes heat away.
    Cooling,
    /// Cables: which ports they join and how they are run.
    Cabling,
    /// Routers, capacity and how the network is set up.
    Network,
    /// Server designs and drives.
    Hardware,
    /// Tickets, upkeep, spares and fuel.
    Chores,
}

impl Skill {
    pub const ALL: [Self; 6] = [
        Self::Power,
        Self::Cooling,
        Self::Cabling,
        Self::Network,
        Self::Hardware,
        Self::Chores,
    ];
}

/// The level of each part of the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Levels {
    pub power: Complexity,
    pub cooling: Complexity,
    pub cabling: Complexity,
    #[serde(default)]
    pub network: Complexity,
    pub hardware: Complexity,
    pub chores: Complexity,
}

impl Levels {
    /// One level for everything.
    pub const fn all(level: Complexity) -> Self {
        Self {
            power: level,
            cooling: level,
            cabling: level,
            network: level,
            hardware: level,
            chores: level,
        }
    }

    pub const fn of(&self, skill: Skill) -> Complexity {
        match skill {
            Skill::Power => self.power,
            Skill::Cooling => self.cooling,
            Skill::Cabling => self.cabling,
            Skill::Network => self.network,
            Skill::Hardware => self.hardware,
            Skill::Chores => self.chores,
        }
    }

    /// These levels with one of them changed.
    #[must_use]
    pub const fn with(mut self, skill: Skill, level: Complexity) -> Self {
        match skill {
            Skill::Power => self.power = level,
            Skill::Cooling => self.cooling = level,
            Skill::Cabling => self.cabling = level,
            Skill::Network => self.network = level,
            Skill::Hardware => self.hardware = level,
            Skill::Chores => self.chores = level,
        }
        self
    }

    /// The level everything is at, if it is all the same.
    pub fn overall(&self) -> Option<Complexity> {
        Complexity::ALL
            .into_iter()
            .find(|&level| *self == Self::all(level))
    }
}
