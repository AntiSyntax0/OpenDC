//! How each day differs from what is usual for the time of year: some are
//! warmer and some colder. And heat waves: each year brings one or two in the
//! warm months. They are forecast a few days ahead, and are hot enough to catch
//! out cooling that has nothing to spare. Temperatures are in thousandths of a
//! degree Celsius.

use opendc_data::{Date, defs::Weather as Climate};
use serde::{Deserialize, Serialize};

use crate::TICKS_PER_DAY;
use crate::rng::Rng;

/// How many days ahead a heat wave is forecast.
pub const FORECAST_DAYS: u64 = 4;
/// A wave is never planned sooner than this, so that it is always forecast.
const LEAST_NOTICE: u64 = 6;
/// How far above the usual the hottest days are: at least this,
const LEAST_EXTRA: i32 = 8_000;
/// and less than this much more.
const EXTRA_SPREAD: u32 = 4_001;
/// A warm or cold spell drifts up to this far from the usual, with a new
/// course every so many days,
const SPELL: i32 = 3_000;
const SPELL_DAYS: u64 = 3;
/// and each day is up to this much off that course.
const DAY_TO_DAY: i32 = 1_000;

/// A figure from `-most` to `most` that is always the same for one seed, one
/// number and one use. (The mixing is that of SplitMix64.)
fn fixed(seed: u64, number: u64, use_: u64, most: i32) -> i32 {
    let mut x = seed
        .wrapping_add(number.wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .wrapping_add(use_.wrapping_mul(0xd1b5_4a32_d192_ed03));
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    let span = 2 * most as u64 + 1;
    (x % span) as i32 - most
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeatWave {
    /// The first day, counted from the start of the game.
    pub from_day: u64,
    pub days: u16,
    /// What it adds to the temperature at its height.
    pub extra: i32,
    /// Whether it has been forecast, and
    pub told: bool,
    /// whether the news has said that it began.
    pub begun: bool,
}

impl HeatWave {
    pub fn on(&self, day: u64) -> bool {
        day >= self.from_day && day < self.from_day + u64::from(self.days)
    }

    /// What it adds on a day: less as it comes and as it goes.
    fn added(&self, day: u64) -> i32 {
        if !self.on(day) {
            0
        } else if day == self.from_day || day + 1 == self.from_day + u64::from(self.days) {
            self.extra * 2 / 3
        } else {
            self.extra
        }
    }
}

/// Something to tell of the weather.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherNews {
    /// In so many days, for so many days.
    Forecast {
        in_days: u64,
        days: u16,
        /// Whether it is a spell of cold and not of heat.
        cold: bool,
    },
    Begins {
        cold: bool,
    },
    Ends {
        cold: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weather {
    rng: Rng,
    /// What the warmer and colder days follow from. Games saved by older
    /// builds have none, and all follow the same.
    #[serde(default)]
    seed: u64,
    /// The last year whose waves have been settled.
    planned_year: i32,
    waves: Vec<HeatWave>,
}

impl Default for Weather {
    fn default() -> Self {
        Self::new(0)
    }
}

/// The day of the year, from zero, near enough.
fn day_of_year(date: Date) -> u64 {
    const BEFORE: [u64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let month = usize::from(date.month().clamp(1, 12)) - 1;
    BEFORE[month] + u64::from(date.day()) - 1
}

impl Weather {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            // A stream of its own, so that the weather shifts nothing else.
            rng: Rng::new(seed, 3),
            seed,
            planned_year: 0,
            waves: Vec::new(),
        }
    }

    /// The waves under way or on their way that have been forecast.
    pub fn forecast(&self, day: u64) -> impl Iterator<Item = &HeatWave> {
        self.waves
            .iter()
            .filter(move |w| w.told && day < w.from_day + u64::from(w.days))
    }

    /// What a heat wave adds to the temperature on a day.
    pub fn extra(&self, day: u64) -> i32 {
        self.waves.iter().map(|w| w.added(day)).max().unwrap_or(0)
    }

    /// Plans a spell of extreme heat, or of cold if `extra` is below zero,
    /// from a day. It is forecast by the news a few days before.
    pub(crate) fn plan_spell(&mut self, from_day: u64, days: u16, extra: i32) {
        self.waves.push(HeatWave {
            from_day,
            days,
            extra,
            told: false,
            begun: false,
        });
    }

    /// For tests: brings a heat wave at once.
    #[doc(hidden)]
    pub fn bring_now(&mut self, day: u64, days: u16, extra: i32) {
        self.waves.push(HeatWave {
            from_day: day,
            days,
            extra,
            told: true,
            begun: true,
        });
    }

    /// How much warmer or colder than usual a day is.
    fn spell(&self, day: u64) -> i32 {
        let course = |n| fixed(self.seed, n, 1, SPELL);
        let n = day / SPELL_DAYS;
        let along = (day % SPELL_DAYS) as i32;
        let drift = course(n) + (course(n + 1) - course(n)) * along / SPELL_DAYS as i32;
        drift + fixed(self.seed, day, 2, DAY_TO_DAY)
    }

    /// How far above what is usual for the time of year it is, at a minute of
    /// a day: the warmer and colder days, and any heat wave. No day of a heat
    /// wave is a cold one.
    pub fn above_usual(&self, day: u64, minute: u32) -> i32 {
        // One day goes over into the next without a jump.
        let (today, next) = (self.spell(day), self.spell(day + 1));
        let spell = today + (next - today) * minute as i32 / TICKS_PER_DAY as i32;
        match self.extra(day) {
            0 => spell,
            // No day of a heat wave is a cold one, nor any of a cold spell
            // a warm one.
            wave if wave < 0 => wave + spell.min(0),
            wave => wave + spell.max(0),
        }
    }

    /// A new day: settles the year's waves if that is still to be done, and
    /// says what there is to tell. A game with nothing going wrong has none.
    pub(crate) fn new_day(
        &mut self,
        climate: Option<&Climate>,
        day: u64,
        date: Date,
        wanted: bool,
    ) -> Vec<WeatherNews> {
        let year = date.year();
        if self.planned_year != year {
            self.planned_year = year;
            if wanted && let Some(climate) = climate {
                self.plan(climate, day, date);
            }
        }
        let mut news = Vec::new();
        for wave in &mut self.waves {
            if !wave.told && day + FORECAST_DAYS >= wave.from_day {
                wave.told = true;
                news.push(WeatherNews::Forecast {
                    in_days: wave.from_day.saturating_sub(day),
                    days: wave.days,
                    cold: wave.extra < 0,
                });
            }
            if !wave.begun && wave.on(day) {
                wave.begun = true;
                news.push(WeatherNews::Begins {
                    cold: wave.extra < 0,
                });
            }
            if day == wave.from_day + u64::from(wave.days) {
                news.push(WeatherNews::Ends {
                    cold: wave.extra < 0,
                });
            }
        }
        self.waves.retain(|w| day < w.from_day + u64::from(w.days));
        news
    }

    /// Settles this year's waves, around the warmest month.
    fn plan(&mut self, climate: &Climate, day: u64, date: Date) {
        let months = &climate.month_tenths;
        let warmest = (0..12).max_by_key(|&m| months[m]).unwrap_or(6) as u64;
        // From a month and a half before the middle of that month.
        let first = (warmest * 30 + 15 + 365 - 45) % 365;
        let today = day_of_year(date);
        let count = 1 + self.rng.below(2);
        for i in 0..count {
            // The first and second wave keep to halves of their own.
            let half = 40;
            let at = (first + u64::from(i) * half + u64::from(self.rng.below(30))) % 365;
            let days = 4 + self.rng.below(5) as u16;
            let extra = LEAST_EXTRA + self.rng.below(EXTRA_SPREAD) as i32;
            if at >= today + LEAST_NOTICE {
                self.waves.push(HeatWave {
                    from_day: day + at - today,
                    days,
                    extra,
                    told: false,
                    begun: false,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use opendc_data::{Limits, Registry, discover, load};

    use super::*;

    fn registry() -> Registry {
        let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
        let (sources, _) = discover(&mods, Limits::default());
        load(sources, None)
            .unwrap_or_else(|e| panic!("{e}"))
            .registry
    }

    /// Five years of weather, with what was told on which day.
    fn years(seed: u64, wanted: bool) -> Vec<(u64, WeatherNews, i32)> {
        let registry = registry();
        let region = registry
            .region
            .get(&"base:region/na".parse().unwrap())
            .unwrap();
        let mut weather = Weather::new(seed);
        let mut date = Date::new(2027, 1, 1).unwrap();
        let mut told = Vec::new();
        for day in 0..5 * 365 {
            for news in weather.new_day(Some(&region.spec.climate), day, date, wanted) {
                told.push((day, news, weather.extra(day)));
            }
            date = date.next();
        }
        told
    }

    #[test]
    fn heat_waves_are_forecast_before_they_begin() {
        for seed in 0..20 {
            let told = years(seed, true);
            let count = |pick: fn(&WeatherNews) -> bool| told.iter().filter(|t| pick(&t.1)).count();
            let forecasts = count(|n| matches!(n, WeatherNews::Forecast { .. }));
            // One or two a year.
            assert!((5..=10).contains(&forecasts), "{forecasts}");
            assert_eq!(
                forecasts,
                count(|n| *n == WeatherNews::Begins { cold: false })
            );
            assert_eq!(
                forecasts,
                count(|n| *n == WeatherNews::Ends { cold: false })
            );
            for (_, news, extra) in &told {
                match news {
                    WeatherNews::Forecast { in_days, days, .. } => {
                        assert_eq!(*in_days, FORECAST_DAYS);
                        assert!((4..=8).contains(days));
                    }
                    // It starts below its height.
                    WeatherNews::Begins { .. } => assert!(*extra >= LEAST_EXTRA * 2 / 3, "{extra}"),
                    WeatherNews::Ends { .. } => {}
                }
            }
        }
    }

    #[test]
    fn days_differ_a_little_and_pass_into_one_another() {
        let weather = Weather::new(7);
        let at_three = |day| weather.above_usual(day, 15 * 60);
        let all: Vec<i32> = (0..400).map(at_three).collect();
        let most = SPELL + DAY_TO_DAY;
        assert!(all.iter().all(|t| t.abs() <= most), "{all:?}");
        // Some warm, some cold, and seldom the same two days running.
        assert!(all.iter().any(|&t| t > 2_000));
        assert!(all.iter().any(|&t| t < -2_000));
        let same = all.windows(2).filter(|w| (w[0] - w[1]).abs() < 100).count();
        assert!(same < 60, "{same}");
        for day in 0..400 {
            let before = weather.above_usual(day, TICKS_PER_DAY - 1);
            let after = weather.above_usual(day + 1, 0);
            assert!((before - after).abs() < 20, "{before} {after}");
        }
        // The same seed gives the same days.
        assert_eq!(all, (0..400).map(at_three).collect::<Vec<_>>());
        assert_ne!(Weather::new(8).above_usual(5, 0), weather.above_usual(5, 0));
    }

    #[test]
    fn there_are_none_where_nothing_goes_wrong() {
        assert!(years(1, false).is_empty());
    }
}
