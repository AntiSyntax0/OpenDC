//! Undo and redo. The game is deterministic, so what was done is the same as
//! the state at the start and the commands in the order they were given, each
//! at its moment. To take one back, the game is built again without it and run
//! on to the present. Time itself is never taken back.

use opendc_data::Registry;
use opendc_sim::{Command, GameState, TICKS_PER_DAY};

/// The most steps that can be taken back.
pub const MOST: usize = 100;
/// How far back, in ticks, a step can be taken back from.
const SPAN: u64 = 2 * TICKS_PER_DAY as u64;

#[derive(Default)]
pub struct History {
    /// The game as it was just before the oldest command in the log.
    base: Option<GameState>,
    /// What was done since, and the tick it was done at.
    log: Vec<(u64, Command)>,
    /// What was taken back, the latest taken back last.
    redo: Vec<Command>,
}

fn run_to(game: &mut GameState, registry: &Registry, tick: u64) {
    while game.tick() < tick {
        game.step(registry);
    }
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.log.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Takes note of the game before a command, to keep if it is carried out.
    pub fn before(&self, game: &GameState) -> Option<GameState> {
        self.base.is_none().then(|| game.clone())
    }

    /// Takes note of a command that was carried out at `tick`.
    pub fn done(
        &mut self,
        registry: &Registry,
        before: Option<GameState>,
        tick: u64,
        command: &Command,
    ) {
        if self.base.is_none() {
            self.base = before;
        }
        if self.base.is_none() {
            return;
        }
        self.log.push((tick, command.clone()));
        self.redo.clear();
        // Too many, or too old: the base moves on past the oldest.
        while self.log.len() > MOST || self.log.first().is_some_and(|(t, _)| tick - t > SPAN) {
            let (t, old) = self.log.remove(0);
            if let Some(base) = &mut self.base {
                run_to(base, registry, t);
                let _ = base.apply(registry, &old);
                if let Some((next, _)) = self.log.first() {
                    run_to(base, registry, *next);
                }
            }
        }
        if self.log.is_empty() {
            self.base = None;
        }
    }

    /// The game with the last command left out, run on to `now`.
    pub fn undo(&mut self, registry: &Registry, now: u64) -> Option<GameState> {
        let (_, command) = self.log.pop()?;
        self.redo.push(command);
        let mut game = self.base.clone()?;
        for (t, command) in &self.log {
            run_to(&mut game, registry, *t);
            let _ = game.apply(registry, command);
        }
        run_to(&mut game, registry, now);
        if self.log.is_empty() {
            self.base = None;
        }
        Some(game)
    }

    /// Keeps what can be done again through a command that redoes.
    pub fn keep_redo(&mut self, kept: Vec<Command>) {
        self.redo = kept;
    }

    pub fn take_redo(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.redo)
    }
}
