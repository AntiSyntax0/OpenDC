//! Running mods' scripts as the game goes. A browser cannot hold the
//! interpreter, and the demo has only the base game, which has no scripts.

#[cfg(not(target_arch = "wasm32"))]
pub use opendc_script::{Said, Scripts};

#[cfg(target_arch = "wasm32")]
pub use stand_in::{Said, Scripts};

use opendc_data::LoadOutcome;

#[cfg(target_arch = "wasm32")]
mod stand_in {
    use opendc_data::{ModScripts, Registry};
    use opendc_sim::GameState;

    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(dead_code)]
    pub enum Said {
        Message { from: String, text: String },
        Failed { from: String, why: String },
    }

    #[derive(Clone, Default)]
    pub struct Scripts(());

    impl Scripts {
        pub fn new(_: &[ModScripts]) -> Self {
            Self(())
        }

        pub fn begin(&mut self, _: &Registry, _: &mut GameState) -> Vec<Said> {
            Vec::new()
        }

        pub fn after_tick(&mut self, _: &Registry, _: &mut GameState) -> Vec<Said> {
            Vec::new()
        }
    }
}

/// Runs the scripts through the start and two days of a new game, and returns
/// what went wrong, by mod.
pub fn try_out(outcome: &LoadOutcome) -> Vec<(String, String)> {
    let registry = &outcome.registry;
    let mut scripts = Scripts::new(&outcome.scripts);
    let region = crate::usual_region();
    let Some(start) = crate::starts(registry).first().cloned() else {
        return Vec::new();
    };
    let clock = crate::clock::Clock::new(registry, &start, &region, Default::default(), 0);
    let Ok(mut clock) = clock else {
        return Vec::new();
    };
    clock.use_scripts(registry, std::mem::take(&mut scripts));
    clock.skip(registry, 2 * opendc_sim::TICKS_PER_DAY);
    clock
        .take_said()
        .into_iter()
        .filter_map(|said| match said {
            Said::Failed { from, why } => Some((from, why)),
            Said::Message { .. } => None,
        })
        .collect()
}
