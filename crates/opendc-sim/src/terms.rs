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
            Self::Easy => (115, 85),
            Self::Normal | Self::Sandbox => (100, 100),
            Self::Hard => (87, 115),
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
    /// Nothing is too dear, and debt has no consequences.
    pub unlimited_money: bool,
    /// Nothing waits for reputation.
    pub all_unlocked: bool,
    /// How often utility lines fail, in percent of usual. Zero for never.
    #[serde(default = "usual_outages")]
    pub outage_percent: u16,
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
