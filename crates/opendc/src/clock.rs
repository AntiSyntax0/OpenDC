//! Runs the simulation at the speed the player chose.

use std::time::Instant;

use anyhow::{Context, Result};
use opendc_data::{Id, Registry};
use opendc_sim::{
    Command, CommandError, GameState, Money, NewGame, TICKS_PER_DAY, TICKS_PER_SECOND,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speed {
    Paused,
    #[default]
    Normal,
    Fast,
    Fastest,
}

impl Speed {
    pub fn factor(self) -> u32 {
        match self {
            Self::Paused => 0,
            Self::Normal => 1,
            Self::Fast => 3,
            Self::Fastest => 10,
        }
    }
}

pub struct Clock {
    game: GameState,
    speed: Speed,
    /// What unpausing returns to.
    resume: Speed,
    last: Option<Instant>,
    /// Part of a tick not yet simulated.
    pending: f64,
    /// Seconds of unpaused real time, which drive blinking lights.
    animation: f64,
}

impl Clock {
    /// Starts a game and runs it up to the given time of its first day.
    pub fn new(registry: &Registry, start: &Id, minute_of_day: u32) -> Result<Self> {
        let options = NewGame {
            start: start.clone(),
            company_name: "OpenDC".into(),
            seed: 1,
        };
        let mut game = GameState::new(registry, &options).context("could not start a game")?;
        while game.minute_of_day() != minute_of_day % TICKS_PER_DAY {
            game.step();
        }
        Ok(Self {
            game,
            speed: Speed::Normal,
            resume: Speed::Normal,
            last: None,
            pending: 0.0,
            animation: 0.0,
        })
    }

    pub fn game(&self) -> &GameState {
        &self.game
    }

    /// Carries out something the player asked for. It does not advance time.
    pub fn apply(&mut self, registry: &Registry, command: &Command) -> Result<(), CommandError> {
        self.game.apply(registry, command)
    }

    /// Simulates the time since the previous call.
    pub fn advance(&mut self, now: Instant) {
        // The cap stops the game from racing after the computer sleeps.
        let elapsed = self
            .last
            .map_or(0.0, |last| (now - last).as_secs_f64().min(0.5));
        self.last = Some(now);
        if self.speed != Speed::Paused {
            self.animation += elapsed;
        }
        self.pending += elapsed * f64::from(TICKS_PER_SECOND * self.speed.factor());
        while self.pending >= 1.0 {
            self.game.step();
            self.pending -= 1.0;
        }
    }

    /// How far through the current minute the game is, from 0 up to 1.
    pub fn fraction(&self) -> f32 {
        self.pending.clamp(0.0, 1.0) as f32
    }

    /// Simulates some game minutes at once.
    pub fn skip(&mut self, minutes: u32) {
        for _ in 0..minutes {
            self.game.step();
        }
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// Changes speed from `now` on.
    pub fn set_speed(&mut self, speed: Speed, now: Instant) {
        self.advance(now);
        if speed != Speed::Paused {
            self.resume = speed;
        }
        self.speed = speed;
    }

    pub fn toggle_pause(&mut self, now: Instant) {
        let next = if self.speed == Speed::Paused {
            self.resume
        } else {
            Speed::Paused
        };
        self.set_speed(next, now);
    }

    pub fn animation_ms(&self) -> u64 {
        (self.animation * 1000.0) as u64
    }

    pub fn minute_of_day(&self) -> u32 {
        self.game.minute_of_day()
    }

    pub fn cash(&self) -> Money {
        self.game.company().cash
    }

    /// The date and time, to the quarter hour so it can be read as it runs.
    pub fn label(&self) -> String {
        let minute = self.minute_of_day() / 15 * 15;
        format!(
            "{}   {:02}:{:02}",
            self.game.date(),
            minute / 60,
            minute % 60
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::mods;

    fn clock() -> Clock {
        let registry = mods::load_bundled().unwrap().0.registry;
        let start = crate::starts(&registry)[0].clone();
        Clock::new(&registry, &start, 8 * 60).unwrap()
    }

    /// Runs for some tenths of a second and returns the game minutes passed.
    fn run(clock: &mut Clock, start: Instant, from: u64, to: u64) -> u32 {
        let before = clock.minute_of_day();
        for tenth in from..=to {
            clock.advance(start + Duration::from_millis(100 * tenth));
        }
        clock.minute_of_day() - before
    }

    #[test]
    fn each_speed_runs_at_its_rate() {
        let mut clock = clock();
        let start = Instant::now();
        // Ten seconds each, give or take rounding.
        let normal = run(&mut clock, start, 0, 100);
        assert!((119..=120).contains(&normal), "{normal}");
        clock.set_speed(Speed::Fast, start + Duration::from_secs(10));
        let fast = run(&mut clock, start, 100, 200);
        assert!((359..=361).contains(&fast), "{fast}");
    }

    #[test]
    fn pausing_stops_time_and_unpausing_restores_the_speed() {
        let mut clock = clock();
        let start = Instant::now();
        clock.set_speed(Speed::Fastest, start);
        clock.toggle_pause(start);
        let lights = clock.animation_ms();
        assert_eq!(run(&mut clock, start, 0, 50), 0);
        assert_eq!(clock.animation_ms(), lights);
        clock.toggle_pause(start + Duration::from_secs(5));
        assert_eq!(clock.speed(), Speed::Fastest);
    }
}
