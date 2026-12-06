//! The deterministic game simulation.
//!
//! Rules: no I/O and no clock, whole-number units only, randomness only from the
//! generator stored in the state, and every change made by the player goes
//! through a [`Command`]. The same starting point and commands therefore give
//! the same state on every platform.

#![deny(clippy::float_arithmetic)]

pub mod blueprint;
pub mod business;
pub mod campus;
mod command;
pub mod disaster;
mod furnish;
pub mod geo;
pub mod grid;
mod money;
pub mod moves;
pub mod planning;
pub mod plant;
mod replay;
mod rng;
mod save;
mod script;
pub mod server;
pub mod sites;
mod state;
pub mod style;
mod terms;
mod weather;

pub use command::{Command, CommandError, MAX_NAME_CHARS, MAX_SALE_ITEMS, Quote};
pub use money::Money;
pub use replay::{RecordedCommand, Replay, ReplayError, Session};
pub use rng::Rng;
pub use save::{
    Loaded, OLDEST_SAVE_VERSION, SAVE_VERSION, SaveError, SaveHeader, SavedMod, decode, encode,
    read_header,
};
pub use script::{
    MOST_OFFERS, MOST_SCRIPT_GOODS, MOST_SCRIPT_MONEY, MOST_SCRIPT_STATE, ScriptAction,
};
pub use state::{
    Company, DaySummary, GameState, NewGame, NewGameError, TICKS_PER_DAY, TICKS_PER_SECOND,
};
pub use terms::{Complexity, Difficulty, Levels, Skill, Terms};

pub use weather::{FORECAST_DAYS, HeatWave, Weather};
