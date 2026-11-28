//! A running game that remembers its commands, and replaying them.

use std::fmt;

use opendc_data::Registry;
use serde::{Deserialize, Serialize};

use crate::{Command, CommandError, GameState, NewGame, NewGameError};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedCommand {
    /// Tick at which the command was applied.
    pub tick: u64,
    pub command: Command,
}

/// Everything needed to reproduce a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub content_fingerprint: u64,
    pub new_game: NewGame,
    pub commands: Vec<RecordedCommand>,
    pub final_tick: u64,
    pub final_hash: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    DifferentContent,
    NewGame(NewGameError),
    /// Commands are not in time order or lie after the end.
    BadOrder,
    Rejected {
        tick: u64,
        error: CommandError,
    },
    Diverged,
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DifferentContent => {
                f.write_str("the replay was made with different mods or data")
            }
            Self::NewGame(error) => error.fmt(f),
            Self::BadOrder => f.write_str("the replay's commands are out of order"),
            Self::Rejected { tick, error } => write!(f, "command at tick {tick} failed: {error}"),
            Self::Diverged => f.write_str("the replay ended in a different state"),
        }
    }
}

impl std::error::Error for ReplayError {}

#[derive(Debug)]
pub struct Session {
    state: GameState,
    content_fingerprint: u64,
    new_game: NewGame,
    commands: Vec<RecordedCommand>,
}

impl Session {
    pub fn new(registry: &Registry, new_game: NewGame) -> Result<Self, NewGameError> {
        Ok(Self {
            state: GameState::new(registry, &new_game)?,
            content_fingerprint: registry.fingerprint(),
            new_game,
            commands: Vec::new(),
        })
    }

    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// Applies a command now and records it if it succeeds.
    pub fn issue(&mut self, registry: &Registry, command: Command) -> Result<(), CommandError> {
        self.state.apply(registry, &command)?;
        self.commands.push(RecordedCommand {
            tick: self.state.tick(),
            command,
        });
        Ok(())
    }

    pub fn step(&mut self, registry: &Registry) {
        self.state.step(registry);
    }

    pub fn replay(&self) -> Replay {
        Replay {
            content_fingerprint: self.content_fingerprint,
            new_game: self.new_game.clone(),
            commands: self.commands.clone(),
            final_tick: self.state.tick(),
            final_hash: self.state.hash(),
        }
    }
}

impl Replay {
    /// Plays the replay again and checks that it ends identically.
    pub fn run(&self, registry: &Registry) -> Result<GameState, ReplayError> {
        if registry.fingerprint() != self.content_fingerprint {
            return Err(ReplayError::DifferentContent);
        }
        let mut state = GameState::new(registry, &self.new_game).map_err(ReplayError::NewGame)?;
        for recorded in &self.commands {
            if recorded.tick < state.tick() || recorded.tick > self.final_tick {
                return Err(ReplayError::BadOrder);
            }
            while state.tick() < recorded.tick {
                state.step(registry);
            }
            state
                .apply(registry, &recorded.command)
                .map_err(|error| ReplayError::Rejected {
                    tick: recorded.tick,
                    error,
                })?;
        }
        while state.tick() < self.final_tick {
            state.step(registry);
        }
        if state.hash() != self.final_hash {
            return Err(ReplayError::Diverged);
        }
        Ok(state)
    }
}
