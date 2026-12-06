//! Runs the simulation at the speed the player chose.

use anyhow::{Context, Result};
use opendc_data::{Id, Registry};
use opendc_sim::style::StyleChange;
use opendc_sim::{
    Command, CommandError, GameState, Money, NewGame, TICKS_PER_DAY, TICKS_PER_SECOND,
};
use web_time::Instant;

use crate::history::History;
use crate::hud::Setup;
use crate::scripting::{Said, Scripts};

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
    /// Mods' scripts, run as the game goes, and what they have said.
    scripts: Scripts,
    said: Vec<Said>,
    history: History,
}

impl Clock {
    /// Starts a game and runs it up to the given time of its first day.
    pub fn new(
        registry: &Registry,
        start: &Id,
        region: &Id,
        setup: Setup,
        minute_of_day: u32,
    ) -> Result<Self> {
        Self::at(registry, start, region, None, setup, minute_of_day)
    }

    /// Starts a game at a place on the map, if one is given.
    pub fn at(
        registry: &Registry,
        start: &Id,
        region: &Id,
        place: Option<Id>,
        setup: Setup,
        minute_of_day: u32,
    ) -> Result<Self> {
        let names = (String::new(), String::new());
        Self::named(registry, start, region, place, setup, minute_of_day, &names)
    }

    /// The same, for a company and a first site of these names. An empty
    /// name is the usual one.
    pub fn named(
        registry: &Registry,
        start: &Id,
        region: &Id,
        place: Option<Id>,
        setup: Setup,
        minute_of_day: u32,
        (company, site): &(String, String),
    ) -> Result<Self> {
        let (failure_percent, late_percent, terms) = setup.rates();
        let company = company.trim();
        let options = NewGame {
            start: start.clone(),
            region: region.clone(),
            place,
            company_name: if company.is_empty() {
                "OpenDC"
            } else {
                company
            }
            .into(),
            failure_percent,
            late_percent,
            terms,
            complexity: setup.complexity,
            levels: setup.levels,
            seed: setup.seed,
        };
        let mut game = GameState::new(registry, &options).context("could not start a game")?;
        let site = site.trim();
        if !site.is_empty() {
            let name = Command::Style(StyleChange::SiteName(site.to_owned()));
            game.apply(registry, &name)
                .map_err(|e| anyhow::anyhow!("the site cannot be called {site}: {e:?}"))?;
        }
        while game.minute_of_day() != minute_of_day % TICKS_PER_DAY {
            game.step(registry);
        }
        Ok(Self {
            game,
            speed: Speed::Normal,
            resume: Speed::Normal,
            last: None,
            pending: 0.0,
            animation: 0.0,
            scripts: Scripts::default(),
            said: Vec::new(),
            history: History::default(),
        })
    }

    /// Carries on with a game that was saved, paused.
    pub fn resume(game: GameState) -> Self {
        Self {
            game,
            speed: Speed::Paused,
            resume: Speed::Normal,
            last: None,
            pending: 0.0,
            animation: 0.0,
            scripts: Scripts::default(),
            said: Vec::new(),
            history: History::default(),
        }
    }

    pub fn game(&self) -> &GameState {
        &self.game
    }

    /// For tests, which break things when they want them broken.
    #[cfg(test)]
    pub fn game_mut(&mut self) -> &mut GameState {
        &mut self.game
    }

    /// Carries out something the player asked for. It does not advance time.
    pub fn apply(&mut self, registry: &Registry, command: &Command) -> Result<(), CommandError> {
        let before = self.history.before(&self.game);
        let tick = self.game.tick();
        self.game.apply(registry, command)?;
        self.history.done(registry, before, tick, command);
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Takes back the last thing done, leaving time as it is. Returns whether
    /// there was anything to take back.
    pub fn undo(&mut self, registry: &Registry) -> bool {
        match self.history.undo(registry, self.game.tick()) {
            Some(game) => {
                self.game = game;
                true
            }
            None => false,
        }
    }

    /// Does again what was taken back.
    pub fn redo(&mut self, registry: &Registry) -> bool {
        let mut kept = self.history.take_redo();
        let Some(command) = kept.pop() else {
            return false;
        };
        let done = self.apply(registry, &command).is_ok();
        self.history.keep_redo(kept);
        done
    }

    /// Simulates the time since the previous call.
    pub fn advance(&mut self, registry: &Registry, now: Instant) {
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
            self.step(registry);
            self.pending -= 1.0;
        }
    }

