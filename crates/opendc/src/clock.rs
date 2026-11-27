//! Runs the simulation at its normal speed. Pausing and faster speeds arrive
//! with the in-game controls.

use std::time::Instant;

use anyhow::{Context, Result};
use opendc_data::Registry;
use opendc_sim::{GameState, NewGame, TICKS_PER_DAY, TICKS_PER_SECOND};

pub struct Clock {
    game: GameState,
    last: Option<Instant>,
    /// Part of a tick not yet simulated.
    pending: f64,
}

impl Clock {
    /// Starts a game and runs it up to the given time of its first day.
    pub fn new(registry: &Registry, minute_of_day: u32) -> Result<Self> {
        let options = NewGame {
            start: "base:start/starter_room"
                .parse()
                .map_err(anyhow::Error::msg)?,
            company_name: "OpenDC".into(),
            seed: 1,
        };
        let mut game = GameState::new(registry, &options).context("could not start a game")?;
        while game.minute_of_day() != minute_of_day % TICKS_PER_DAY {
            game.step();
        }
        Ok(Self {
            game,
            last: None,
            pending: 0.0,
        })
    }

    /// Simulates the time since the previous call.
    pub fn advance(&mut self, now: Instant) {
        // The cap stops the game from racing after the computer sleeps.
        let elapsed = self
            .last
            .map_or(0.0, |last| (now - last).as_secs_f64().min(0.5));
        self.last = Some(now);
        self.pending += elapsed * f64::from(TICKS_PER_SECOND);
        while self.pending >= 1.0 {
            self.game.step();
            self.pending -= 1.0;
        }
    }

    pub fn minute_of_day(&self) -> u32 {
        self.game.minute_of_day()
    }

    /// The date and time, to the quarter hour so it can be read as it runs.
    pub fn label(&self) -> String {
        let minute = self.minute_of_day() / 15 * 15;
        format!("{} {:02}:{:02}", self.game.date(), minute / 60, minute % 60)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::mods;

    #[test]
    fn runs_at_twelve_ticks_a_second() {
        let registry = mods::load_bundled().unwrap().registry;
        let mut clock = Clock::new(&registry, 8 * 60).unwrap();
        let start = Instant::now();
        for tenth in 0..=100 {
            clock.advance(start + Duration::from_millis(100 * tenth));
        }
        // Ten seconds, give or take rounding.
        assert!((8 * 60 + 119..=8 * 60 + 120).contains(&clock.minute_of_day()));
    }
}