    /// How far through the current minute the game is, from 0 up to 1.
    pub fn fraction(&self) -> f32 {
        self.pending.clamp(0.0, 1.0) as f32
    }

    /// Simulates some game minutes at once.
    pub fn skip(&mut self, registry: &Registry, minutes: u32) {
        for _ in 0..minutes {
            self.step(registry);
        }
    }

    fn step(&mut self, registry: &Registry) {
        self.game.step(registry);
        self.said
            .extend(self.scripts.after_tick(registry, &mut self.game));
    }

    /// Runs these scripts from now on, starting any that are new to the game.
    pub fn use_scripts(&mut self, registry: &Registry, mut scripts: Scripts) {
        self.said.extend(scripts.begin(registry, &mut self.game));
        self.scripts = scripts;
    }

    /// What the scripts have said since the last time of asking.
    pub fn take_said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// Changes speed from `now` on.
    pub fn set_speed(&mut self, registry: &Registry, speed: Speed, now: Instant) {
        self.advance(registry, now);
        if speed != Speed::Paused {
            self.resume = speed;
        }
        self.speed = speed;
    }

    pub fn toggle_pause(&mut self, registry: &Registry, now: Instant) {
        let next = if self.speed == Speed::Paused {
            self.resume
        } else {
            Speed::Paused
        };
        self.set_speed(registry, next, now);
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

    fn clock() -> (Registry, Clock) {
        let registry = mods::load_bundled().unwrap().0.registry;
        let start = crate::starts(&registry)[0].clone();
        let clock = Clock::new(
            &registry,
            &start,
            &crate::usual_region(),
            Default::default(),
            8 * 60,
        )
        .unwrap();
        (registry, clock)
    }

    /// Runs for some tenths of a second and returns the game minutes passed.
    fn run((registry, clock): &mut (Registry, Clock), start: Instant, from: u64, to: u64) -> u32 {
        let before = clock.minute_of_day();
        for tenth in from..=to {
            clock.advance(registry, start + Duration::from_millis(100 * tenth));
        }
        clock.minute_of_day() - before
    }

    #[test]
    fn each_speed_runs_at_its_rate() {
        let mut game = clock();
        let start = Instant::now();
        // Ten seconds each, give or take rounding.
        let normal = run(&mut game, start, 0, 100);
        assert!((119..=120).contains(&normal), "{normal}");
        game.1
            .set_speed(&game.0, Speed::Fast, start + Duration::from_secs(10));
        let fast = run(&mut game, start, 100, 200);
        assert!((359..=361).contains(&fast), "{fast}");
    }

    #[test]
    fn undo_takes_back_a_command_but_not_the_time() {
        use opendc_sim::Command;
        use opendc_sim::style::StyleChange;
        let (registry, mut clock) = clock();
        // The same game, left alone, to compare with.
        let mut control = clock.game().clone();
        let name = Command::Style(StyleChange::SiteName("North Hall".into()));
        clock.apply(&registry, &name).unwrap();
        clock.skip(&registry, 120);
        for _ in 0..120 {
            control.step(&registry);
        }
        assert_eq!(clock.game().style().site_name, "North Hall");
        assert!(clock.undo(&registry));
        assert_eq!(clock.game().tick(), control.tick());
        assert_eq!(clock.game().hash(), control.hash());
        assert!(!clock.undo(&registry));
        assert!(clock.can_redo());
        assert!(clock.redo(&registry));
        assert_eq!(clock.game().style().site_name, "North Hall");
        assert!(clock.can_undo() && !clock.can_redo());
    }

    #[test]
    fn pausing_stops_time_and_unpausing_restores_the_speed() {
        let mut game = clock();
        let start = Instant::now();
        game.1.set_speed(&game.0, Speed::Fastest, start);
        game.1.toggle_pause(&game.0, start);
        let lights = game.1.animation_ms();
        assert_eq!(run(&mut game, start, 0, 50), 0);
        assert_eq!(game.1.animation_ms(), lights);
        game.1.toggle_pause(&game.0, start + Duration::from_secs(5));
        assert_eq!(game.1.speed(), Speed::Fastest);
    }
}
